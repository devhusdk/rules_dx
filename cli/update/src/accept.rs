use dx_error::DxError;

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub identity: Vec<(&'static str, String)>,
    pub rest: Vec<(&'static str, String)>,
    pub table: &'static str,
}

#[inline]
pub fn append_entries(
    text: Option<&str>,
    header: &str,
    entries: &[Entry],
) -> Result<Option<String>, DxError> {
    let existing = text.filter(|body| !body.trim().is_empty());
    let source = existing.map_or_else(|| format!("{header}\n"), str::to_owned);
    let mut doc: DocumentMut = source
        .parse()
        .map_err(|error| DxError::failure(format!("invalid TOML: {error}")))?;
    let mut lead = doc.is_empty().then(|| {
        let mut comment = doc.trailing().as_str().unwrap_or_default().to_owned();
        if !comment.ends_with('\n') {
            comment.push('\n');
        }
        comment
    });
    let mut added = false;
    for entry in entries {
        if holds(&doc, entry) {
            continue;
        }
        let mut table = Table::new();
        for pair in entry.identity.iter().chain(&entry.rest) {
            drop(table.insert(pair.0, value(pair.1.as_str())));
        }
        if let Some(prefix) = lead.take() {
            table.decor_mut().set_prefix(prefix);
            doc.set_trailing("");
        }
        let item = doc
            .entry(entry.table)
            .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()));
        let tables = item.as_array_of_tables_mut().ok_or_else(|| {
            DxError::failure(format!("{} is not an array of tables", entry.table))
        })?;
        tables.push(table);
        added = true;
    }
    Ok(added.then(|| doc.to_string()))
}

fn holds(doc: &DocumentMut, entry: &Entry) -> bool {
    let Some(tables) = doc.get(entry.table).and_then(Item::as_array_of_tables) else {
        return false;
    };
    tables.iter().any(|table| {
        entry
            .identity
            .iter()
            .all(|pair| table.get(pair.0).and_then(Item::as_str) == Some(pair.1.as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exception(advisory: &str) -> Entry {
        Entry {
            table: "exception",
            identity: vec![
                ("advisory", advisory.to_owned()),
                ("package", "left-pad".to_owned()),
                ("set", "npm".to_owned()),
                ("versions", "=1.0.0".to_owned()),
            ],
            rest: vec![
                ("reason", "waiting on upstream".to_owned()),
                ("expires", "2030-01-01".to_owned()),
            ],
        }
    }

    fn exceptions(text: &str) -> Vec<Vec<(String, String)>> {
        let doc: DocumentMut = text.parse().expect("valid TOML");
        doc["exception"]
            .as_array_of_tables()
            .expect("exception tables")
            .iter()
            .map(|table| {
                table
                    .iter()
                    .map(|(key, item)| (key.to_owned(), item.as_str().expect("string").to_owned()))
                    .collect()
            })
            .collect()
    }

    fn fields(entry: &Entry) -> Vec<(String, String)> {
        entry
            .identity
            .iter()
            .chain(&entry.rest)
            .map(|pair| (pair.0.to_owned(), pair.1.clone()))
            .collect()
    }

    #[test]
    fn a_missing_file_starts_with_the_header() {
        let out = append_entries(None, "#:schema https://example/x.json", &[exception("A-1")])
            .expect("appends")
            .expect("changed");
        assert!(out.starts_with("#:schema https://example/x.json\n"));
        assert_eq!(exceptions(&out), [fields(&exception("A-1"))]);
    }

    #[test]
    fn a_comment_only_file_keeps_its_comment_first() {
        for before in ["# keep me\n", "# keep me"] {
            let out = append_entries(Some(before), "", &[exception("A-1")])
                .expect("appends")
                .expect("changed");
            assert!(
                out.starts_with("# keep me\n[[exception]]\n"),
                "{before:?}: {out}"
            );
        }
    }

    #[test]
    fn comments_and_order_are_kept() {
        let before = "# top\n\n# keep me\nfail_on = [\"vulnerability\"]\n";
        let out = append_entries(Some(before), "", &[exception("A-1")])
            .expect("appends")
            .expect("changed");
        assert!(out.starts_with(before));
    }

    #[test]
    fn an_existing_entry_is_not_duplicated() {
        let first = append_entries(None, "", &[exception("A-1")])
            .expect("appends")
            .expect("changed");
        assert_eq!(
            append_entries(Some(&first), "", &[exception("A-1")]).expect("appends"),
            None
        );
        let second = append_entries(Some(&first), "", &[exception("A-2")])
            .expect("appends")
            .expect("changed");
        assert_eq!(
            exceptions(&second),
            [fields(&exception("A-1")), fields(&exception("A-2"))]
        );
    }
}
