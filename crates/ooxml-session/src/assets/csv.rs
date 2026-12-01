//! Owns: a catalogue's CSV index read as Python's `csv.DictReader` reads one in its default
//! (`excel`) dialect: fields split at commas, a field in double quotes may hold commas,
//! line breaks and doubled quotes, a blank line is no row; the first row names the columns,
//! a short row's missing fields are empty and a long row's extra fields are dropped.
//!
//! Must not: read anything but text already decoded.

/// The rows of `text`, each split into its fields.
fn rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut started = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => {
                quoted = true;
                started = true;
            }
            ',' => {
                row.push(std::mem::take(&mut field));
                started = true;
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                if started || !field.is_empty() {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                started = false;
            }
            c => {
                field.push(c);
                started = true;
            }
        }
    }
    if started || !field.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// The header's column names (stripped) and each later row as `(column, value)` pairs, the
/// values stripped, in the header's order.
pub(super) fn dict_rows(text: &str) -> (Vec<String>, Vec<Vec<(String, String)>>) {
    let mut all = rows(text).into_iter();
    let header: Vec<String> = all
        .next()
        .unwrap_or_default()
        .iter()
        .map(|name| name.trim().to_owned())
        .collect();
    let rows = all
        .map(|row| {
            header
                .iter()
                .enumerate()
                .map(|(at, name)| (name.clone(), row.get(at).map_or("", |v| v.trim()).to_owned()))
                .collect()
        })
        .collect();
    (header, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_fields_and_blank_lines() {
        let (header, rows) = dict_rows("id, file ,keywords\r\n\r\na,\"x,y.svg\",\"one;\"\"two\"\"\"\nb\n");
        assert_eq!(header, ["id", "file", "keywords"]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1], ("file".to_owned(), "x,y.svg".to_owned()));
        assert_eq!(rows[0][2].1, "one;\"two\"");
        assert_eq!(rows[1][1].1, "", "a short row's missing field is empty");
    }
}
