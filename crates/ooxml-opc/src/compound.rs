//! Owns: what a compound file ([MS-CFB]) holds, as far as an OPC reader asks before it
//! refuses one: its storage and stream names, read from its directory by positioned reads
//! ([`compound_file`]); an encrypted package is one holding an `EncryptedPackage` stream
//! ([MS-OFFCRYPTO] 2.3.4.4). The one home of this check: ooxml-sheets' refusals and
//! [`StreamedPackage`](crate::StreamedPackage)'s read it here.
//!
//! Must not: read a stream of a compound file, or read more of the file than its header,
//! its FAT and DIFAT sectors and its directory sectors; follow a sector chain past the
//! number of sectors the file has.

use ooxml_zip::ReadAt;
use std::io;

/// A compound file's first eight bytes.
pub const CFB_SIGNATURE: &[u8; 8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";

const FREE: u32 = 0xFFFF_FFFF;
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
/// The header's size, and a sector of the smallest size.
const HEADER: usize = 512;

/// What a compound file is, as far as a package reader asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompoundFile {
    /// An encrypted OOXML package: it holds an `EncryptedPackage` stream.
    Encrypted,
    /// Another compound file (a legacy binary document): the names of its storages and
    /// streams, in directory order.
    Streams(Vec<String>),
    /// A compound file whose header or directory cannot be read.
    Damaged,
}

/// What the compound file in `source` holds; `None` when `source` does not start with the
/// compound file signature. Reads its header, FAT and directory by position, never the
/// whole file.
///
/// # Errors
/// The source cannot be read.
pub fn compound_file<R: ReadAt + ?Sized>(source: &R) -> io::Result<Option<CompoundFile>> {
    let mut header = [0u8; HEADER];
    let got = read_up_to(source, &mut header, 0)?;
    let Some(read) = header.get(..got) else {
        return Ok(None);
    };
    if !read.starts_with(CFB_SIGNATURE) {
        return Ok(None);
    }
    let names = if got < HEADER {
        None
    } else {
        Directory::new(source, &header)?
            .map(|d| d.names())
            .transpose()?
            .flatten()
    };
    Ok(Some(match names {
        None => CompoundFile::Damaged,
        Some(names) if names.iter().any(|n| n == "EncryptedPackage") => CompoundFile::Encrypted,
        Some(names) => CompoundFile::Streams(names),
    }))
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The file's sectors as its header lays them out ([MS-CFB] 2.2).
struct Directory<'a, R: ?Sized> {
    source: &'a R,
    size: usize,
    /// How many whole sectors follow the header.
    sectors: u64,
    /// The FAT's sectors, as many as can name a sector of the file (the rest only count).
    fat_sectors: Vec<u32>,
    /// How many FAT entries the FAT has: its sectors' count times the entries a sector holds.
    fat_len: u64,
    first_directory: u32,
}

impl<'a, R: ReadAt + ?Sized> Directory<'a, R> {
    /// The FAT's sectors, from the header and the DIFAT chain; `None` when they do not hold
    /// together (a sector past the file's last). A FAT entry is read when the directory
    /// chain asks for it: memory and reads are bounded by the file's sectors, whatever the
    /// header claims.
    fn new(source: &'a R, header: &[u8]) -> io::Result<Option<Self>> {
        let Some(shift) = u16_at(header, 0x1E) else {
            return Ok(None);
        };
        if shift != 9 && shift != 12 {
            return Ok(None);
        }
        let size = 1usize << shift;
        let sectors = source.len()?.saturating_sub(size as u64) / size as u64;
        let (Some(fat_count), Some(first_directory), Some(mut next_difat), Some(difat_count)) = (
            u32_at(header, 0x2C),
            u32_at(header, 0x30),
            u32_at(header, 0x44),
            u32_at(header, 0x48),
        ) else {
            return Ok(None);
        };
        let per_sector = size / 4;
        let mut directory = Directory {
            source,
            size,
            sectors,
            fat_sectors: Vec::new(),
            fat_len: 0,
            first_directory,
        };
        // the FAT sectors in order: the header's 109, then each DIFAT sector's, the first
        // `fat_count` of them when it is not 0
        let mut listed: Vec<u32> = (0..109)
            .filter_map(|k| u32_at(header, 0x4C + 4 * k))
            .filter(|n| *n != FREE)
            .collect();
        let mut valid = true;
        // a DIFAT chain no longer than the sectors there are (a loop ends there)
        let bound = usize::try_from(sectors).unwrap_or(usize::MAX);
        for _ in 0..(difat_count as usize).min(bound) {
            if next_difat == END_OF_CHAIN || next_difat == FREE {
                break;
            }
            let Some(block) = directory.sector(next_difat)? else {
                return Ok(None);
            };
            let entries: Vec<u32> = (0..per_sector).filter_map(|k| u32_at(&block, 4 * k)).collect();
            let Some((last, rest)) = entries.split_last() else {
                return Ok(None);
            };
            valid &= directory.take_fat_sectors(&listed, fat_count, per_sector);
            listed = rest.iter().copied().filter(|n| *n != FREE).collect();
            next_difat = *last;
        }
        valid &= directory.take_fat_sectors(&listed, fat_count, per_sector);
        Ok(valid.then_some(directory))
    }

    /// Count `numbers` into the FAT (up to `fat_count` sectors when it is not 0), keeping
    /// those that can hold the entry of a sector of the file; whether every one counted lies
    /// in the file (a FAT sector must).
    fn take_fat_sectors(&mut self, numbers: &[u32], fat_count: u32, per_sector: usize) -> bool {
        let keep = self.sectors.div_ceil(per_sector as u64) + 1;
        let mut valid = true;
        for number in numbers {
            let taken = self.fat_len / per_sector as u64;
            if fat_count != 0 && taken >= u64::from(fat_count) {
                break;
            }
            valid &= u64::from(*number) < self.sectors;
            if taken < keep {
                self.fat_sectors.push(*number);
            }
            self.fat_len += per_sector as u64;
        }
        valid
    }

    /// FAT entry `number`, read from its FAT sector.
    fn fat(&self, number: u32) -> io::Result<Option<u32>> {
        let per_sector = self.size / 4;
        let index = number as usize;
        let Some(sector) = self.fat_sectors.get(index / per_sector) else {
            return Ok(None);
        };
        let Some(block) = self.sector(*sector)? else {
            return Ok(None);
        };
        Ok(u32_at(&block, 4 * (index % per_sector)))
    }

    /// Sector `number`'s bytes; `None` past the file's last whole sector.
    fn sector(&self, number: u32) -> io::Result<Option<Vec<u8>>> {
        if u64::from(number) >= self.sectors {
            return Ok(None);
        }
        let mut block = vec![0u8; self.size];
        let at = (u64::from(number) + 1) * self.size as u64;
        let got = read_up_to(self.source, &mut block, at)?;
        Ok((got == self.size).then_some(block))
    }

    /// The names in the directory chain ([MS-CFB] 2.6), storages, streams and the root, in
    /// directory order; `None` when the chain leaves the FAT or the file, or loops.
    fn names(&self) -> io::Result<Option<Vec<String>>> {
        let mut names = Vec::new();
        let (mut number, mut seen) = (self.first_directory, 0u64);
        while number != END_OF_CHAIN {
            seen += 1;
            if seen > self.sectors || u64::from(number) >= self.fat_len {
                return Ok(None);
            }
            let Some(block) = self.sector(number)? else {
                return Ok(None);
            };
            for offset in (0..self.size).step_by(128) {
                let (Some(length), Some(kind)) = (u16_at(&block, offset + 0x40), block.get(offset + 0x42)) else {
                    return Ok(None);
                };
                let length = usize::from(length);
                if matches!(kind, 1 | 2 | 5) && (2..=64).contains(&length) {
                    let units: Vec<u16> = (0..(length - 2) / 2)
                        .filter_map(|k| u16_at(&block, offset + 2 * k))
                        .collect();
                    names.push(String::from_utf16_lossy(&units));
                }
            }
            let Some(next) = self.fat(number)? else { return Ok(None) };
            number = next;
        }
        Ok(Some(names))
    }
}

/// Read into `buf` from `at` until it is full or the source ends: how many bytes were read.
fn read_up_to<R: ReadAt + ?Sized>(source: &R, buf: &mut [u8], at: u64) -> io::Result<usize> {
    let mut got = 0;
    while let Some(rest) = buf.get_mut(got..).filter(|r| !r.is_empty()) {
        match source.read_at(rest, at + got as u64) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(got)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ooxml_zip::InMemory;

    /// A made-up compound file of 512-byte sectors: sector 0 the FAT, sector 1 the
    /// directory holding `names` (four entries a sector, at most four).
    pub(crate) fn compound(names: &[&str]) -> Vec<u8> {
        let mut file = vec![0u8; HEADER * 3];
        file[..8].copy_from_slice(CFB_SIGNATURE);
        file[0x1E..0x20].copy_from_slice(&9u16.to_le_bytes());
        file[0x2C..0x30].copy_from_slice(&1u32.to_le_bytes());
        file[0x30..0x34].copy_from_slice(&1u32.to_le_bytes());
        file[0x44..0x48].copy_from_slice(&END_OF_CHAIN.to_le_bytes());
        for k in 0..109 {
            let v = if k == 0 { 0 } else { FREE };
            file[0x4C + 4 * k..0x50 + 4 * k].copy_from_slice(&v.to_le_bytes());
        }
        // FAT: sector 0 is a FAT sector, sector 1 ends its chain
        let fat = &mut file[HEADER..HEADER * 2];
        for k in 0..128 {
            let v: u32 = match k {
                0 => 0xFFFF_FFFD,
                1 => END_OF_CHAIN,
                _ => FREE,
            };
            fat[4 * k..4 * k + 4].copy_from_slice(&v.to_le_bytes());
        }
        let dir = &mut file[HEADER * 2..];
        for (i, name) in ["Root Entry"].iter().chain(names).enumerate().take(4) {
            let entry = &mut dir[i * 128..(i + 1) * 128];
            let units: Vec<u16> = name.encode_utf16().collect();
            for (k, u) in units.iter().enumerate() {
                entry[2 * k..2 * k + 2].copy_from_slice(&u.to_le_bytes());
            }
            entry[0x40..0x42].copy_from_slice(&(((units.len() + 1) * 2) as u16).to_le_bytes());
            entry[0x42] = if i == 0 { 5 } else { 2 };
        }
        file
    }

    #[test]
    fn encrypted_and_legacy_files_are_told_apart() {
        let encrypted = compound(&["EncryptionInfo", "EncryptedPackage"]);
        assert_eq!(
            compound_file(&InMemory(&encrypted)).unwrap(),
            Some(CompoundFile::Encrypted)
        );
        let legacy = compound(&["WordDocument", "1Table"]);
        assert_eq!(
            compound_file(&InMemory(&legacy)).unwrap(),
            Some(CompoundFile::Streams(vec![
                "Root Entry".into(),
                "WordDocument".into(),
                "1Table".into()
            ]))
        );
        assert_eq!(compound_file(&InMemory(b"PK\x03\x04")).unwrap(), None);
        assert_eq!(compound_file(&InMemory(b"")).unwrap(), None);
        // the signature and no more: damaged
        assert_eq!(
            compound_file(&InMemory(CFB_SIGNATURE)).unwrap(),
            Some(CompoundFile::Damaged)
        );
    }

    #[test]
    fn a_looping_directory_chain_ends() {
        let mut looping = compound(&["WordDocument"]);
        // sector 1 (the directory) chains to itself
        looping[HEADER + 4..HEADER + 8].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(compound_file(&InMemory(&looping)).unwrap(), Some(CompoundFile::Damaged));
        // a DIFAT chain that loops on itself, and a FAT count past the file
        let mut difat = compound(&["WordDocument"]);
        difat[0x44..0x48].copy_from_slice(&0u32.to_le_bytes());
        difat[0x48..0x4C].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(compound_file(&InMemory(&difat)).unwrap().is_some());
        // the FAT sector named 109 times: read as one, as many times as named
        let mut many = compound(&["WordDocument"]);
        for k in 0..109 {
            many[0x4C + 4 * k..0x50 + 4 * k].copy_from_slice(&0u32.to_le_bytes());
        }
        many[0x2C..0x30].copy_from_slice(&0u32.to_le_bytes());
        assert!(matches!(
            compound_file(&InMemory(&many)).unwrap(),
            Some(CompoundFile::Streams(_))
        ));
        // a FAT sector past the file: damaged; past `fat_count`: not read
        let mut past = compound(&["WordDocument"]);
        past[0x50..0x54].copy_from_slice(&9u32.to_le_bytes());
        assert_eq!(
            compound_file(&InMemory(&past)).unwrap(),
            Some(CompoundFile::Streams(vec!["Root Entry".into(), "WordDocument".into()]))
        );
        past[0x2C..0x30].copy_from_slice(&2u32.to_le_bytes());
        assert_eq!(compound_file(&InMemory(&past)).unwrap(), Some(CompoundFile::Damaged));
    }
}
