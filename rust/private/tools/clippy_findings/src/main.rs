//! Checks the clippy findings of a `lint_test` against the clippy debt table, or records them in it.
extern crate alloc;

mod table;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Display;
use std::env;
use std::fs;
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

use crate::table::{Counts, Table};

const LINTED_ENV: &str = "DX_CLIPPY_LINTED";

const DEBT_FILE_ENV: &str = "DX_CLIPPY_DEBT_FILE";

const UPDATE_COMMAND_ENV: &str = "DX_CLIPPY_UPDATE_COMMAND";

const HOST_UPDATE_COMMAND_ENV: &str = "DX_CLIPPY_HOST_UPDATE_COMMAND";

const WORKSPACE_ENV: &str = "BUILD_WORKSPACE_DIRECTORY";

const UNUSED_CRATE_DEPENDENCIES: &str = "unused_crate_dependencies";

const DEBT_FILE: &str = "clippy_debt.json";

const CANONICAL_HOST_ENV: &str = "DX_CLIPPY_CANONICAL_HOST";

const BATCH_ENV: &str = "DX_CLIPPY_BATCH";

const UPDATE: &str = "--update";

const ORPHANS: &str = "--orphans";

const LISTED: &str = "--listed";

const LEDGERS: &str = "--ledgers";

const SKIPPED_DIRS: [&str; 3] = [".git", "node_modules", "target"];

const LISTED_SUFFIX: &str = "_lint_listed";

struct Lint {
    canonical_host: String,
    debt: Table,
    host_update_command: String,
    update_command: String,
}

struct Target {
    diagnostics: Vec<String>,
    host: String,
    key: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Finding {
    lint: String,
    text: String,
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let (code, message) = match outcome(&args) {
        Ok((true, message)) => (ExitCode::SUCCESS, message),
        Ok((false, message)) => (ExitCode::FAILURE, message),
        Err(message) => (ExitCode::from(2), message),
    };
    let _ignored: io::Result<()> = writeln!(io::stderr(), "clippy_findings: {message}");
    code
}

fn outcome(args: &[String]) -> Result<(bool, String), String> {
    let update = match *args {
        [] => false,
        [ref flag] if flag == UPDATE => true,
        [ref flag] if flag == LISTED => {
            return Ok((
                true,
                "this manual lint test is listed for the orphan check".to_owned(),
            ));
        }
        [ref flag, ref root] if flag == LEDGERS => {
            return ledgers(Path::new(root));
        }
        [ref flag, ref package, ref ledger, ref tests] if flag == ORPHANS => {
            return orphans(package, ledger, tests);
        }
        _ => {
            return Err(format!(
                "usage: clippy_findings [{UPDATE} | {LISTED} | {LEDGERS} <root> | {ORPHANS} <package> <ledger> <tests>]"
            ));
        }
    };
    let lint = Lint {
        canonical_host: required(CANONICAL_HOST_ENV)?,
        debt: debt()?,
        host_update_command: env::var(HOST_UPDATE_COMMAND_ENV).unwrap_or_default(),
        update_command: required(UPDATE_COMMAND_ENV)?,
    };
    if update {
        let batch = env::var(BATCH_ENV)
            .ok()
            .filter(|batch| !batch.is_empty())
            .unwrap_or_else(|| env::var(LINTED_ENV).unwrap_or_default());
        return record_all(&lint, &batch).map(|message| (true, message));
    }
    let linted = targets(&env::var(LINTED_ENV).unwrap_or_default())?;
    let mut passed = true;
    let mut messages = Vec::new();
    for target in &linted {
        let (ok, message) = verdict(&lint, target, &measure(&target.diagnostics)?)?;
        passed = passed && ok;
        messages.push(format!("{}: {message}", target.host));
    }
    if messages.is_empty() {
        messages.push("no host linted here".to_owned());
    }
    Ok((passed, messages.join("\nclippy_findings: ")))
}

fn required(name: &str) -> Result<String, String> {
    env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{name} is not set"))
}

fn runfile_text(key: &str) -> Result<String, String> {
    let runfiles =
        runfiles::Runfiles::create().map_err(|error| format!("cannot open runfiles: {error}"))?;
    let path = runfiles
        .rlocation(key)
        .filter(|path| path.exists())
        .ok_or_else(|| format!("{key} is not in the runfiles"))?;
    fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))
}

fn debt() -> Result<Table, String> {
    let Some(key) = env::var(DEBT_FILE_ENV).ok().filter(|key| !key.is_empty()) else {
        return Ok(Table::new());
    };
    table::parse(&runfile_text(&key)?).map_err(|error| format!("{key}: {error}"))
}

fn orphans(package: &str, ledger: &str, tests: &str) -> Result<(bool, String), String> {
    let table =
        table::parse(&runfile_text(ledger)?).map_err(|error| format!("{ledger}: {error}"))?;
    let existing: BTreeSet<String> = runfile_text(tests)?.lines().map(str::to_owned).collect();
    let problems = orphan_problems(package, &table, &existing);
    if problems.is_empty() {
        Ok((
            true,
            format!("every target in {package}/{DEBT_FILE} has a lint test"),
        ))
    } else {
        Ok((false, problems.join("\nclippy_findings: ")))
    }
}

fn ledgers(root: &Path) -> Result<(bool, String), String> {
    let mut found = Vec::new();
    find_ledgers(root, &mut found)?;
    found.sort();
    let mut problems = Vec::new();
    for ledger in &found {
        problems.extend(ledger_problems(ledger)?);
    }
    if problems.is_empty() {
        Ok((true, format!("{} ledger(s) are well formed", found.len())))
    } else {
        Ok((false, problems.join("\nclippy_findings: ")))
    }
}

fn find_ledgers(dir: &Path, found: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    for entry in entries {
        let item = entry.map_err(|error| format!("{}: {error}", dir.display()))?;
        let kind = item
            .file_type()
            .map_err(|error| format!("{}: {error}", item.path().display()))?;
        let file_name = item.file_name().to_string_lossy().into_owned();
        let skipped = file_name.starts_with("bazel-") || SKIPPED_DIRS.contains(&file_name.as_str());
        if kind.is_dir() && !skipped {
            find_ledgers(&item.path(), found)?;
        }
        if file_name == DEBT_FILE && !kind.is_dir() && !kind.is_symlink() {
            found.push(item.path());
        }
    }
    Ok(())
}

fn ledger_problems(ledger: &Path) -> Result<Vec<String>, String> {
    let shown = ledger.display();
    let text = fs::read_to_string(ledger).map_err(|error| format!("{shown}: {error}"))?;
    let table = match table::parse(&text) {
        Ok(table) => table,
        Err(error) => return Ok(vec![format!("{shown}: {error}")]),
    };
    let mut problems = Vec::new();
    if table::render(&table).as_deref() != Ok(text.as_str()) {
        problems.push(format!(
            "{shown} is not in the form `clippy_findings --update` writes; rewrite it with that"
        ));
    }
    let build = ledger.with_file_name("BUILD.bazel");
    let Ok(declared) = fs::read_to_string(&build) else {
        problems.push(format!(
            "{shown} has no BUILD.bazel beside it, so no lint test reads it"
        ));
        return Ok(problems);
    };
    let names: BTreeSet<&String> = table.values().flat_map(BTreeMap::keys).collect();
    if !names.iter().any(|name| declares(&declared, name)) {
        problems.push(format!(
            "{shown} names no target its BUILD.bazel declares; delete it when the package has no Rust target left"
        ));
    }
    Ok(problems)
}

fn declares(build: &str, name: &str) -> bool {
    let trimmed = name.trim_end_matches('_');
    build.contains(trimmed)
        || trimmed
            .rsplit_once('_')
            .is_some_and(|(stem, _)| build.contains(stem))
}

fn orphan_problems(package: &str, table: &Table, existing: &BTreeSet<String>) -> Vec<String> {
    let names: BTreeSet<&String> = table.values().flat_map(BTreeMap::keys).collect();
    names
        .into_iter()
        .filter_map(|name| {
            let label = format!("//{package}:{name}_lint_test");
            let listed = format!("//{package}:{name}{LISTED_SUFFIX}");
            (!existing.contains(&label) && !existing.contains(&listed)).then(|| {
                format!("{package}/{DEBT_FILE} names {name}, which has no lint test {label}")
            })
        })
        .collect()
}

fn split_key(key: &str) -> Result<(&str, &str), String> {
    key.rsplit_once(':')
        .ok_or_else(|| format!("{key:?} is not pkg:name"))
}

fn targets(spec: &str) -> Result<Vec<Target>, String> {
    spec.split(' ')
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (host, key, files) = entry
                .split_once('/')
                .and_then(|(host, rest)| {
                    let (key, files) = rest.split_once('=')?;
                    Some((host, key, files))
                })
                .ok_or_else(|| format!("{entry:?} is not host/key=files"))?;
            if host.is_empty() {
                return Err("the host is not one of the HOST_PLATFORMS".to_owned());
            }
            Ok(Target {
                diagnostics: files
                    .split(',')
                    .filter(|file| !file.is_empty())
                    .map(str::to_owned)
                    .collect(),
                host: host.to_owned(),
                key: key.to_owned(),
            })
        })
        .collect()
}

fn verdict(lint: &Lint, target: &Target, counts: &Counts) -> Result<(bool, String), String> {
    let (package, name) = split_key(&target.key)?;
    let ledger = format!("{package}/{DEBT_FILE}");
    let host = target.host.as_str();
    let empty = Counts::new();
    let recorded = |on: &str| {
        lint.debt
            .get(on)
            .and_then(|targets| targets.get(name))
            .unwrap_or(&empty)
    };
    let canonical_host = host == lint.canonical_host;
    let canonical = recorded(&lint.canonical_host);
    let extra = if canonical_host {
        &empty
    } else {
        recorded(host)
    };
    let allowed_for = |lint_name: &String| {
        canonical
            .get(lint_name)
            .copied()
            .unwrap_or_default()
            .saturating_add(extra.get(lint_name).copied().unwrap_or_default())
    };
    let mut problems = Vec::new();
    for (lint_name, &count) in counts {
        let allowed = allowed_for(lint_name);
        if count > allowed {
            problems.push(format!(
                "{lint_name}: {count} finding(s), {allowed} allowed by {ledger}; fix the new ones"
            ));
        }
    }
    if !problems.is_empty() && !canonical_host {
        problems.push(if lint.host_update_command.is_empty() {
            format!(
                "findings only {host} sees can be recorded on {host} with `{}`",
                lint.update_command
            )
        } else {
            format!(
                "findings only {host} sees can be recorded on {host} with `{}`, or from this host with `{}`",
                lint.host_update_command, lint.update_command
            )
        });
    }
    let listed = if canonical_host { canonical } else { extra };
    for lint_name in listed.keys() {
        let count = counts.get(lint_name).copied().unwrap_or_default();
        let allowed = allowed_for(lint_name);
        if count < allowed {
            problems.push(format!(
                "{lint_name}: {count} finding(s), {allowed} listed in {ledger} for {host}; lower it with `{}`",
                lint.update_command
            ));
        }
    }
    if !problems.is_empty() {
        return Ok((false, problems.join("\nclippy_findings: ")));
    }
    let total: u64 = counts.values().sum();
    if total == 0 {
        Ok((true, "no findings".to_owned()))
    } else {
        Ok((true, format!("{total} finding(s), allowed by {ledger}")))
    }
}

fn record_all(lint: &Lint, batch: &str) -> Result<String, String> {
    let mut targets = targets(batch)?;
    if targets.is_empty() {
        let command = if lint.host_update_command.is_empty() {
            &lint.update_command
        } else {
            &lint.host_update_command
        };
        return Err(format!(
            "no host to record here; run `{command}` on a host that lints it"
        ));
    }
    targets.sort_by_key(|target| target.host != lint.canonical_host);
    let root = env::var(WORKSPACE_ENV)
        .map_err(|error| format!("{WORKSPACE_ENV}: {error}; run `{}`", lint.update_command))?;
    let mut packages = BTreeMap::<&str, Vec<(&Target, &str, Counts)>>::new();
    for target in &targets {
        let (package, name) = split_key(&target.key)?;
        packages
            .entry(package)
            .or_default()
            .push((target, name, measure(&target.diagnostics)?));
    }
    let mut hosts = BTreeMap::<&str, usize>::new();
    for (package, measured) in &packages {
        record_package(
            lint,
            &PathBuf::from(&root).join(package).join(DEBT_FILE),
            measured,
        )?;
        for &(target, _, _) in measured {
            let recorded = hosts.entry(target.host.as_str()).or_default();
            *recorded = recorded.saturating_add(1);
        }
    }
    let summary: Vec<String> = hosts
        .iter()
        .map(|(host, count)| format!("{count} on {host}"))
        .collect();
    Ok(format!(
        "recorded {} lint target(s) in {DEBT_FILE}",
        summary.join(", ")
    ))
}

fn record_package(
    lint: &Lint,
    path: &Path,
    measured: &[(&Target, &str, Counts)],
) -> Result<(), String> {
    let failed = |error: &dyn Display| format!("{}: {error}", path.display());
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| failed(&error))?;
    file.lock().map_err(|error| failed(&error))?;
    let mut text = String::new();
    let _read: usize = file
        .read_to_string(&mut text)
        .map_err(|error| failed(&error))?;
    let mut table = table::parse(&text).map_err(|error| failed(&error))?;
    for &(target, name, ref counts) in measured {
        let entry = if target.host == lint.canonical_host {
            counts.clone()
        } else {
            let empty = Counts::new();
            let canonical = table
                .get(&lint.canonical_host)
                .and_then(|names| names.get(name))
                .unwrap_or(&empty);
            counts
                .iter()
                .filter_map(|(lint_name, &count)| {
                    let extra =
                        count.saturating_sub(canonical.get(lint_name).copied().unwrap_or_default());
                    (extra > 0).then(|| (lint_name.clone(), extra))
                })
                .collect()
        };
        table::set(&mut table, &target.host, name, entry);
    }
    if table.is_empty() {
        drop(file);
        return fs::remove_file(path).map_err(|error| failed(&error));
    }
    let rendered = table::render(&table).map_err(|error| failed(&error))?;
    let _start: u64 = file
        .seek(SeekFrom::Start(0))
        .map_err(|error| failed(&error))?;
    file.set_len(0).map_err(|error| failed(&error))?;
    file.write_all(rendered.as_bytes())
        .map_err(|error| failed(&error))
}

fn measure(keys: &[String]) -> Result<Counts, String> {
    if keys.is_empty() {
        return Err(format!("{LINTED_ENV} names no diagnostics file"));
    }
    let runfiles =
        runfiles::Runfiles::create().map_err(|error| format!("cannot open runfiles: {error}"))?;
    let mut counts = Counts::new();
    for key in keys {
        let path = runfiles
            .rlocation(key)
            .filter(|path| path.exists())
            .ok_or_else(|| format!("{key} is not in the runfiles"))?;
        let text =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        for finding in findings(&text).map_err(|error| format!("{key}: {error}"))? {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "{}", finding.text);
            let count = counts.entry(finding.lint).or_default();
            *count = count.saturating_add(1);
        }
    }
    Ok(counts)
}

fn findings(text: &str) -> Result<Vec<Finding>, String> {
    let mut found = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let value: Value =
            serde_json::from_str(line).map_err(|error| format!("unparsable line: {error}"))?;
        if value.get("$message_type").and_then(Value::as_str) != Some("diagnostic") {
            continue;
        }
        let level = text_field(&value, "level");
        if level != "warning" && level != "error" {
            continue;
        }
        let code = value
            .get("code")
            .map_or("", |code| text_field(code, "code"));
        if code == UNUSED_CRATE_DEPENDENCIES {
            continue;
        }
        let spans = value
            .get("spans")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let Some(span) = spans
            .iter()
            .find(|span| span.get("is_primary").and_then(Value::as_bool) == Some(true))
            .or_else(|| spans.first())
        else {
            continue;
        };
        let lint = if code.is_empty() { level } else { code };
        found.push(Finding {
            lint: lint.to_owned(),
            text: format!(
                "{}:{}:{}: {lint}: {}\n{}",
                text_field(span, "file_name"),
                number_field(span, "line_start"),
                number_field(span, "column_start"),
                text_field(&value, "message"),
                text_field(&value, "rendered"),
            ),
        });
    }
    Ok(found)
}

fn text_field<'value>(value: &'value Value, name: &str) -> &'value str {
    value.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn number_field(value: &Value, name: &str) -> u64 {
    value.get(name).and_then(Value::as_u64).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{Finding, Lint, findings, orphan_problems, record_all};
    use crate::table::{Counts, Table};
    use alloc::collections::BTreeSet;

    const LEN_ZERO: &str = r#"{"$message_type":"diagnostic","message":"length comparison to zero","code":{"code":"clippy::len_zero","explanation":null},"level":"warning","spans":[{"file_name":"pkg/other.rs","line_start":1,"column_start":1,"is_primary":false},{"file_name":"pkg/lib.rs","line_start":5,"column_start":5,"is_primary":true}],"children":[],"rendered":"warning: length comparison to zero\n"}"#;

    #[test]
    fn reports_a_lint_at_its_primary_span() {
        assert_eq!(
            findings(LEN_ZERO),
            Ok(vec![Finding {
                lint: "clippy::len_zero".to_owned(),
                text: "pkg/lib.rs:5:5: clippy::len_zero: length comparison to zero\nwarning: length comparison to zero\n"
                    .to_owned(),
            }])
        );
    }

    #[test]
    fn skips_summaries_notes_unused_dependencies_and_artifacts() {
        let text = concat!(
            r#"{"$message_type":"diagnostic","message":"1 warning emitted","code":null,"level":"warning","spans":[],"children":[],"rendered":"warning: 1 warning emitted\n"}"#,
            "\n\n",
            r#"{"$message_type":"diagnostic","message":"a note","code":null,"level":"note","spans":[{"file_name":"pkg/lib.rs","line_start":1,"column_start":1,"is_primary":true}],"children":[]}"#,
            "\n",
            r#"{"$message_type":"diagnostic","message":"external crate `a` unused in `b`","code":{"code":"unused_crate_dependencies"},"level":"warning","spans":[{"file_name":"pkg/lib.rs","line_start":1,"column_start":1,"is_primary":true}],"children":[]}"#,
            "\n",
            r#"{"$message_type":"artifact","artifact":"x.rmeta","emit":"metadata"}"#,
        );
        assert_eq!(findings(text), Ok(Vec::new()));
    }

    fn lint(host_update_command: &str) -> Lint {
        Lint {
            canonical_host: "linux_x86_64".to_owned(),
            debt: Table::new(),
            host_update_command: host_update_command.to_owned(),
            update_command: "dx test //pkg:a_windows_x86_64_lint_test -- --config=clippy_all_hosts --test_arg=--update".to_owned(),
        }
    }

    #[test]
    fn with_no_host_to_record_names_the_host_update_command() {
        assert_eq!(
            record_all(&lint("dx test //pkg:a_lint_test -- --test_arg=--update"), ""),
            Err("no host to record here; run `dx test //pkg:a_lint_test -- --test_arg=--update` on a host that lints it".to_owned())
        );
    }

    #[test]
    fn with_no_host_to_record_and_no_host_test_names_its_own_update_command() {
        assert_eq!(
            record_all(&lint(""), ""),
            Err("no host to record here; run `dx test //pkg:a_windows_x86_64_lint_test -- --config=clippy_all_hosts --test_arg=--update` on a host that lints it".to_owned())
        );
    }

    fn ledger(names: &[&str]) -> Table {
        let counts = Counts::from([("clippy::panic".to_owned(), 1)]);
        let targets = names
            .iter()
            .map(|name| ((*name).to_owned(), counts.clone()))
            .collect();
        Table::from([("linux_x86_64".to_owned(), targets)])
    }

    #[test]
    fn a_ledger_name_without_a_lint_test_is_an_orphan() {
        let existing = BTreeSet::from(["//pkg:kept_lint_test".to_owned()]);
        assert_eq!(
            orphan_problems("pkg", &ledger(&["kept", "gone"]), &existing),
            vec![
                "pkg/clippy_debt.json names gone, which has no lint test //pkg:gone_lint_test"
                    .to_owned()
            ]
        );
    }

    #[test]
    fn a_manual_target_is_listed_by_its_marker_test() {
        let existing = BTreeSet::from(["//pkg:dirty_lint_listed".to_owned()]);
        assert_eq!(
            orphan_problems("pkg", &ledger(&["dirty"]), &existing),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_ledger_whose_names_all_have_lint_tests_has_no_orphans() {
        let existing = BTreeSet::from(["//pkg:kept_lint_test".to_owned()]);
        assert_eq!(
            orphan_problems("pkg", &ledger(&["kept"]), &existing),
            Vec::<String>::new()
        );
    }

    #[test]
    fn rejects_a_line_that_is_not_json() {
        let _error1 = findings("warning: not json").expect_err("expected an error");
    }
}
