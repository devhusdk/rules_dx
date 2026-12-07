use alloc::collections::BTreeMap;
use clippy_debt_table::{Table, allowed, parse};
use dx_output::{DiagnosticEvent, Severity};
use dx_path::label::Label;
use std::fs;
use std::path::Path;

const TOOL: &str = "clippy";

const LEDGER: &str = "clippy_debt.json";

const CANONICAL_HOST: &str = "linux_x86_64";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    lint: String,
    name: String,
    package: String,
}

fn target_key(label: &str) -> Option<(String, String)> {
    let parsed = Label::parse(label)?;
    Some((parsed.package.to_owned(), parsed.name.to_owned()))
}

fn keys(diagnostic: &DiagnosticEvent) -> Vec<Key> {
    let Some(lint) = diagnostic.rule.as_ref().filter(|_| diagnostic.tool == TOOL) else {
        return Vec::new();
    };
    let mut keys: Vec<Key> = diagnostic
        .origins
        .iter()
        .filter_map(|origin| target_key(&origin.target))
        .map(|(package, name)| Key {
            package,
            name,
            lint: lint.clone(),
        })
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

fn ledger(workspace: &Path, package: &str) -> Table {
    let path = workspace.join(package).join(LEDGER);
    fs::read_to_string(path)
        .ok()
        .and_then(|text| parse(&text).ok())
        .unwrap_or_default()
}

pub(crate) fn apply(workspace: &Path, hosts: &[String], status: &mut Vec<DiagnosticEvent>) {
    let mut actual: BTreeMap<Key, u64> = BTreeMap::new();
    for diagnostic in status.iter() {
        for key in keys(diagnostic) {
            let count = actual.entry(key).or_default();
            *count = count.saturating_add(1);
        }
    }
    let host_names: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let mut tables: BTreeMap<String, Table> = BTreeMap::new();
    let mut within: BTreeMap<Key, bool> = BTreeMap::new();
    let mut over: Vec<DiagnosticEvent> = Vec::new();
    for (key, &count) in &actual {
        let (package, name, lint) = (&key.package, &key.name, &key.lint);
        let table = tables
            .entry(package.clone())
            .or_insert_with(|| ledger(workspace, package));
        let ledger_count = allowed(table, CANONICAL_HOST, &host_names, name, lint);
        let covered = count <= ledger_count;
        let _unused = within.insert(key.clone(), covered);
        if ledger_count > 0 && !covered {
            over.push(DiagnosticEvent {
                path: Some(format!("{package}/{LEDGER}")),
                rule: Some(lint.clone()),
                ..DiagnosticEvent::new(
                    Severity::Error,
                    TOOL,
                    format!(
                        "//{package}:{name} {lint}: {count} findings, ledger allows {ledger_count}"
                    ),
                )
            });
        }
    }
    status.retain(|diagnostic| {
        let diagnostic_keys = keys(diagnostic);
        diagnostic_keys.is_empty()
            || !diagnostic_keys
                .iter()
                .all(|key| within.get(key).copied().unwrap_or(false))
    });
    status.extend(over);
}

#[cfg(test)]
mod tests {
    use super::apply;
    use dx_output::{DiagnosticEvent, Origin, Severity};
    use std::fs;

    const LINT: &str = "clippy::unwrap_in_result";

    const LEDGER: &str = r#"{"linux_x86_64": {"lib": {"clippy::unwrap_in_result": 2}}}"#;

    fn finding(target: &str) -> DiagnosticEvent {
        DiagnosticEvent {
            rule: Some(LINT.to_owned()),
            origins: vec![Origin {
                configuration: None,
                producer: target.to_owned(),
                target: target.to_owned(),
            }],
            ..DiagnosticEvent::new(Severity::Warning, "clippy", "unwrap in result")
        }
    }

    fn run(ledger: Option<&str>, hosts: &[&str], found: usize) -> Vec<DiagnosticEvent> {
        let workspace = tempfile::tempdir().expect("tempdir");
        let package = workspace.path().join("pkg");
        fs::create_dir_all(&package).expect("package dir");
        if let Some(text) = ledger {
            fs::write(package.join("clippy_debt.json"), text).expect("ledger");
        }
        let mut status = vec![finding("//pkg:lib"); found];
        let names: Vec<String> = hosts.iter().map(|host| (*host).to_owned()).collect();
        apply(workspace.path(), &names, &mut status);
        status
    }

    #[test]
    fn counts_at_or_under_the_ledger_are_not_findings() {
        for found in [1, 2] {
            assert_eq!(
                run(Some(LEDGER), &["linux_x86_64"], found),
                Vec::new(),
                "{found} findings"
            );
        }
    }

    #[test]
    fn counts_over_the_ledger_fail_naming_target_lint_ledger_and_actual() {
        let left = run(Some(LEDGER), &["linux_x86_64"], 3);
        let summary = left
            .iter()
            .find(|diagnostic| diagnostic.severity == Severity::Error)
            .expect("a summary finding");
        assert_eq!(
            summary.message,
            "//pkg:lib clippy::unwrap_in_result: 3 findings, ledger allows 2"
        );
        assert_eq!(left.len(), 4, "{left:?}");
    }

    #[test]
    fn lints_without_a_ledger_entry_keep_failing() {
        for ledger in [None, Some(r#"{"linux_x86_64": {"lib": {"clippy::panic": 5}}}"#)] {
            let left = run(ledger, &["linux_x86_64"], 1);
            assert_eq!(left.len(), 1, "{left:?}");
            assert_eq!(left.first().map(|entry| entry.severity), Some(Severity::Warning));
        }
    }

    #[test]
    fn another_hosts_entry_adds_to_the_canonical_count() {
        let ledger = r#"{"linux_x86_64": {"lib": {"clippy::unwrap_in_result": 1}}, "windows_x86_64": {"lib": {"clippy::unwrap_in_result": 1}}}"#;
        assert_eq!(run(Some(ledger), &["windows_x86_64"], 2), Vec::new());
        assert_eq!(run(Some(ledger), &["linux_x86_64"], 2).len(), 3);
    }
}
