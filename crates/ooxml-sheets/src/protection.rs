//! Owns: a sheet's protection as Excel 365 writes it and as either kind of password reads
//! (ECMA-376 Part 1, 18.3.1.85 `sheetProtection`): what a protected sheet still allows
//! ([`Allowance`]), the attributes Protect Sheet writes ([`protection_attributes`]), the
//! password's hash ([`password_hash`]: SHA-512 over a 16-byte random salt and the password,
//! 100,000 spins, as Excel writes it), and whether a password opens a protection written
//! either way ([`opens`]: that hash, or the 16-bit `password` hash of Excel 2003 and before).
//!
//! Measured (excel/observations/merge-excel.json, round 61): Excel writes `algorithmName`,
//! `hashValue`, `saltValue`, `spinCount`, then `sheet objects scenarios`, then each allowance
//! as `0` (a select allowance's attribute as `1` where it is not allowed); never the legacy
//! `password`. Without a password it writes no hash at all.
//!
//! Must not: keep or return a password, or treat this protection as security: Excel's own
//! documentation calls it a guard against changes by mistake.

use crate::book::on;
use crate::SheetsError;
use ooxml_xml::Element;
use sha2::{Digest, Sha256, Sha384, Sha512};

/// The spin count Excel 365 writes.
pub const SPIN_COUNT: u32 = 100_000;
/// The most spins a protection read is checked with (a file's own count, larger, is refused
/// rather than spun: 10 million SHA-512 rounds take seconds).
pub const MAX_SPIN_COUNT: u32 = 10_000_000;
/// The salt's length Excel 365 writes, in bytes.
const SALT_BYTES: usize = 16;

/// What a protected sheet still lets a person do (Excel's Protect Sheet list), each the
/// attribute it is written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Allowance {
    /// Select locked cells (`selectLockedCells`, `1` where not allowed).
    SelectLocked,
    /// Select unlocked cells (`selectUnlockedCells`, `1` where not allowed).
    SelectUnlocked,
    /// Format cells.
    FormatCells,
    /// Format columns.
    FormatColumns,
    /// Format rows.
    FormatRows,
    /// Insert columns.
    InsertColumns,
    /// Insert rows.
    InsertRows,
    /// Insert hyperlinks.
    InsertHyperlinks,
    /// Delete columns.
    DeleteColumns,
    /// Delete rows.
    DeleteRows,
    /// Sort.
    Sort,
    /// Use AutoFilter.
    AutoFilter,
    /// Use PivotTable and PivotChart.
    PivotTables,
    /// Edit objects (`objects`, `1` where not allowed).
    Objects,
    /// Edit scenarios (`scenarios`, `1` where not allowed).
    Scenarios,
}

impl Allowance {
    /// Every allowance, in the order `sheetProtection` writes their attributes.
    pub const ALL: [Allowance; 15] = [
        Allowance::Objects,
        Allowance::Scenarios,
        Allowance::FormatCells,
        Allowance::FormatColumns,
        Allowance::FormatRows,
        Allowance::InsertColumns,
        Allowance::InsertRows,
        Allowance::InsertHyperlinks,
        Allowance::DeleteColumns,
        Allowance::DeleteRows,
        Allowance::SelectLocked,
        Allowance::Sort,
        Allowance::AutoFilter,
        Allowance::PivotTables,
        Allowance::SelectUnlocked,
    ];

    /// What Excel allows when nothing is chosen: selecting locked and unlocked cells.
    pub const DEFAULT: [Allowance; 2] = [Allowance::SelectLocked, Allowance::SelectUnlocked];

    /// Its attribute.
    #[must_use]
    pub fn attribute(self) -> &'static str {
        match self {
            Allowance::SelectLocked => "selectLockedCells",
            Allowance::SelectUnlocked => "selectUnlockedCells",
            Allowance::FormatCells => "formatCells",
            Allowance::FormatColumns => "formatColumns",
            Allowance::FormatRows => "formatRows",
            Allowance::InsertColumns => "insertColumns",
            Allowance::InsertRows => "insertRows",
            Allowance::InsertHyperlinks => "insertHyperlinks",
            Allowance::DeleteColumns => "deleteColumns",
            Allowance::DeleteRows => "deleteRows",
            Allowance::Sort => "sort",
            Allowance::AutoFilter => "autoFilter",
            Allowance::PivotTables => "pivotTables",
            Allowance::Objects => "objects",
            Allowance::Scenarios => "scenarios",
        }
    }

    /// Whether its attribute left out allows it (ECMA-376's defaults: the selections,
    /// objects and scenarios are allowed, everything else is not).
    fn allowed_when_absent(self) -> bool {
        matches!(
            self,
            Allowance::SelectLocked | Allowance::SelectUnlocked | Allowance::Objects | Allowance::Scenarios
        )
    }

    /// Whether `protection` allows it.
    #[must_use]
    pub fn allowed_by(self, protection: &Element) -> bool {
        match protection.attribute(None, self.attribute()) {
            None => self.allowed_when_absent(),
            Some(value) => !on(Some(value)),
        }
    }
}

/// The attributes Protect Sheet writes, in Excel's order: the password's hash (a fresh salt,
/// [`SPIN_COUNT`] spins) where there is one, `sheet`, then each allowance as Excel writes it:
/// `objects` and `scenarios` `1` unless allowed, every other allowance only where it differs
/// from its default.
///
/// # Errors
/// The system gives no random bytes for the salt.
pub fn protection_attributes(
    password: Option<&str>,
    allowed: &[Allowance],
) -> Result<Vec<(&'static str, String)>, SheetsError> {
    let mut out = Vec::new();
    if let Some(password) = password {
        let mut salt = [0u8; SALT_BYTES];
        getrandom::fill(&mut salt)
            .map_err(|e| SheetsError::InvalidWrite(format!("no random salt for the password's hash: {e}")))?;
        out.push(("algorithmName", "SHA-512".to_owned()));
        out.push((
            "hashValue",
            ooxml_base::base64::encode(&password_hash(password, &salt, SPIN_COUNT)),
        ));
        out.push(("saltValue", ooxml_base::base64::encode(&salt)));
        out.push(("spinCount", SPIN_COUNT.to_string()));
    }
    out.push(("sheet", "1".to_owned()));
    for allowance in Allowance::ALL {
        let allows = allowed.contains(&allowance);
        let excel_writes = matches!(allowance, Allowance::Objects | Allowance::Scenarios);
        if allows != allowance.allowed_when_absent() || excel_writes {
            out.push((allowance.attribute(), if allows { "0" } else { "1" }.to_owned()));
        }
    }
    Ok(out)
}

/// Excel's protection hash of `password` (ECMA-376 Part 1, 18.2.28's agile hash): SHA-512 of
/// the salt and the password in UTF-16LE, then `spins` times of the hash and the spin's number
/// (32-bit little-endian).
#[must_use]
pub fn password_hash(password: &str, salt: &[u8], spins: u32) -> Vec<u8> {
    spun::<Sha512>(password, salt, spins)
}

fn spun<D: Digest>(password: &str, salt: &[u8], spins: u32) -> Vec<u8> {
    let mut hasher = D::new();
    hasher.update(salt);
    for unit in password.encode_utf16() {
        hasher.update(unit.to_le_bytes());
    }
    let mut hash = hasher.finalize();
    for spin in 0..spins {
        let mut hasher = D::new();
        hasher.update(&hash);
        hasher.update(spin.to_le_bytes());
        hash = hasher.finalize();
    }
    hash.to_vec()
}

/// The 16-bit hash Excel 2003 and before wrote as `password` (ECMA-376 Part 4, 14.7.1), of a
/// password's characters' low bytes (Excel took them in the system's code page: an ASCII
/// password is hashed exactly).
#[must_use]
pub fn legacy_hash(password: &str) -> u16 {
    let bytes: Vec<u16> = password.encode_utf16().map(|u| u & 0xFF).collect();
    let mut value: u16 = 0;
    for byte in bytes.iter().rev() {
        value = ((value >> 14) & 0x01) | ((value << 1) & 0x7FFF);
        value ^= byte;
    }
    value = ((value >> 14) & 0x01) | ((value << 1) & 0x7FFF);
    let length = u16::try_from(bytes.len()).unwrap_or(u16::MAX);
    value ^ length ^ 0xCE4B
}

/// Whether a password opens a protection (an unprotect's answer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opening {
    /// The protection has no password: it opens with none.
    NoPassword,
    /// The password given opens it.
    Opens,
    /// A password is needed and none was given.
    Needed,
    /// The password given does not open it.
    Wrong,
    /// The protection's hash cannot be checked here: why (an algorithm or a spin count).
    Unchecked(String),
}

/// Whether `password` opens `protection`: its agile hash (SHA-512, SHA-384 or SHA-256) where
/// it has one, else its legacy `password` hash.
#[must_use]
pub fn opens(protection: &Element, password: Option<&str>) -> Opening {
    let attribute = |name| {
        protection
            .attribute(None, name)
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };
    let hash = attribute("hashValue");
    let legacy = attribute("password");
    if hash.is_none() && legacy.is_none() {
        return Opening::NoPassword;
    }
    let Some(password) = password else {
        return Opening::Needed;
    };
    if let Some(hash) = hash {
        let algorithm = attribute("algorithmName").unwrap_or_default();
        let salt = attribute("saltValue")
            .and_then(ooxml_base::base64::decode)
            .unwrap_or_default();
        let spins = match attribute("spinCount").map(str::parse::<u32>) {
            None => 0,
            Some(Ok(spins)) if spins <= MAX_SPIN_COUNT => spins,
            Some(_) => return Opening::Unchecked(format!("its spin count is over {MAX_SPIN_COUNT}")),
        };
        let made = match algorithm {
            "SHA-512" => spun::<Sha512>(password, &salt, spins),
            "SHA-384" => spun::<Sha384>(password, &salt, spins),
            "SHA-256" => spun::<Sha256>(password, &salt, spins),
            other => return Opening::Unchecked(format!("its hash algorithm {other:?} is not one read here")),
        };
        return match ooxml_base::base64::decode(hash) {
            Some(given) if given == made => Opening::Opens,
            Some(_) => Opening::Wrong,
            None => Opening::Unchecked("its hashValue is not base64".into()),
        };
    }
    match legacy.and_then(|v| u16::from_str_radix(v, 16).ok()) {
        Some(given) if given == legacy_hash(password) => Opening::Opens,
        Some(_) => Opening::Wrong,
        None => Opening::Unchecked("its password hash is not four hexadecimal digits".into()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn element(attrs: &[(&str, &str)]) -> Element {
        let mut text =
            String::from(r#"<sheetProtection xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#);
        for (n, v) in attrs {
            text.push_str(&format!(r#" {n}="{v}""#));
        }
        text.push_str("/>");
        ooxml_xml::parse(text.as_bytes(), &ooxml_xml::Limits::default())
            .unwrap()
            .root()
            .as_ref()
            .clone()
    }

    /// Excel 16.106's Protect Sheet with password "secret" (merge-excel.json, protect_password).
    const EXCEL_SALT: &str = "zphQPB1l1yZ+BrrpNCcuOA==";
    const EXCEL_HASH: &str = "rkir3s5v5wvhipiwKMgZAHDlsO4XsuegxzfMXCoIeKkm1FvlYgtJcKrukyzWw+dMZd0TAsrMkCHQleNq3HP7cA==";

    #[test]
    fn the_hash_is_excels_measured_one() {
        let salt = ooxml_base::base64::decode(EXCEL_SALT).unwrap();
        let made = password_hash("secret", &salt, SPIN_COUNT);
        assert_eq!(ooxml_base::base64::encode(&made), EXCEL_HASH);
    }

    #[test]
    fn sha512_is_the_nist_vector() {
        // FIPS 180-4 example "abc"
        let made = Sha512::digest(b"abc");
        let hex: String = made.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd\
             454d4423643ce80e2a9ac94fa54ca49f"
        );
    }

    #[test]
    fn excels_protection_opens_with_its_password_only() {
        let found = element(&[
            ("algorithmName", "SHA-512"),
            ("hashValue", EXCEL_HASH),
            ("saltValue", EXCEL_SALT),
            ("spinCount", "100000"),
            ("sheet", "1"),
        ]);
        assert_eq!(opens(&found, Some("secret")), Opening::Opens);
        assert_eq!(opens(&found, Some("wrong")), Opening::Wrong);
        assert_eq!(opens(&found, None), Opening::Needed);
    }

    #[test]
    fn the_legacy_hash_is_the_one_excel_opened() {
        // merge-excel.json, unprotect_legacy: Excel unprotected DAA7 with "secret".
        assert_eq!(legacy_hash("secret"), 0xDAA7);
        let found = element(&[("password", "DAA7"), ("sheet", "1")]);
        assert_eq!(opens(&found, Some("secret")), Opening::Opens);
        assert_eq!(opens(&found, Some("wrong")), Opening::Wrong);
        assert_eq!(opens(&element(&[("sheet", "1")]), Some("x")), Opening::NoPassword);
    }

    #[test]
    fn an_unknown_algorithm_or_huge_spin_count_is_not_checked() {
        let md5 = element(&[("algorithmName", "MD5"), ("hashValue", "AAAA"), ("spinCount", "1")]);
        assert!(matches!(opens(&md5, Some("x")), Opening::Unchecked(_)));
        let huge = element(&[
            ("algorithmName", "SHA-512"),
            ("hashValue", "AAAA"),
            ("spinCount", "99999999"),
        ]);
        assert!(matches!(opens(&huge, Some("x")), Opening::Unchecked(_)));
    }

    #[test]
    fn the_attributes_are_excels() {
        let names = |found: Vec<(&'static str, String)>| -> Vec<String> {
            found.into_iter().map(|(n, v)| format!("{n}={v}")).collect()
        };
        // protect_default: sheet="1" objects="1" scenarios="1"
        assert_eq!(
            names(protection_attributes(None, &Allowance::DEFAULT).unwrap()),
            ["sheet=1", "objects=1", "scenarios=1"]
        );
        // protect_unlocked_only: ... selectLockedCells="1"
        assert_eq!(
            names(protection_attributes(None, &[Allowance::SelectUnlocked]).unwrap()),
            ["sheet=1", "objects=1", "scenarios=1", "selectLockedCells=1"]
        );
        let every: Vec<Allowance> = Allowance::ALL
            .into_iter()
            .filter(|a| !matches!(a, Allowance::Objects | Allowance::Scenarios))
            .collect();
        // protect_every_allowance (merge-excel.json, measured in r61-close3): every allowance
        // written "0", in this order, after objects and scenarios
        let made = protection_attributes(Some("secret"), &every).unwrap();
        let written = names(made.clone());
        assert_eq!(
            written.get(4..).unwrap(),
            [
                "sheet=1",
                "objects=1",
                "scenarios=1",
                "formatCells=0",
                "formatColumns=0",
                "formatRows=0",
                "insertColumns=0",
                "insertRows=0",
                "insertHyperlinks=0",
                "deleteColumns=0",
                "deleteRows=0",
                "sort=0",
                "autoFilter=0",
                "pivotTables=0"
            ]
        );
        let attrs: Vec<(&str, &str)> = made.iter().map(|(n, v)| (*n, v.as_str())).collect();
        assert_eq!(opens(&element(&attrs), Some("secret")), Opening::Opens);
    }
}
