//! Owns: what xlsx-agent 0.1 makes of a file before it reads it as a workbook ([`refusal`],
//! [`Refusal`]): a compound file ([MS-CFB]) is an encrypted workbook when it holds an
//! `EncryptedPackage` stream ([MS-OFFCRYPTO] 2.3.4.4), a `.xls` when it holds a `Workbook` or
//! `Book` stream, and no workbook otherwise; a BIFF file without the compound file around it
//! is a `.xls`; anything else but a ZIP is no workbook; a package's main part must declare an
//! Excel kind (a `.xlsb`'s is refused by name).
//!
//! Must not: read a stream of a compound file, or name the file's content in a refusal.

use ooxml_opc::Package;

/// Why a file is not opened as a workbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// A binary Excel 97-2003 workbook.
    Xls,
    /// A binary Excel workbook.
    Xlsb,
    /// An encrypted (password-protected) workbook.
    Encrypted,
    /// Not an Excel workbook.
    NotAWorkbook,
    /// A damaged file that cannot be read as a package.
    Damaged,
    /// Over a size, part-count or expansion limit.
    Limit,
}

impl Refusal {
    /// The code as 0.1 names it.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Refusal::Xls => "xls",
            Refusal::Xlsb => "xlsb",
            Refusal::Encrypted => "encrypted",
            Refusal::NotAWorkbook => "not_a_workbook",
            Refusal::Damaged => "damaged",
            Refusal::Limit => "limit",
        }
    }

    /// What the file is, as a refusal says it.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Refusal::Xls => "a binary Excel 97-2003 workbook (.xls); save it as .xlsx",
            Refusal::Xlsb => "a binary Excel workbook (.xlsb); save it as .xlsx",
            Refusal::Encrypted => "an encrypted (password-protected) workbook; remove the password and save it again",
            Refusal::NotAWorkbook => "not an Excel workbook",
            Refusal::Damaged => "a damaged file that cannot be read as a package",
            Refusal::Limit => "over a size, part-count or expansion limit",
        }
    }
}

const CFB_SIGNATURE: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";
const BIFF_BOF: [&[u8]; 3] = [b"\x09\x00", b"\x09\x02", b"\x09\x04"];
const FREE: u32 = 0xFFFF_FFFF;
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;

/// The main part types of Excel's kinds (ooxml-common's `kinds`).
const EXCEL_TYPES: [&str; 4] = [
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
    "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
    "application/vnd.ms-excel.template.macroEnabled.main+xml",
];
const XLSB_TYPE: &str = "application/vnd.ms-excel.sheet.binary.macroEnabled.main";

/// What the bytes are, before they are unpacked: a refusal for a compound file, a BIFF file
/// or anything that is not a ZIP; `None` for a ZIP, which the package then reads.
#[must_use]
pub fn refusal(data: &[u8]) -> Option<Refusal> {
    if data.starts_with(CFB_SIGNATURE) {
        return Some(match compound_file_names(data) {
            None => Refusal::Damaged,
            Some(names) if names.iter().any(|n| n == "EncryptedPackage") => Refusal::Encrypted,
            Some(names) if names.iter().any(|n| n == "Workbook" || n == "Book") => Refusal::Xls,
            Some(_) => Refusal::NotAWorkbook,
        });
    }
    if BIFF_BOF.iter().any(|bof| data.get(..2) == Some(*bof)) {
        return Some(Refusal::Xls);
    }
    if !data.starts_with(b"PK") {
        return Some(Refusal::NotAWorkbook);
    }
    None
}

/// What xlsx-agent 0.1 says of a file it refuses before unpacking it ([`refusal`]): the
/// refusal and its words, the refusal's message and what the file is (`a binary Excel 97-2003
/// workbook (.xls); save it as .xlsx: a BIFF workbook in a compound file`).
#[must_use]
pub fn refused_words(data: &[u8]) -> Option<(Refusal, String)> {
    let refused = refusal(data)?;
    let what = if data.starts_with(CFB_SIGNATURE) {
        match refused {
            Refusal::Encrypted => "an encrypted package in a compound file",
            Refusal::Xls => "a BIFF workbook in a compound file",
            Refusal::Damaged => "a compound file whose directory cannot be read",
            _ => "a compound file with no workbook stream",
        }
    } else if refused == Refusal::Xls {
        "a BIFF file"
    } else {
        "neither a ZIP package nor a compound file"
    };
    Some((refused, format!("{}: {what}", refused.message())))
}

/// Whether the package's main part `part` declares an Excel kind; the refusal otherwise.
pub(crate) fn kind_refusal(package: &Package, part: &str) -> Option<Refusal> {
    let declared = package
        .content_types()
        .ok()
        .and_then(|types| types.of(part).map(str::to_owned));
    let base = declared
        .as_deref()
        .map(|t| t.split(';').next().unwrap_or_default().trim());
    match base {
        Some(XLSB_TYPE) => Some(Refusal::Xlsb),
        Some(t) if EXCEL_TYPES.contains(&t) => None,
        _ => Some(Refusal::NotAWorkbook),
    }
}

/// The Excel kind the package's main part `part` declares (`xlsx`, `xlsm`, `xltx`, `xltm`),
/// as 0.1's `Workbook.kind` names it; `None` for no Excel kind.
pub(crate) fn kind_of(package: &Package, part: &str) -> Option<&'static str> {
    let declared = package.content_types().ok()?.of(part)?.to_owned();
    let base = declared.split(';').next().unwrap_or_default().trim();
    let at = EXCEL_TYPES.iter().position(|t| *t == base)?;
    ["xlsx", "xlsm", "xltx", "xltm"].get(at).copied()
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The names of a compound file's storages and streams ([MS-CFB] 2.2, 2.3, 2.6), read from
/// its directory without reading any stream; `None` when the header or the sector chains do
/// not hold together.
fn compound_file_names(data: &[u8]) -> Option<Vec<String>> {
    if data.len() < 512 {
        return None;
    }
    let shift = u16_at(data, 0x1E)?;
    if shift != 9 && shift != 12 {
        return None;
    }
    let size = 1usize << shift;
    let sectors = data.len().saturating_sub(size) / size;
    let sector = |number: u32| -> Option<&[u8]> {
        let number = number as usize;
        if number >= sectors {
            return None;
        }
        data.get((number + 1) * size..(number + 2) * size)
    };
    let (fat_count, first_directory) = (u32_at(data, 0x2C)?, u32_at(data, 0x30)?);
    let (mut next_difat, difat_count) = (u32_at(data, 0x44)?, u32_at(data, 0x48)?);
    let mut fat_sectors: Vec<u32> = (0..109)
        .filter_map(|k| u32_at(data, 0x4C + 4 * k))
        .filter(|n| *n != FREE)
        .collect();
    let per_sector = size / 4;
    for _ in 0..(difat_count as usize).min(sectors) {
        if next_difat == END_OF_CHAIN || next_difat == FREE {
            break;
        }
        let block = sector(next_difat)?;
        let entries: Vec<u32> = (0..per_sector).filter_map(|k| u32_at(block, 4 * k)).collect();
        let (last, rest) = entries.split_last()?;
        fat_sectors.extend(rest.iter().filter(|n| **n != FREE));
        next_difat = *last;
    }
    if fat_count != 0 {
        fat_sectors.truncate(fat_count as usize);
    }
    let mut fat: Vec<u32> = Vec::new();
    for number in fat_sectors {
        let block = sector(number)?;
        fat.extend((0..per_sector).filter_map(|k| u32_at(block, 4 * k)));
    }
    let mut names = Vec::new();
    let (mut number, mut seen) = (first_directory, 0usize);
    while number != END_OF_CHAIN {
        seen += 1;
        if seen > sectors || number as usize >= fat.len() {
            return None;
        }
        let block = sector(number)?;
        for offset in (0..size).step_by(128) {
            let length = usize::from(u16_at(block, offset + 0x40)?);
            let kind = *block.get(offset + 0x42)?;
            if matches!(kind, 1 | 2 | 5) && (2..=64).contains(&length) {
                let units: Vec<u16> = (0..(length - 2) / 2)
                    .filter_map(|k| u16_at(block, offset + 2 * k))
                    .collect();
                names.push(String::from_utf16_lossy(&units));
            }
        }
        number = *fat.get(number as usize)?;
    }
    Some(names)
}
