use std::collections::BTreeSet;
use std::path::Path;

use super::common::{
    FileFinding, ParseError, as_text, code_name, finding, json_position, known_lexical,
};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "terraform";
const MESSAGE_LIMIT: usize = 300;

const INIT: &str = "init";
const NOT_CHECKED: &str = "not-checked";
const VALIDATE: &str = "validate";

const PROVIDER_FAILED: &str = "Could not retrieve the list of available versions for provider ";
const PROVIDER_ABSENT: &str = "was not found in any of the search locations";
const PROVIDER_CONFLICT: &str = "no available releases match the given constraints ";
const MODULE_UNREADABLE: &str = "Unreadable module directory: ";
const CONFIGURED_BY_CALLER: &str = "Provider configuration not present: ";

enum Diagnostic {
    Located(FileFinding),
    Unlocated { error: bool, text: String },
}

fn text_of(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn diagnostic(
    diag: &serde_json::Value,
    rule: &str,
    dir: &Path,
    known: &[&str],
) -> Result<Diagnostic, ParseError> {
    let error = match diag.get("severity").and_then(serde_json::Value::as_str) {
        Some("error") => true,
        Some("warning") => false,
        other => {
            return Err(ParseError::shape(
                TOOL,
                format!("unknown diagnostic severity {other:?}"),
            ));
        }
    };
    let summary = text_of(diag, "summary");
    let detail = text_of(diag, "detail");
    let text = if detail.is_empty() {
        summary
    } else {
        format!("{summary}: {detail}")
    };
    let Some(range) = diag.get("range").filter(|range| !range.is_null()) else {
        return Ok(Diagnostic::Unlocated { error, text });
    };
    let name = range
        .get("filename")
        .and_then(serde_json::Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| ParseError::shape(TOOL, "range without filename"))?;
    let joined = dir.join(name);
    let file = known_lexical(TOOL, known, &joined.to_string_lossy())?;
    let start = range.get("start").map_or(TextPosition::FILE, json_position);
    let end = range.get("end").map(json_position);
    Ok(Diagnostic::Located(FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: rule.to_owned(),
            message: text,
            severity: if error {
                ToolSeverity::Error
            } else {
                ToolSeverity::Warning
            },
            start,
            end,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    }))
}

fn on_module(
    dir: &Path,
    known: &[&str],
    rule: &str,
    message: String,
    severity: ToolSeverity,
) -> Result<FileFinding, ParseError> {
    let file = known
        .iter()
        .find(|file| Path::new(file).parent() == Some(dir))
        .ok_or_else(|| ParseError::shape(TOOL, clip(&message)))?;
    Ok(finding(
        TOOL,
        file,
        rule.to_owned(),
        message,
        severity,
        TextPosition::FILE,
        ColumnEncoding::Scalars,
    ))
}

fn unreadable_module(text: &str) -> Option<(&str, &str)> {
    let (_, call) = text
        .strip_prefix(MODULE_UNREADABLE)?
        .split_once(" for module \"")?;
    let (name, place) = call.split_once("\" at ")?;
    Some((name, place.trim_end_matches('.')))
}

fn init_problems(
    unlocated: &[String],
    dir: &Path,
    known: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut absent: BTreeSet<&str> = BTreeSet::new();
    let mut findings = Vec::new();
    let mut unknown: Vec<&str> = Vec::new();
    let any_place = unlocated
        .iter()
        .any(|text| unreadable_module(text).is_some());
    for text in unlocated {
        let provider = text
            .split_once(PROVIDER_FAILED)
            .and_then(|(_, rest)| rest.split_once(": "));
        if let Some((source, _)) = provider.filter(|(_, why)| why.contains(PROVIDER_ABSENT)) {
            let _new = absent.insert(source);
        } else if let Some((source, wanted)) = provider.and_then(|(source, why)| {
            let wanted = why.strip_prefix(PROVIDER_CONFLICT)?;
            Some((source, wanted.lines().next().unwrap_or_default()))
        }) {
            findings.push(on_module(
                dir,
                known,
                INIT,
                format!("the locked version of provider {source} does not match the constraints {wanted}: lock the provider again"),
                ToolSeverity::Error,
            )?);
        } else if let Some((name, place)) = unreadable_module(text) {
            findings.push(on_module(
                dir,
                known,
                INIT,
                format!("{place}: module {name:?} has no files here: check its source, and add the target of that folder to deps or run dx generate"),
                ToolSeverity::Error,
            )?);
        } else if !(any_place && text.starts_with(MODULE_UNREADABLE)) {
            unknown.push(text);
        }
    }
    if !unknown.is_empty() {
        return Err(ParseError::shape(
            TOOL,
            format!("init failed: {}", clip(&unknown.join("; "))),
        ));
    }
    if !absent.is_empty() {
        let sources: Vec<&str> = absent.into_iter().collect();
        findings.push(on_module(
            dir,
            known,
            NOT_CHECKED,
            format!(
                "not checked, because the target has no provider {} for this platform: lock it in terraform.lock.json, then run dx generate or add it to providers",
                sources.join(", ")
            ),
            ToolSeverity::Error,
        )?);
    }
    Ok(findings)
}

fn clip(text: &str) -> String {
    text.chars().take(MESSAGE_LIMIT).collect()
}

fn tail(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let mut lines: Vec<&str> = text.lines().rev().take(5).collect();
    lines.reverse();
    clip(&lines.join(" | "))
}

#[inline]
pub fn parse_terraform_init(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    dir: &Path,
    known: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let mut findings = Vec::new();
    let mut unlocated: Vec<String> = Vec::new();
    for line in as_text(TOOL, stdout)?
        .lines()
        .filter(|line| !line.trim().is_empty())
    {
        let value: serde_json::Value =
            serde_json::from_str(line).map_err(|err| ParseError::Json {
                detail: format!("init -json line is not JSON ({err})"),
                tool: TOOL,
            })?;
        if value.get("type").and_then(serde_json::Value::as_str) != Some("diagnostic") {
            continue;
        }
        let diag = value
            .get("diagnostic")
            .ok_or_else(|| ParseError::shape(TOOL, "diagnostic line without diagnostic"))?;
        match diagnostic(diag, INIT, dir, known)? {
            Diagnostic::Located(found) => {
                if found.finding.severity == ToolSeverity::Error {
                    findings.push(found);
                }
            }
            Diagnostic::Unlocated { error: true, text } => unlocated.push(text),
            Diagnostic::Unlocated { error: false, .. } => {}
        }
    }
    match code {
        Some(0) if unlocated.is_empty() => Ok(findings),
        Some(0) => Err(ParseError::shape(
            TOOL,
            format!("init exited 0 with errors: {}", clip(&unlocated.join("; "))),
        )),
        _ if !findings.is_empty() => Ok(findings),
        _ if !unlocated.is_empty() => init_problems(&unlocated, dir, known),
        _ => Err(ParseError::shape(
            TOOL,
            format!("init exit {}: {}", code_name(code), tail(stderr)),
        )),
    }
}

#[inline]
pub fn parse_terraform_validate(
    stdout: &[u8],
    code: Option<i32>,
    dir: &Path,
    known: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let report: serde_json::Value =
        serde_json::from_str(as_text(TOOL, stdout)?.trim()).map_err(|err| ParseError::Json {
            detail: format!("stdout must be one JSON object ({err})"),
            tool: TOOL,
        })?;
    let version = report
        .get("format_version")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| ParseError::shape(TOOL, "missing format_version"))?;
    if version.split('.').next() != Some("1") {
        return Err(ParseError::shape(
            TOOL,
            format!("unsupported format_version {version}"),
        ));
    }
    let valid = report
        .get("valid")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| ParseError::shape(TOOL, "missing valid"))?;
    let error_count = report
        .get("error_count")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| ParseError::shape(TOOL, "missing error_count"))?;
    let diagnostics = report
        .get("diagnostics")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| ParseError::shape(TOOL, "missing diagnostics"))?;
    let expected = i32::from(!valid);
    if code != Some(expected) || valid != (error_count == 0) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {} disagrees with valid={valid} error_count={error_count}",
                code_name(code)
            ),
        ));
    }
    let mut findings = Vec::new();
    let mut errors = 0u64;
    for diag in diagnostics {
        match diagnostic(diag, VALIDATE, dir, known)? {
            Diagnostic::Located(found) => {
                if found.finding.severity == ToolSeverity::Error {
                    errors += 1u64;
                }
                findings.push(found);
            }
            Diagnostic::Unlocated { error: true, text } => {
                let Some(detail) = text.strip_prefix(CONFIGURED_BY_CALLER) else {
                    return Err(ParseError::shape(
                        TOOL,
                        format!("validate failed outside any file: {}", clip(&text)),
                    ));
                };
                errors += 1u64;
                let resource = detail
                    .strip_prefix("To work with ")
                    .and_then(|rest| rest.split_once(' '))
                    .map_or("a resource", |(resource, _)| resource);
                findings.push(on_module(
                    dir,
                    known,
                    NOT_CHECKED,
                    format!("not checked on its own, because {resource} uses a provider configuration that the calling module passes in: the typecheck of that module covers this one"),
                    ToolSeverity::Error,
                )?);
            }
            Diagnostic::Unlocated { error: false, text } => {
                findings.push(on_module(
                    dir,
                    known,
                    VALIDATE,
                    text,
                    ToolSeverity::Warning,
                )?);
            }
        }
    }
    if errors != error_count {
        return Err(ParseError::shape(
            TOOL,
            format!("error_count {error_count} but {errors} errors"),
        ));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: &[&str] = &["/s/main.tf", "/s/child/main.tf"];

    fn dir() -> &'static Path {
        Path::new("/s")
    }

    fn validate_json(valid: bool, count: u64, diags: &str) -> String {
        format!(
            r#"{{"format_version":"1.0","valid":{valid},"error_count":{count},"warning_count":0,"diagnostics":[{diags}]}}"#
        )
    }

    fn diag(severity: &str, summary: &str, file: Option<&str>) -> String {
        let range = file.map_or(String::new(), |file| {
            format!(
                r#","range":{{"filename":"{file}","start":{{"line":3,"column":5,"byte":9}},"end":{{"line":3,"column":9,"byte":13}}}}"#
            )
        });
        format!(r#"{{"severity":"{severity}","summary":"{summary}","detail":"more"{range}}}"#)
    }

    #[test]
    fn clean_validate_is_empty() {
        let out = validate_json(true, 0, "");
        let found = parse_terraform_validate(out.as_bytes(), Some(0i32), dir(), KNOWN).unwrap();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn validate_error_maps_file_line_and_column() {
        let out = validate_json(
            false,
            1,
            &diag(
                "error",
                "Reference to undeclared input variable",
                Some("main.tf"),
            ),
        );
        let found = parse_terraform_validate(out.as_bytes(), Some(1i32), dir(), KNOWN).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "/s/main.tf");
        assert_eq!(found[0].finding.start, TextPosition { line: 3, column: 5 });
        assert_eq!(
            found[0].finding.end,
            Some(TextPosition { line: 3, column: 9 })
        );
        assert_eq!(found[0].finding.rule_id, "validate");
        assert!(
            found[0]
                .finding
                .message
                .starts_with("Reference to undeclared")
        );
        assert_eq!(found[0].finding.encoding, ColumnEncoding::Scalars);
    }

    #[test]
    fn unsupported_argument_on_terraform_data() {
        let out = validate_json(
            false,
            1,
            &diag("error", "Unsupported argument", Some("main.tf")),
        );
        let found = parse_terraform_validate(out.as_bytes(), Some(1i32), dir(), KNOWN).unwrap();
        assert_eq!(found[0].finding.message, "Unsupported argument: more");
    }

    #[test]
    fn parent_relative_filename_is_normalised() {
        let out = validate_json(false, 1, &diag("error", "bad", Some("../child/main.tf")));
        let found =
            parse_terraform_validate(out.as_bytes(), Some(1i32), Path::new("/s/other"), KNOWN)
                .unwrap();
        assert_eq!(found[0].file, "/s/child/main.tf");
    }

    #[test]
    fn unknown_file_is_rejected() {
        let out = validate_json(false, 1, &diag("error", "bad", Some("nope.tf")));
        assert!(matches!(
            parse_terraform_validate(out.as_bytes(), Some(1i32), dir(), KNOWN),
            Err(ParseError::UnknownFile { .. })
        ));
    }

    #[test]
    fn rangeless_error_fails_the_run() {
        let out = validate_json(false, 1, &diag("error", "Module not installed", None));
        assert!(
            parse_terraform_validate(out.as_bytes(), Some(1i32), dir(), KNOWN)
                .err()
                .is_some()
        );
    }

    #[test]
    fn rangeless_warning_is_shown_on_a_file_of_its_module() {
        let out = validate_json(true, 0, &diag("warning", "Deprecated", None));
        for (module, file) in [("/s", "/s/main.tf"), ("/s/child", "/s/child/main.tf")] {
            let found =
                parse_terraform_validate(out.as_bytes(), Some(0i32), Path::new(module), KNOWN)
                    .unwrap();
            assert_eq!(found.len(), 1, "{module}");
            assert_eq!(found[0].file, file);
            assert_eq!(found[0].finding.message, "Deprecated: more");
            assert_eq!(found[0].finding.severity, ToolSeverity::Warning);
        }
    }

    #[test]
    fn exit_code_must_agree_with_valid() {
        let out = validate_json(true, 0, "");
        assert!(
            parse_terraform_validate(out.as_bytes(), Some(1i32), dir(), KNOWN)
                .err()
                .is_some()
        );
        let failing = validate_json(false, 1, &diag("error", "bad", Some("main.tf")));
        assert!(
            parse_terraform_validate(failing.as_bytes(), Some(0i32), dir(), KNOWN)
                .err()
                .is_some()
        );
        assert!(
            parse_terraform_validate(failing.as_bytes(), None, dir(), KNOWN)
                .err()
                .is_some()
        );
    }

    #[test]
    fn unknown_major_version_is_rejected() {
        let out = validate_json(true, 0, "").replace("\"1.0\"", "\"2.0\"");
        assert!(
            parse_terraform_validate(out.as_bytes(), Some(0i32), dir(), KNOWN)
                .err()
                .is_some()
        );
    }

    #[test]
    fn non_json_validate_output_is_rejected() {
        assert!(
            parse_terraform_validate(b"Success!", Some(0i32), dir(), KNOWN)
                .err()
                .is_some()
        );
    }

    fn init_line(summary: &str, file: Option<&str>) -> String {
        let range = file.map_or(String::new(), |file| {
            format!(
                r#","range":{{"filename":"{file}","start":{{"line":2,"column":1,"byte":1}},"end":{{"line":2,"column":2,"byte":2}}}}"#
            )
        });
        format!(
            r#"{{"@level":"error","@message":"Error: {summary}","type":"diagnostic","diagnostic":{{"severity":"error","summary":"{summary}","detail":"d"{range}}}}}"#
        )
    }

    #[test]
    fn clean_init_ignores_other_line_types() {
        let out = r#"{"@level":"info","@message":"Terraform has been successfully initialized!","type":"init_output"}"#;
        let found = parse_terraform_init(out.as_bytes(), b"", Some(0i32), dir(), KNOWN).unwrap();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn init_syntax_error_is_a_finding() {
        let out = init_line("Argument or block definition required", Some("main.tf"));
        let found = parse_terraform_init(out.as_bytes(), b"", Some(1i32), dir(), KNOWN).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "/s/main.tf");
        assert_eq!(found[0].finding.rule_id, "init");
    }

    #[test]
    fn init_syntax_error_ignores_the_rangeless_summary_that_follows() {
        let out = format!(
            "{}\n{}\n",
            init_line("Invalid expression", Some("main.tf")),
            init_line("Terraform encountered problems during initialisation", None)
        );
        let found = parse_terraform_init(out.as_bytes(), b"", Some(1i32), dir(), KNOWN).unwrap();
        assert_eq!(found.len(), 1);
    }

    fn init_error(summary: &str, detail: &str) -> String {
        serde_json::json!({
            "type": "diagnostic",
            "diagnostic": {"severity": "error", "summary": summary, "detail": detail},
        })
        .to_string()
    }

    fn provider_error(source: &str, why: &str) -> String {
        init_error(
            "Failed to query available provider packages",
            &format!(
                "Could not retrieve the list of available versions for provider {source}: {why}"
            ),
        )
    }

    fn absent(source: &str) -> String {
        provider_error(
            source,
            &format!(
                "provider registry.terraform.io/{source} was not found in any of the search locations\n\n  - /m"
            ),
        )
    }

    #[test]
    fn init_names_the_providers_the_target_does_not_have() {
        let out = format!(
            "{}\n{}\n",
            absent("hashicorp/google"),
            absent("hashicorp/aws")
        );
        let child = Path::new("/s/child");
        let found = parse_terraform_init(out.as_bytes(), b"", Some(1i32), child, KNOWN).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "/s/child/main.tf");
        assert_eq!(found[0].finding.rule_id, "not-checked");
        assert!(
            found[0]
                .finding
                .message
                .contains("hashicorp/aws, hashicorp/google")
        );
    }

    #[test]
    fn init_shows_a_constraint_the_lock_does_not_meet() {
        let out = provider_error(
            "hashicorp/null",
            "no available releases match the given constraints > 9.0.0\n\nTo see which modules",
        );
        let found = parse_terraform_init(out.as_bytes(), b"", Some(1i32), dir(), KNOWN).unwrap();
        assert_eq!(found[0].finding.rule_id, "init");
        assert!(found[0].finding.message.contains("> 9.0.0: lock"));
    }

    #[test]
    fn init_names_the_call_of_a_module_without_files() {
        let out = format!(
            "{}\n{}\n",
            init_error(
                "Unreadable module directory",
                "Unable to evaluate directory symlink: lstat ../gone: no such file or directory",
            ),
            init_error(
                "Unreadable module directory",
                "The directory  could not be read for module \"db\" at main.tf:4.",
            ),
        );
        let found = parse_terraform_init(out.as_bytes(), b"", Some(1i32), dir(), KNOWN).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "/s/main.tf");
        assert_eq!(found[0].finding.rule_id, "init");
        assert!(
            found[0]
                .finding
                .message
                .starts_with("main.tf:4: module \"db\" ")
        );
    }

    #[test]
    fn init_error_of_an_unknown_kind_fails_the_run() {
        let out = format!(
            "{}\n{}\n",
            absent("hashicorp/aws"),
            init_line("Broken cache", None)
        );
        let err = parse_terraform_init(out.as_bytes(), b"", Some(1i32), dir(), KNOWN).unwrap_err();
        assert!(err.to_string().contains("Broken cache"));
    }

    #[test]
    fn module_configured_by_its_caller_is_not_checked_on_its_own() {
        let out = validate_json(
            false,
            2,
            &format!(
                "{},{}",
                diag("error", "bad", Some("main.tf")),
                r#"{"severity":"error","summary":"Provider configuration not present","detail":"To work with null_resource.a its original provider configuration is required"}"#,
            ),
        );
        let found = parse_terraform_validate(out.as_bytes(), Some(1i32), dir(), KNOWN).unwrap();
        let rules: Vec<&str> = found
            .iter()
            .map(|each| each.finding.rule_id.as_str())
            .collect();
        assert_eq!(rules, ["validate", "not-checked"]);
        assert!(found[1].finding.message.contains("null_resource.a"));
    }

    #[test]
    fn init_failure_without_diagnostics_reports_stderr() {
        let err = parse_terraform_init(b"", b"boom\n", Some(1i32), dir(), KNOWN).unwrap_err();
        assert!(err.to_string().contains("boom"));
    }

    #[test]
    fn init_non_json_line_is_rejected() {
        assert!(
            parse_terraform_init(b"not json\n", b"", Some(0i32), dir(), KNOWN)
                .err()
                .is_some()
        );
    }
}
