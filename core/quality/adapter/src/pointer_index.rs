use std::collections::BTreeMap;

use quality_manifest::yaml_index::{Index, SyntaxAt, escape};

struct Lines<'a> {
    starts: Vec<usize>,
    text: &'a str,
}

impl<'a> Lines<'a> {
    fn at(&self, offset: usize) -> Result<(u64, u64), SyntaxAt> {
        let clamped = offset.min(self.text.len());
        let line = self
            .starts
            .partition_point(|start| *start <= clamped)
            .saturating_sub(1);
        let mut end = clamped;
        while !self.text.is_char_boundary(end) {
            end -= 1;
        }
        let span = self
            .starts
            .get(line)
            .and_then(|from| self.text.get(*from..end))
            .ok_or_else(|| SyntaxAt::new(line, 0, "the offset is outside the indexed text"))?;
        Ok((line as u64 + 1, span.chars().count() as u64 + 1))
    }

    fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
        Self { starts, text }
    }
}

/// Indexes TOML text by JSON Pointer.
///
/// # Errors
///
/// Returns an error at the first TOML syntax error.
pub fn toml_index(text: &str) -> Result<Index, SyntaxAt> {
    let lines = Lines::new(text);
    let doc = match toml_edit::Document::parse(text) {
        Ok(doc) => doc,
        Err(err) => {
            let at = err.span().map_or(0, |span| span.start);
            let (line, column) = lines.at(at)?;
            return Err(SyntaxAt::new(
                usize::try_from(line).unwrap_or(usize::MAX),
                usize::try_from(column).map_or(0, |column| column - 1),
                err.message(),
            ));
        }
    };
    let mut index = Index::root_only();
    if let toml_edit::Item::Table(ref root) = *doc.as_item() {
        walk_table(root, "", (1, 1), &lines, &mut index.pointers)?;
    }
    Ok(index)
}

fn start(
    span: Option<core::ops::Range<usize>>,
    lines: &Lines<'_>,
    or: (u64, u64),
) -> Result<(u64, u64), SyntaxAt> {
    span.map_or(Ok(or), |span| lines.at(span.start))
}

fn walk_table(
    table: &toml_edit::Table,
    pointer: &str,
    parent: (u64, u64),
    lines: &Lines<'_>,
    out: &mut BTreeMap<String, (u64, u64)>,
) -> Result<(), SyntaxAt> {
    for (name, item) in table {
        let key_at = table.key(name).and_then(toml_edit::Key::span);
        let at = start(key_at.or_else(|| item.span()), lines, parent)?;
        walk_item(item, &format!("{pointer}/{}", escape(name)), at, lines, out)?;
    }
    Ok(())
}

fn walk_inline(
    table: &toml_edit::InlineTable,
    pointer: &str,
    parent: (u64, u64),
    lines: &Lines<'_>,
    out: &mut BTreeMap<String, (u64, u64)>,
) -> Result<(), SyntaxAt> {
    for (name, value) in table {
        let key_at = table.key(name).and_then(toml_edit::Key::span);
        let at = start(key_at.or_else(|| value.span()), lines, parent)?;
        walk_value(
            value,
            &format!("{pointer}/{}", escape(name)),
            at,
            lines,
            out,
        )?;
    }
    Ok(())
}

fn walk_item(
    item: &toml_edit::Item,
    pointer: &str,
    at: (u64, u64),
    lines: &Lines<'_>,
    out: &mut BTreeMap<String, (u64, u64)>,
) -> Result<(), SyntaxAt> {
    let _: &mut (u64, u64) = out.entry(pointer.to_owned()).or_insert(at);
    match *item {
        toml_edit::Item::Table(ref table) => walk_table(table, pointer, at, lines, out),
        toml_edit::Item::ArrayOfTables(ref tables) => {
            for (n, table) in tables.iter().enumerate() {
                let here = start(table.span(), lines, at)?;
                let child = format!("{pointer}/{n}");
                let _: &mut (u64, u64) = out.entry(child.clone()).or_insert(here);
                walk_table(table, &child, here, lines, out)?;
            }
            Ok(())
        }
        toml_edit::Item::Value(ref value) => walk_value(value, pointer, at, lines, out),
        toml_edit::Item::None => Ok(()),
    }
}

fn walk_value(
    value: &toml_edit::Value,
    pointer: &str,
    at: (u64, u64),
    lines: &Lines<'_>,
    out: &mut BTreeMap<String, (u64, u64)>,
) -> Result<(), SyntaxAt> {
    let _: &mut (u64, u64) = out.entry(pointer.to_owned()).or_insert(at);
    match *value {
        toml_edit::Value::Array(ref array) => {
            for (n, member) in array.iter().enumerate() {
                let here = start(member.span(), lines, at)?;
                walk_value(member, &format!("{pointer}/{n}"), here, lines, out)?;
            }
            Ok(())
        }
        toml_edit::Value::InlineTable(ref table) => walk_inline(table, pointer, at, lines, out),
        toml_edit::Value::String(_)
        | toml_edit::Value::Integer(_)
        | toml_edit::Value::Float(_)
        | toml_edit::Value::Boolean(_)
        | toml_edit::Value::Datetime(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_tables_arrays_dotted_and_inline_keys() {
        let text = "a.b = 1\n[t]\nx = 2\n[[h]]\nn = 1\n[[h]]\nn = 2\ni = { p = 3 }\n";
        let index = toml_index(text).expect("toml");
        assert_eq!(index.locate("/a/b"), (1, 3));
        assert_eq!(index.locate("/t/x"), (3, 1));
        assert_eq!(index.locate("/h/0/n"), (5, 1));
        assert_eq!(index.locate("/h/1/n"), (7, 1));
        assert_eq!(index.locate("/h/1/i/p"), (8, 7));
        let _unused = toml_index("a = \n").unwrap_err();
    }
}
