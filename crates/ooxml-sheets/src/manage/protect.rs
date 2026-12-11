//! Owns: a worksheet protected and unprotected as Excel's Protect Sheet and Unprotect Sheet
//! do (round 61): the protection written by [`crate::protection::protection_attributes`] with
//! the password's hash, and taken away only with the password that opens it, or `force`.
//!
//! A no-op is no error: a sheet already protected so (no password, or the one given, and
//! the same allowances) or not protected at all is `changed: false` with a note. A sheet
//! protected with a password is protected anew only once it is unprotected (Excel's own
//! order: its Protect Sheet is not offered on a protected sheet).
//!
//! Must not: keep, return or write the password.

use super::{guard, refused, unchanged, Managed, Refused, SheetChange};
use crate::book::on;
use crate::policy::Allowed;
use crate::protection::{opens, protection_attributes, Allowance, Opening};
use crate::write::WorkbookWriter;
use crate::{SheetsError, Workbook};

/// The sheet at `which` protected with `password` (none: anyone unprotects it), allowing
/// `allowed` (Excel's default: [`Allowance::DEFAULT`]).
///
/// # Errors
/// [`Refused`]: `not_a_worksheet`, `strict`, `not_writable` (the host's policy must cover
/// the whole sheet), `already_protected` (with a password it was not given); a part that
/// cannot be read.
pub fn protect_sheet(
    book: &Workbook,
    which: usize,
    password: Option<&str>,
    allowed: &[Allowance],
    policy: Option<&Allowed>,
) -> Result<Managed, Refused> {
    let sheet = book.sheets().get(which).ok_or(SheetsError::NotAWorkbook)?;
    if sheet.kind.as_deref() != Some("worksheet") || sheet.part.is_none() {
        return Err(refused("not_a_worksheet", None));
    }
    guard(book, Some(sheet), policy, false)?;
    let mut writer = WorkbookWriter::for_edit(book.package().clone())?;
    let name = sheet.stored_name();
    if let Some(found) = writer.protection(name)?.filter(|p| on(p.attribute(None, "sheet"))) {
        let same = Allowance::ALL
            .iter()
            .all(|a| a.allowed_by(&found) == allowed.contains(a));
        match opens(&found, password) {
            Opening::NoPassword if password.is_none() && same => {
                return Ok(unchanged("protect", sheet, "the sheet is protected so already"));
            }
            Opening::Opens if same => {
                return Ok(unchanged("protect", sheet, "the sheet is protected so already"));
            }
            Opening::NoPassword => {}
            _ => {
                return Err(refused(
                    "already_protected",
                    "it is protected with a password: unprotect it with that password first, then protect it as \
                     wanted"
                        .to_owned(),
                ))
            }
        }
    }
    let attributes = protection_attributes(password, allowed)?;
    writer.put_protection(name, Some(&attributes))?;
    changed("protect", book, which, writer)
}

/// The sheet at `which` unprotected with `password`, or with `force` whatever its password.
///
/// # Errors
/// [`Refused`]: `password_needed`, `wrong_password`, `unchecked_password` (a hash not read
/// here), `strict`, `not_writable`; a part that cannot be read.
pub fn unprotect_sheet(
    book: &Workbook,
    which: usize,
    password: Option<&str>,
    force: bool,
    policy: Option<&Allowed>,
) -> Result<Managed, Refused> {
    let sheet = book.sheets().get(which).ok_or(SheetsError::NotAWorkbook)?;
    if sheet.kind.as_deref() != Some("worksheet") || sheet.part.is_none() {
        return Ok(unchanged("unprotect", sheet, "the sheet holds no cells to protect"));
    }
    guard(book, Some(sheet), policy, false)?;
    let mut writer = WorkbookWriter::for_edit(book.package().clone())?;
    let name = sheet.stored_name();
    let Some(found) = writer.protection(name)?.filter(|p| on(p.attribute(None, "sheet"))) else {
        return Ok(unchanged("unprotect", sheet, "the sheet is not protected"));
    };
    if !force {
        match opens(&found, password) {
            Opening::NoPassword | Opening::Opens => {}
            Opening::Needed => return Err(refused("password_needed", None)),
            Opening::Wrong => return Err(refused("wrong_password", None)),
            Opening::Unchecked(why) => return Err(refused("unchecked_password", why)),
        }
    }
    writer.put_protection(name, None)?;
    let mut managed = changed("unprotect", book, which, writer)?;
    if force && !matches!(opens(&found, None), Opening::NoPassword) {
        managed.change.note = Some("its password was not checked (force)".to_owned());
    }
    Ok(managed)
}

/// What `writer`'s change to the sheet at `which` did.
fn changed(action: &'static str, book: &Workbook, which: usize, writer: WorkbookWriter) -> Result<Managed, Refused> {
    let sheet = book.sheets().get(which).ok_or(SheetsError::NotAWorkbook)?;
    Ok(Managed {
        change: SheetChange {
            action,
            sheet: sheet.stored_name().to_owned(),
            id: sheet.id,
            changed: true,
            ..SheetChange::default()
        },
        package: writer.finish_package()?,
    })
}
