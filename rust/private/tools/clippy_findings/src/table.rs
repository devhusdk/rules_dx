//! Reads and writes the clippy debt table in `clippy_debt.bzl`.
use alloc::collections::BTreeMap;
use core::fmt::{self, Write as _};

fn header(canonical_host: &str) -> String {
    format!(
        "\"\"\"Clippy findings per lint that each rules_dx Rust target may keep: {canonical_host} counts must match exactly, every other host records the findings only it sees and its record must match exactly.\"\"\"\n\n"
    )
}

const OPEN: &str = "CLIPPY_DEBT = {";

const EMPTY: &str = "CLIPPY_DEBT = {}";

/// Finding counts per lint.
pub(crate) type Counts = BTreeMap<String, u64>;

/// Counts per host platform key, then per `pkg:name` target key.
pub(crate) type Table = BTreeMap<String, BTreeMap<String, Counts>>;

/// Renders the table as the generated `clippy_debt.bzl`.
pub(crate) fn render(table: &Table, canonical_host: &str) -> String {
    let mut text = header(canonical_host);
    if table.is_empty() {
        text.push_str(EMPTY);
        text.push('\n');
        return text;
    }
    text.push_str(OPEN);
    text.push('\n');
    for (host, targets) in table {
        let _host_line: fmt::Result = writeln!(text, "    \"{host}\": {{");
        for (target, counts) in targets {
            let _target_line: fmt::Result = writeln!(text, "        \"{target}\": {{");
            for (lint, count) in counts {
                let _lint_line: fmt::Result = writeln!(text, "            \"{lint}\": {count},");
            }
            text.push_str("        },\n");
        }
        text.push_str("    },\n");
    }
    text.push_str("}\n");
    text
}

/// Parses a `clippy_debt.bzl` that `render` wrote.
pub(crate) fn parse(text: &str) -> Result<Table, String> {
    let mut lines = text
        .lines()
        .enumerate()
        .map(|(index, line)| (index.saturating_add(1), line))
        .skip_while(|entry| !entry.1.starts_with("CLIPPY_DEBT = "));
    let mut table = Table::new();
    match lines.next() {
        Some((_, EMPTY)) => return expect_end(lines).map(|()| table),
        Some((_, OPEN)) => {}
        Some((number, line)) => return Err(unexpected(number, line)),
        None => return Err(format!("no `{OPEN}` line")),
    }
    let mut host: Option<String> = None;
    let mut target: Option<String> = None;
    while let Some((number, line)) = lines.next() {
        match (line, host.clone(), target.clone()) {
            ("}", None, None) => return expect_end(lines).map(|()| table),
            ("    },", Some(_), None) => host = None,
            ("        },", Some(_), Some(_)) => target = None,
            (_, None, None) => host = Some(key(number, line, "    ", ": {")?),
            (_, Some(current), None) => {
                let name = key(number, line, "        ", ": {")?;
                let _previous = table
                    .entry(current)
                    .or_default()
                    .insert(name.clone(), Counts::new());
                target = Some(name);
            }
            (_, Some(current_host), Some(current_target)) => {
                let (lint, count) = count_line(number, line)?;
                let _previous = table
                    .entry(current_host)
                    .or_default()
                    .entry(current_target)
                    .or_default()
                    .insert(lint, count);
            }
            (_, None, Some(_)) => return Err(unexpected(number, line)),
        }
    }
    Err("the table has no closing `}`".to_owned())
}

/// Sets the counts of one target on one host, dropping empty entries.
pub(crate) fn set(table: &mut Table, host: &str, target: &str, counts: Counts) {
    let targets = table.entry(host.to_owned()).or_default();
    if counts.is_empty() {
        let _removed = targets.remove(target);
    } else {
        let _previous = targets.insert(target.to_owned(), counts);
    }
    if targets.is_empty() {
        let _removed = table.remove(host);
    }
}

fn expect_end<'text>(mut lines: impl Iterator<Item = (usize, &'text str)>) -> Result<(), String> {
    lines
        .find(|entry| !entry.1.trim().is_empty())
        .map_or(Ok(()), |(number, line)| Err(unexpected(number, line)))
}

fn key(number: usize, line: &str, indent: &str, suffix: &str) -> Result<String, String> {
    line.strip_prefix(indent)
        .and_then(|rest| rest.strip_suffix(suffix))
        .and_then(quoted)
        .ok_or_else(|| unexpected(number, line))
}

fn count_line(number: usize, line: &str) -> Result<(String, u64), String> {
    line.strip_prefix("            ")
        .and_then(|rest| rest.strip_suffix(','))
        .and_then(|rest| rest.split_once(": "))
        .and_then(|(lint, count)| Some((quoted(lint)?, count.parse().ok()?)))
        .ok_or_else(|| unexpected(number, line))
}

fn quoted(text: &str) -> Option<String> {
    text.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .filter(|inner| !inner.is_empty() && !inner.contains(['"', '\\']))
        .map(str::to_owned)
}

fn unexpected(number: usize, line: &str) -> String {
    format!("line {number}: unexpected {line:?}")
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;

    use super::{Counts, Table, parse, render, set};

    fn counts(entries: &[(&str, u64)]) -> Counts {
        entries
            .iter()
            .map(|&(lint, count)| (lint.to_owned(), count))
            .collect()
    }

    #[test]
    fn render_then_parse_round_trips() {
        let mut table = Table::new();
        set(
            &mut table,
            "linux_x86_64",
            "cli/a:a",
            counts(&[("clippy::unwrap_used", 2), ("clippy::panic", 1)]),
        );
        set(
            &mut table,
            "windows_x86_64",
            "cli/a:a",
            counts(&[("clippy::indexing_slicing", 1)]),
        );
        let text = render(&table, "linux_x86_64");
        assert!(text.contains(
            "    \"linux_x86_64\": {\n        \"cli/a:a\": {\n            \"clippy::panic\": 1,\n            \"clippy::unwrap_used\": 2,\n        },\n    },\n"
        ));
        assert_eq!(parse(&text), Ok(table));
    }

    #[test]
    fn an_empty_entry_drops_the_target_and_its_host() {
        let mut table = Table::new();
        set(
            &mut table,
            "linux_x86_64",
            "cli/a:a",
            counts(&[("clippy::panic", 1)]),
        );
        set(&mut table, "linux_x86_64", "cli/a:a", Counts::new());
        assert_eq!(table, Table::new());
        assert_eq!(parse(&render(&table, "linux_x86_64")), Ok(Table::new()));
    }

    #[test]
    fn rejects_a_hand_written_line() {
        let text = "CLIPPY_DEBT = {\n    \"linux_x86_64\": {\n        \"cli/a:a\": {\n            \"clippy::panic\": one,\n        },\n    },\n}\n";
        assert_eq!(
            parse(text),
            Err("line 4: unexpected \"            \\\"clippy::panic\\\": one,\"".to_owned())
        );
    }

    #[test]
    fn the_checked_in_table_is_in_its_generated_form() {
        let key = env::var("DX_CLIPPY_DEBT_FILE").expect("DX_CLIPPY_DEBT_FILE must be set");
        let runfiles = runfiles::Runfiles::create().expect("the runfiles must open");
        let path = runfiles
            .rlocation(&key)
            .expect("the clippy debt table must be in the runfiles");
        let text = fs::read_to_string(path).expect("the clippy debt table must be readable");
        let canonical =
            env::var("DX_CLIPPY_CANONICAL_HOST").expect("DX_CLIPPY_CANONICAL_HOST must be set");
        assert_eq!(
            parse(&text).map(|table| render(&table, &canonical)),
            Ok(text)
        );
    }
}
