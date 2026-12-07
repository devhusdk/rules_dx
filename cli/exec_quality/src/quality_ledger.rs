use alloc::collections::{BTreeMap, BTreeSet};
use clippy_debt_table::{Table, allowed, parse};
use dx_output::{DiagnosticEvent, Origin, Severity};
use dx_path::label::Label;
use dx_plan::args::Command;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

const TOOL: &str = "clippy";

const LEDGER: &str = "clippy_debt.json";

const CANONICAL_HOST: &str = "linux_x86_64";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    host: String,
    lint: String,
    name: String,
    package: String,
}

pub(crate) fn ledger_hosts(platforms: &[String], host: Option<String>) -> Vec<String> {
    if platforms.is_empty() {
        host.into_iter().collect()
    } else {
        platforms.to_vec()
    }
}

fn ledger_path(package: &str) -> String {
    if package.is_empty() {
        LEDGER.to_owned()
    } else {
        format!("{package}/{LEDGER}")
    }
}

fn host_of<'input>(
    origin: &Origin,
    hosts: &'input [String],
    by_configuration: &'input BTreeMap<String, String>,
) -> Option<&'input String> {
    origin
        .configuration
        .as_ref()
        .and_then(|configuration| by_configuration.get(configuration))
        .or_else(|| hosts.first())
}

fn keys(
    diagnostic: &DiagnosticEvent,
    hosts: &[String],
    by_configuration: &BTreeMap<String, String>,
) -> BTreeSet<Key> {
    let Some(lint) = diagnostic.rule.as_ref().filter(|_| diagnostic.tool == TOOL) else {
        return BTreeSet::new();
    };
    diagnostic
        .origins
        .iter()
        .filter_map(|origin| {
            let parsed = Label::parse(&origin.producer).or_else(|| Label::parse(&origin.target))?;
            Some(Key {
                host: host_of(origin, hosts, by_configuration)?.clone(),
                lint: lint.clone(),
                name: parsed.name.to_owned(),
                package: parsed.package.to_owned(),
            })
        })
        .collect()
}

fn read_ledger(workspace: &Path, package: &str) -> Result<Table, String> {
    let shown = ledger_path(package);
    let text = match fs::read_to_string(workspace.join(&shown)) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Table::new()),
        Err(error) => return Err(format!("{shown} cannot be read: {error}")),
    };
    parse(&text).map_err(|error| format!("{shown} is not a clippy debt ledger: {error}"))
}

pub(crate) fn settle(
    command: Command,
    hosts: &[String],
    by_configuration: &BTreeMap<String, String>,
    workspace: &Path,
    status: &mut Vec<DiagnosticEvent>,
) {
    if command != Command::Lint {
        return;
    }
    let mut actual: BTreeMap<Key, u64> = BTreeMap::new();
    for diagnostic in status.iter() {
        for key in keys(diagnostic, hosts, by_configuration) {
            let count = actual.entry(key).or_default();
            *count = count.saturating_add(1);
        }
    }
    let mut tables: BTreeMap<String, Table> = BTreeMap::new();
    let mut within: BTreeMap<Key, bool> = BTreeMap::new();
    let mut extra: Vec<DiagnosticEvent> = Vec::new();
    for (key, &count) in &actual {
        let (package, name, lint, host) = (&key.package, &key.name, &key.lint, &key.host);
        if !tables.contains_key(package) {
            let table = read_ledger(workspace, package).unwrap_or_else(|message| {
                extra.push(DiagnosticEvent {
                    path: Some(ledger_path(package)),
                    ..DiagnosticEvent::new(Severity::Error, TOOL, message)
                });
                Table::new()
            });
            let _unused = tables.insert(package.clone(), table);
        }
        let ledger_count = tables.get(package).map_or(0, |table| {
            allowed(table, CANONICAL_HOST, &[host.as_str()], name, lint)
        });
        let covered = count <= ledger_count;
        let _unused = within.insert(key.clone(), covered);
        if ledger_count > 0 && !covered {
            extra.push(DiagnosticEvent {
                path: Some(ledger_path(package)),
                rule: Some(lint.clone()),
                ..DiagnosticEvent::new(
                    Severity::Error,
                    TOOL,
                    format!(
                        "//{package}:{name} {lint}: {count} findings on {host}, ledger allows {ledger_count}"
                    ),
                )
            });
        }
    }
    status.retain(|diagnostic| {
        let diagnostic_keys = keys(diagnostic, hosts, by_configuration);
        diagnostic_keys.is_empty()
            || !diagnostic_keys
                .iter()
                .all(|key| within.get(key).copied().unwrap_or(false))
    });
    status.extend(extra);
}

#[cfg(test)]
mod tests {
    use super::{ledger_hosts, settle};
    use alloc::collections::BTreeMap;
    use dx_output::{DiagnosticEvent, Origin, Severity};
    use dx_plan::args::Command;
    use std::fs;

    const LINT: &str = "clippy::unwrap_in_result";

    const LINUX: &str = "linux_x86_64";

    const WINDOWS: &str = "windows_x86_64";

    const TWO: &str = r#"{"linux_x86_64": {"lib": {"clippy::unwrap_in_result": 2}}}"#;

    const SPLIT: &str = r#"{"linux_x86_64": {"lib": {"clippy::unwrap_in_result": 1}}, "windows_x86_64": {"lib": {"clippy::unwrap_in_result": 1}}}"#;

    fn origin(target: &str, configuration: Option<&str>) -> Origin {
        Origin {
            configuration: configuration.map(str::to_owned),
            producer: target.to_owned(),
            target: target.to_owned(),
        }
    }

    fn finding(message: &str, origins: Vec<Origin>) -> DiagnosticEvent {
        DiagnosticEvent {
            rule: Some(LINT.to_owned()),
            origins,
            ..DiagnosticEvent::new(Severity::Warning, "clippy", message)
        }
    }

    fn lib_findings(found: usize) -> Vec<DiagnosticEvent> {
        (0..found)
            .map(|index| finding(&format!("m{index}"), vec![origin("//pkg:lib", None)]))
            .collect()
    }

    fn names(hosts: &[&str]) -> Vec<String> {
        hosts.iter().map(|host| (*host).to_owned()).collect()
    }

    fn by_configuration() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("cl".to_owned(), LINUX.to_owned()),
            ("cw".to_owned(), WINDOWS.to_owned()),
        ])
    }

    fn run_in(
        package: &str,
        ledger: Option<&str>,
        hosts: &[&str],
        mut status: Vec<DiagnosticEvent>,
    ) -> Vec<DiagnosticEvent> {
        let workspace = tempfile::tempdir().expect("tempdir");
        let directory = workspace.path().join(package);
        fs::create_dir_all(&directory).expect("package dir");
        if let Some(text) = ledger {
            fs::write(directory.join("clippy_debt.json"), text).expect("ledger");
        }
        settle(
            Command::Lint,
            &names(hosts),
            &by_configuration(),
            workspace.path(),
            &mut status,
        );
        status
    }

    fn run(
        ledger: Option<&str>,
        hosts: &[&str],
        status: Vec<DiagnosticEvent>,
    ) -> Vec<DiagnosticEvent> {
        run_in("pkg", ledger, hosts, status)
    }

    #[test]
    fn counts_at_or_under_the_ledger_are_not_findings() {
        for found in [1, 2] {
            assert_eq!(
                run(Some(TWO), &[LINUX], lib_findings(found)),
                Vec::new(),
                "{found} findings"
            );
        }
    }

    #[test]
    fn counts_over_the_ledger_fail_naming_target_lint_ledger_and_actual() {
        let left = run(Some(TWO), &[LINUX], lib_findings(3));
        let summary = left
            .iter()
            .find(|entry| entry.severity == Severity::Error)
            .expect("a summary finding");
        assert_eq!(
            summary.message,
            "//pkg:lib clippy::unwrap_in_result: 3 findings on linux_x86_64, ledger allows 2"
        );
        assert_eq!(left.len(), 4, "{left:?}");
    }

    #[test]
    fn lints_without_a_ledger_entry_keep_failing() {
        for ledger in [
            None,
            Some(r#"{"linux_x86_64": {"lib": {"clippy::panic": 5}}}"#),
        ] {
            let left = run(ledger, &[LINUX], lib_findings(1));
            assert_eq!(left.len(), 1, "{left:?}");
            assert_eq!(
                left.first().map(|entry| entry.severity),
                Some(Severity::Warning)
            );
        }
    }

    #[test]
    fn another_hosts_entry_adds_to_the_canonical_count() {
        assert_eq!(run(Some(SPLIT), &[WINDOWS], lib_findings(2)), Vec::new());
        assert_eq!(run(Some(SPLIT), &[LINUX], lib_findings(2)).len(), 3);
    }

    #[test]
    fn a_fix_on_one_host_does_not_hide_growth_on_another() {
        let shared = finding(
            "shared",
            vec![
                origin("//pkg:lib", Some("cl")),
                origin("//pkg:lib", Some("cw")),
            ],
        );
        let linux_only = finding("new", vec![origin("//pkg:lib", Some("cl"))]);
        let left = run(Some(SPLIT), &[LINUX, WINDOWS], vec![shared, linux_only]);
        let errors: Vec<&str> = left
            .iter()
            .filter(|entry| entry.severity == Severity::Error)
            .map(|entry| entry.message.as_str())
            .collect();
        assert_eq!(
            errors,
            ["//pkg:lib clippy::unwrap_in_result: 2 findings on linux_x86_64, ledger allows 1"]
        );
        assert_eq!(left.len(), 3, "{left:?}");
    }

    #[test]
    fn each_host_stays_within_its_own_allowance() {
        let shared = finding(
            "shared",
            vec![
                origin("//pkg:lib", Some("cl")),
                origin("//pkg:lib", Some("cw")),
            ],
        );
        let windows_only = finding("old", vec![origin("//pkg:lib", Some("cw"))]);
        assert_eq!(
            run(Some(SPLIT), &[LINUX, WINDOWS], vec![shared, windows_only]),
            Vec::new()
        );
    }

    #[test]
    fn the_root_package_reads_the_ledger_at_the_workspace_root() {
        let root = |count: usize| {
            (0..count)
                .map(|index| finding(&format!("m{index}"), vec![origin("//:app", None)]))
                .collect::<Vec<_>>()
        };
        let ledger = r#"{"linux_x86_64": {"app": {"clippy::unwrap_in_result": 1}}}"#;
        assert_eq!(run_in("", Some(ledger), &[LINUX], root(1)), Vec::new());
        let left = run_in("", Some(ledger), &[LINUX], root(2));
        let summary = left
            .iter()
            .find(|entry| entry.severity == Severity::Error)
            .expect("a summary finding");
        assert_eq!(summary.path.as_deref(), Some("clippy_debt.json"));
    }

    #[test]
    fn an_alias_is_held_to_the_ledger_of_the_target_that_produced_the_finding() {
        let ledger = r#"{"linux_x86_64": {"lib": {"clippy::unwrap_in_result": 1}}}"#;
        let aliased = |count: usize| {
            (0..count)
                .map(|index| {
                    let alias = Origin {
                        configuration: None,
                        producer: "@@//pkg:lib".to_owned(),
                        target: "//:app".to_owned(),
                    };
                    finding(&format!("m{index}"), vec![alias])
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(run(Some(ledger), &[LINUX], aliased(1)), Vec::new());
        assert_eq!(run(Some(ledger), &[LINUX], aliased(2)).len(), 3);
    }

    #[test]
    fn a_malformed_ledger_fails_naming_the_file() {
        let left = run(Some("{not json"), &[LINUX], lib_findings(1));
        let error = left
            .iter()
            .find(|entry| entry.severity == Severity::Error)
            .expect("an error");
        assert_eq!(error.path.as_deref(), Some("pkg/clippy_debt.json"));
        assert!(
            error
                .message
                .starts_with("pkg/clippy_debt.json is not a clippy debt ledger: "),
            "{}",
            error.message
        );
        assert_eq!(left.len(), 2, "{left:?}");
    }

    #[test]
    fn a_finding_on_two_targets_needs_both_to_be_within_their_ledgers() {
        let both = || {
            vec![finding(
                "shared",
                vec![origin("//pkg:lib", None), origin("//pkg:lib_test", None)],
            )]
        };
        let ledger_both = r#"{"linux_x86_64": {"lib": {"clippy::unwrap_in_result": 1}, "lib_test": {"clippy::unwrap_in_result": 1}}}"#;
        let ledger_one = r#"{"linux_x86_64": {"lib": {"clippy::unwrap_in_result": 1}}}"#;
        assert_eq!(run(Some(ledger_both), &[LINUX], both()), Vec::new());
        assert_eq!(run(Some(ledger_one), &[LINUX], both()).len(), 1);
    }

    #[test]
    fn only_lint_consults_the_ledger() {
        for command in [Command::Check, Command::Format, Command::Lint] {
            let workspace = tempfile::tempdir().expect("tempdir");
            fs::create_dir_all(workspace.path().join("pkg")).expect("package dir");
            fs::write(workspace.path().join("pkg/clippy_debt.json"), TWO).expect("ledger");
            let mut status = lib_findings(1);
            settle(
                command,
                &names(&[LINUX]),
                &BTreeMap::new(),
                workspace.path(),
                &mut status,
            );
            assert_eq!(
                status.len(),
                usize::from(command != Command::Lint),
                "{command:?}"
            );
        }
    }

    #[test]
    fn ledger_hosts_prefers_the_listed_platforms_over_this_host() {
        let listed = names(&[WINDOWS, LINUX]);
        assert_eq!(ledger_hosts(&listed, Some(LINUX.to_owned())), listed);
        assert_eq!(ledger_hosts(&[], Some(LINUX.to_owned())), names(&[LINUX]));
        assert_eq!(ledger_hosts(&[], None), Vec::<String>::new());
    }
}
