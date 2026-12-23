use dx_error::DxError;

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value, value};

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
    let mut changed = false;
    for entry in entries {
        if let Some(renewed) = renew(&mut doc, entry) {
            changed |= renewed;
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
        changed = true;
    }
    Ok(changed.then(|| doc.to_string()))
}

fn holds(table: &Table, pair: &(&'static str, String)) -> bool {
    table.get(pair.0).and_then(Item::as_str) == Some(pair.1.as_str())
}

fn renew(doc: &mut DocumentMut, entry: &Entry) -> Option<bool> {
    let tables = doc.get_mut(entry.table)?.as_array_of_tables_mut()?;
    let mut renewed = None;
    for table in tables
        .iter_mut()
        .filter(|table| entry.identity.iter().all(|pair| holds(table, pair)))
    {
        let mut changed = false;
        for pair in &entry.rest {
            if holds(table, pair) {
                continue;
            }
            changed = true;
            let mut fresh = Value::from(pair.1.as_str());
            if let Some(old) = table.get_mut(pair.0).and_then(Item::as_value_mut) {
                *fresh.decor_mut() = old.decor().clone();
                *old = fresh;
            } else {
                drop(table.insert(pair.0, Item::Value(fresh)));
            }
        }
        renewed = Some(renewed.unwrap_or(false) || changed);
    }
    renewed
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
    fn an_entry_with_a_new_reason_or_expiry_is_renewed_in_place() {
        let before = "[[exception]]\nadvisory = \"A-1\"\npackage = \"left-pad\"\nset = \"npm\"\nversions = \"=1.0.0\"\nreason = \"old\"\n# reviewed yearly\nexpires = \"2020-01-01\" # soon\n\n[[exception]]\nadvisory = \"A-2\"\n";
        let out = append_entries(Some(before), "", &[exception("A-1")]).expect("renews");
        let after = before
            .replace("old", "waiting on upstream")
            .replace("2020", "2030");
        assert_eq!(out.as_deref(), Some(after.as_str()));
        assert_eq!(
            append_entries(Some(&after), "", &[exception("A-1")]).expect("keeps"),
            None
        );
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
