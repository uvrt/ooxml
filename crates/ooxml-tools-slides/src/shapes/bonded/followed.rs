//! Owns: what an edit did to the icons tied to a table's cells ([`Followed`]), two edits' as one
//! ([`merged`]), and what a reply's checks say of it ([`into_checks`]).
//!
//! Must not: tell a fault: what is told here is done, and asks for nothing. An icon that stands wrong is
//! `check`'s to tell, with a `fix`.

use serde_json::{Map, Value};

/// The most tables a reply names, and icons of each.
const TABLES: usize = 10;
const ICONS: usize = 10;

/// What an edit did to the icons of a table, by address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Followed {
    /// The table.
    pub table: String,
    /// The icons moved along with its cells.
    pub moved: Vec<String>,
    /// Those deleted with their row, their column or the table.
    pub gone: Vec<String>,
    /// Those tied to it no longer: they stood outside their cell.
    pub loose: Vec<String>,
}

impl Followed {
    /// What it says of the icons, each list under its name in a reply.
    fn lists(&self) -> impl Iterator<Item = (&'static str, &Vec<String>)> {
        let lists = [
            ("moved_along", &self.moved),
            ("deleted_with_cell", &self.gone),
            ("let_go", &self.loose),
        ];
        lists.into_iter().filter(|(_, icons)| !icons.is_empty())
    }

    /// Whether anything became of any icon.
    pub(crate) fn any(&self) -> bool {
        self.lists().next().is_some()
    }
}

/// Two edits' as one: what became of each icon in the end.
#[must_use]
pub fn merged(mut earlier: Vec<Followed>, later: Vec<Followed>) -> Vec<Followed> {
    for mut now in later {
        let Some(was) = earlier.iter_mut().find(|was| was.table == now.table) else {
            earlier.push(now);
            continue;
        };
        now.moved.retain(|icon| !was.moved.contains(icon));
        was.moved.append(&mut now.moved);
        was.moved
            .retain(|icon| !now.gone.contains(icon) && !now.loose.contains(icon));
        was.gone.append(&mut now.gone);
        was.loose.append(&mut now.loose);
    }
    earlier
}

/// `checks` with what became of the icons, an entry a table, and how many tables more there are
/// (`icons_left_out`).
pub fn into_checks(followed: &[Followed], checks: &mut Map<String, Value>) {
    let entry = |table: &Followed| {
        let mut entry = Map::from_iter([("table".to_owned(), Value::from(table.table.as_str()))]);
        for (name, icons) in table.lists() {
            entry.insert(name.into(), icons.iter().take(ICONS).cloned().collect());
            if icons.len() > ICONS {
                entry.insert(format!("{name}_more"), Value::from(icons.len() - ICONS));
            }
        }
        Value::Object(entry)
    };
    if !followed.is_empty() {
        checks.insert("icons".into(), followed.iter().take(TABLES).map(entry).collect());
    }
    if followed.len() > TABLES {
        checks.insert("icons_left_out".into(), Value::from(followed.len() - TABLES));
    }
}
