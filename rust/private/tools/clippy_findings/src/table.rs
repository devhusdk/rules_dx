//! The clippy debt table and the counts it allows.
extern crate alloc;

use alloc::collections::BTreeMap;

/// Lint name to finding count.
pub type Counts = BTreeMap<String, u64>;

/// Host to target name to counts.
pub type Table = BTreeMap<String, BTreeMap<String, Counts>>;

/// Renders the table as the pretty JSON the ledger file holds.
///
/// # Errors
///
/// Returns the serializer error text.
#[inline]
pub fn render(table: &Table) -> Result<String, String> {
    serde_json::to_string_pretty(table)
        .map(|mut text| {
            text.push('\n');
            text
        })
        .map_err(|error| error.to_string())
}

/// Parses the ledger file text; empty text is an empty table.
///
/// # Errors
///
/// Returns the parser error text.
#[inline]
pub fn parse(text: &str) -> Result<Table, String> {
    if text.trim().is_empty() {
        return Ok(Table::new());
    }
    serde_json::from_str(text).map_err(|error| error.to_string())
}

/// Records the counts of a target on a host, dropping the entry when the counts are empty.
#[inline]
pub fn set(table: &mut Table, host: &str, target: &str, counts: Counts) {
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

/// The count the ledger allows a target for a lint: the canonical host's entry plus, off the canonical host, the entry of each other host listed.
#[must_use]
#[inline]
pub fn allowed(
    table: &Table,
    canonical_host: &str,
    hosts: &[&str],
    target: &str,
    lint: &str,
) -> u64 {
    let recorded = |host: &str| {
        table
            .get(host)
            .and_then(|targets| targets.get(target))
            .and_then(|counts| counts.get(lint))
            .copied()
            .unwrap_or_default()
    };
    hosts
        .iter()
        .filter(|host| **host != canonical_host)
        .fold(recorded(canonical_host), |total, host| {
            total.saturating_add(recorded(host))
        })
}

#[cfg(test)]
mod tests {
    use super::{Counts, Table, allowed, parse, render, set};

    fn counts(entries: &[(&str, u64)]) -> Counts {
        entries
            .iter()
            .map(|&(lint, count)| (lint.to_owned(), count))
            .collect()
    }

    fn sample() -> Table {
        let mut table = Table::new();
        set(
            &mut table,
            "linux_x86_64",
            "a",
            counts(&[("clippy::unwrap_used", 2), ("clippy::panic", 1)]),
        );
        set(
            &mut table,
            "windows_x86_64",
            "a",
            counts(&[("clippy::indexing_slicing", 1)]),
        );
        table
    }

    #[test]
    fn render_then_parse_round_trips() {
        let table = sample();
        let text = render(&table).expect("the table must render");
        assert!(text.ends_with("}\n"), "{text}");
        assert_eq!(parse(&text), Ok(table));
    }

    #[test]
    fn renders_hosts_targets_and_lints_in_sorted_order() {
        assert_eq!(
            render(&sample()),
            Ok(concat!(
                "{\n",
                "  \"linux_x86_64\": {\n",
                "    \"a\": {\n",
                "      \"clippy::panic\": 1,\n",
                "      \"clippy::unwrap_used\": 2\n",
                "    }\n",
                "  },\n",
                "  \"windows_x86_64\": {\n",
                "    \"a\": {\n",
                "      \"clippy::indexing_slicing\": 1\n",
                "    }\n",
                "  }\n",
                "}\n"
            )
            .to_owned())
        );
    }

    #[test]
    fn an_empty_entry_drops_the_target_and_its_host() {
        let mut table = sample();
        set(&mut table, "linux_x86_64", "a", Counts::new());
        set(&mut table, "windows_x86_64", "a", Counts::new());
        assert_eq!(table, Table::new());
    }

    #[test]
    fn an_empty_file_is_an_empty_table() {
        assert_eq!(parse(" \n"), Ok(Table::new()));
    }

    #[test]
    fn rejects_a_count_that_is_not_a_number() {
        let _error1 = parse("{\"linux_x86_64\": {\"a\": {\"clippy::panic\": \"one\"}}}")
            .expect_err("expected an error");
    }

    #[test]
    fn allowed_adds_each_listed_host_to_the_canonical_entry() {
        let table = sample();
        let count =
            |hosts: &[&str]| allowed(&table, "linux_x86_64", hosts, "a", "clippy::unwrap_used");
        assert_eq!(count(&["linux_x86_64"]), 2);
        assert_eq!(count(&["windows_x86_64"]), 2);
        assert_eq!(
            allowed(
                &table,
                "linux_x86_64",
                &["linux_x86_64", "windows_x86_64"],
                "a",
                "clippy::indexing_slicing"
            ),
            1
        );
        assert_eq!(
            allowed(
                &table,
                "linux_x86_64",
                &["linux_x86_64"],
                "b",
                "clippy::panic"
            ),
            0
        );
    }
}
