extern crate alloc;

use alloc::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

use serde_json::Value;

const LINTED_ENV: &str = "DX_CLIPPY_LINTED";

const INCOMPATIBLE_ENV: &str = "DX_CLIPPY_INCOMPATIBLE";

const UNUSED_CRATE_DEPENDENCIES: &str = "unused_crate_dependencies";

type Counts = BTreeMap<String, u64>;

struct Target {
    diagnostics: Vec<String>,
    host: String,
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
    if !args.is_empty() {
        return Err("usage: clippy_findings, with no arguments".to_owned());
    }
    let linted = targets(&env::var(LINTED_ENV).unwrap_or_default())?;
    let incompatible = env::var(INCOMPATIBLE_ENV).unwrap_or_default();
    let mut messages: Vec<String> = incompatible
        .split_whitespace()
        .map(|host| format!("{host}: not linted, the target is incompatible with this host"))
        .collect();
    if linted.is_empty() && messages.is_empty() {
        return Err(format!("{LINTED_ENV} names no host"));
    }
    let mut passed = true;
    for target in &linted {
        let counts = measure(&target.diagnostics)?;
        if counts.is_empty() {
            messages.push(format!("{}: no findings", target.host));
        } else {
            passed = false;
            messages.extend(
                counts
                    .iter()
                    .map(|(lint, count)| format!("{}: {lint}: {count} finding(s)", target.host)),
            );
        }
    }
    Ok((passed, messages.join("\nclippy_findings: ")))
}

fn targets(spec: &str) -> Result<Vec<Target>, String> {
    spec.split(' ')
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let (host, files) = entry
                .split_once('=')
                .ok_or_else(|| format!("{entry:?} is not host=files"))?;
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
            })
        })
        .collect()
}

fn measure(keys: &[String]) -> Result<Counts, String> {
    if keys.is_empty() {
        return Err(format!("{LINTED_ENV} names no diagnostics file"));
    }
    let resolver = dx_path_resolve::Resolver::for_process()
        .map_err(|error| format!("cannot open runfiles: {error}"))?;
    let mut counts = Counts::new();
    for key in keys {
        let path = resolver
            .lookup(key)
            .ok()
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
    use super::{Finding, findings, measure, targets};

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

    #[test]
    fn reads_each_host_and_its_diagnostics_files() {
        let parsed = targets("linux_x86_64=a,b macos_arm64=c").expect("expected targets");
        let read: Vec<(&str, Vec<&str>)> = parsed
            .iter()
            .map(|target| {
                (
                    target.host.as_str(),
                    target.diagnostics.iter().map(String::as_str).collect(),
                )
            })
            .collect();
        assert_eq!(
            read,
            vec![("linux_x86_64", vec!["a", "b"]), ("macos_arm64", vec!["c"])]
        );
    }

    #[test]
    fn a_malformed_input_says_what_is_wrong() {
        for (case, error, wanted) in [
            (
                "an entry without files",
                targets("linux_x86_64").err(),
                "\"linux_x86_64\" is not host=files",
            ),
            (
                "an entry without a host",
                targets("linux_x86_64=a =b").err(),
                "the host is not one of the HOST_PLATFORMS",
            ),
            (
                "a host without files",
                measure(&[]).err(),
                "DX_CLIPPY_LINTED names no diagnostics file",
            ),
            (
                "a line that is not JSON",
                findings("warning: not json").err(),
                "unparsable line: ",
            ),
        ] {
            assert!(
                error.as_ref().is_some_and(|text| text.starts_with(wanted)),
                "{case}: {error:?}"
            );
        }
    }
}
