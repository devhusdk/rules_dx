use super::common::{FileFinding, ParseError, json_text};
use super::trivy::{entries, report, severity, text};
use crate::{ColumnEncoding, Finding, RelatedLocation, TextPosition};
use std::ffi::OsStr;
use std::path::Path;

const TOOL: &str = "trivy_config";
const UNSCANNED: [&str; 3] = [
    "Skipping chart",
    "Failed to parse file",
    "Error parsing file",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reported {
    pub calls: Vec<Result<RelatedLocation, ParseError>>,
    pub found: FileFinding,
}

fn span(place: Option<&serde_json::Value>) -> (TextPosition, Option<TextPosition>) {
    let line = |key: &str| {
        place
            .and_then(|place| place.get(key))
            .and_then(serde_json::Value::as_u64)
    };
    let start = TextPosition::reported(line("StartLine"), None);
    let end = line("EndLine").map(|last| TextPosition {
        line: last,
        column: 1,
    });
    (start, end)
}

fn module_call(occurrence: &serde_json::Value) -> Result<Option<RelatedLocation>, ParseError> {
    if !text(TOOL, occurrence, "Resource")?.starts_with("module.") {
        return Ok(None);
    }
    let (start, end) = span(occurrence.get("Location"));
    Ok(Some(RelatedLocation {
        end,
        file: text(TOOL, occurrence, "Filename")?.to_owned(),
        start,
    }))
}

fn module_calls(cause: Option<&serde_json::Value>) -> Vec<Result<RelatedLocation, ParseError>> {
    cause
        .and_then(|cause| cause.get("Occurrences"))
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|occurrence| module_call(occurrence).transpose())
        .collect()
}

fn scanned(stderr: &[u8]) -> Result<(), ParseError> {
    let logs = String::from_utf8_lossy(stderr);
    match logs
        .lines()
        .find(|line| UNSCANNED.iter().any(|marker| line.contains(marker)))
    {
        Some(line) => Err(ParseError::shape(
            TOOL,
            format!(
                "input was not scanned: {}",
                line.split_once('\t').map_or(line, |(_, log)| log).trim()
            ),
        )),
        None => Ok(()),
    }
}

#[inline]
pub fn parse_trivy_files(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    names: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let logs = real_names(stderr, names);
    parse_report(stdout, logs.as_bytes(), code, |target| {
        numbered(target, names)
    })
    .map(found)
}

fn real_names(stderr: &[u8], names: &[&str]) -> String {
    let logs = String::from_utf8_lossy(stderr).into_owned();
    names.iter().enumerate().fold(logs, |logs, (index, name)| {
        let base = Path::new(name)
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or(name);
        logs.replace(
            &format!("file_path=\"{index}/{base}\""),
            &format!("file_path=\"{name}\""),
        )
    })
}

fn numbered(target: &str, names: &[&str]) -> Result<String, ParseError> {
    if target.is_empty()
        && let [only] = names
    {
        return Ok((*only).to_owned());
    }
    let spelled = target.replace('\\', "/");
    spelled
        .split_once('/')
        .and_then(|(index, base)| {
            let name = names.get(index.parse::<usize>().ok()?)?;
            (Path::new(name).file_name() == Some(OsStr::new(base))).then(|| (*name).to_owned())
        })
        .ok_or_else(|| ParseError::UnknownFile {
            path: target.to_owned(),
            tool: TOOL,
        })
}

#[inline]
pub fn parse_trivy_report(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
) -> Result<Vec<Reported>, ParseError> {
    parse_report(stdout, stderr, code, |target| Ok(target.to_owned()))
}

fn found(reports: Vec<Reported>) -> Vec<FileFinding> {
    reports.into_iter().map(|report| report.found).collect()
}

fn parse_report(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    file_of: impl Fn(&str) -> Result<String, ParseError>,
) -> Result<Vec<Reported>, ParseError> {
    let report = report(TOOL, stdout, stderr, code)?;
    scanned(stderr)?;
    let results = entries(TOOL, &report, "Results")?.unwrap_or_default();
    let mut findings = Vec::new();
    for result in results {
        let target = json_text(TOOL, result, "Target")?;
        let Some(misconfigurations) = entries(TOOL, result, "Misconfigurations")? else {
            continue;
        };
        let file = file_of(target)?;
        for entry in misconfigurations {
            let severity = severity(TOOL, entry)?;
            let cause = entry.get("CauseMetadata");
            let (start, end) = span(cause);
            findings.push(Reported {
                calls: module_calls(cause),
                found: FileFinding {
                    file: file.clone(),
                    finding: Finding {
                        tool_id: TOOL.to_owned(),
                        rule_id: text(TOOL, entry, "ID")?.to_owned(),
                        message: text(TOOL, entry, "Title")?.trim().to_owned(),
                        severity,
                        start,
                        end,
                        suggestions: Vec::new(),
                        encoding: ColumnEncoding::Scalars,
                        related: Vec::new(),
                    },
                },
            });
        }
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Place, ToolSeverity};

    const DIRTY: &str = r#"{"SchemaVersion":2,"Results":[{"Target":"0/Dockerfile","Class":"config","Type":"dockerfile","MisconfSummary":{"Successes":0,"Failures":2},"Misconfigurations":[{"ID":"DS-0002","Title":"Image user should not be 'root'","Severity":"HIGH","CauseMetadata":{"StartLine":1,"EndLine":3}},{"ID":"DS-0026","Title":"No HEALTHCHECK defined","Severity":"LOW","CauseMetadata":{}}]}]}"#;

    const STORAGE_ACCOUNT_WITHOUT_PROPERTIES: &str = r#"{"SchemaVersion":2,"Results":[{"Target":"","Class":"config","Type":"azure-arm","MisconfSummary":{"Successes":0,"Failures":4},"Misconfigurations":[{"ID":"AZU-0011","Title":"The minimum TLS version for Storage Accounts should be TLS1_2 or higher","Severity":"CRITICAL","Status":"FAIL","CauseMetadata":{"Provider":"Azure","Service":"storage"}},{"ID":"AZU-0057","Title":"Storage account should have logging enabled","Severity":"MEDIUM","Status":"FAIL","CauseMetadata":{"Provider":"Azure","Service":"storage"}},{"ID":"AZU-0058","Title":"Storage account should use geo-redundant replication","Severity":"LOW","Status":"FAIL","CauseMetadata":{"Provider":"Azure","Service":"storage"}},{"ID":"AZU-0059","Title":"Storage account should have secure transfer and minimum TLS version configured","Severity":"HIGH","Status":"FAIL","CauseMetadata":{"Provider":"Azure","Service":"storage"}}]},{"Target":"0.json","Class":"config","Type":"azure-arm","MisconfSummary":{"Successes":6,"Failures":2},"Misconfigurations":[{"ID":"AZU-0012","Title":"The default action on Storage account network rules should be set to deny","Severity":"CRITICAL","Status":"FAIL","CauseMetadata":{"Provider":"Azure","Service":"storage","StartLine":12,"EndLine":21,"Occurrences":[{"Filename":"0.json","Location":{"StartLine":1,"EndLine":23}},{"Filename":"0.json","Location":{}}]}},{"ID":"AZU-0061","Title":"Storage account should have infrastructure encryption enabled","Severity":"MEDIUM","Status":"FAIL","CauseMetadata":{"Provider":"Azure","Service":"storage","StartLine":12,"EndLine":21,"Occurrences":[{"Filename":"0.json","Location":{"StartLine":1,"EndLine":23}},{"Filename":"0.json","Location":{}}]}}]}]}"#;

    #[test]
    fn a_clean_run_has_no_results() {
        let clean = parse_trivy_files(b"{\"SchemaVersion\":2}", b"", Some(0i32), &["Dockerfile"])
            .expect("parsed");
        assert!(clean.is_empty(), "{clean:?}");
        let passing = br#"{"Results":[{"Target":"0/Dockerfile","Misconfigurations":null}]}"#;
        let actual = parse_trivy_files(passing, b"", Some(0i32), &["Dockerfile"]).expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn an_input_trivy_could_not_scan_is_an_error_at_exit_zero() {
        let parsed = |stderr: &str| {
            parse_trivy_report(br#"{"SchemaVersion":2}"#, stderr.as_bytes(), Some(0i32))
        };
        for line in [
            "2026-01-02T03:04:05Z\tWARN\t[helm scanner] Skipping chart\tfile_path=\".\" err=\"name is required\"",
            "ERROR\t[dockerfile scanner] Failed to parse file\tfile_path=\"Dockerfile\"",
            "ERROR\t[terraform parser] Error parsing file\tmodule=\"root\" file_path=\"main.tf\"",
        ] {
            let error = parsed(&format!("INFO\tscanning\n{line}\n")).expect_err("unscanned");
            let log = line.split_once('\t').map_or(line, |(_, log)| log);
            assert!(error.to_string().contains(log), "{error}");
        }
        let fallback = "ERROR\t[misconfig] Falling back to embedded checks\n";
        assert_eq!(parsed(fallback), Ok(Vec::new()));
    }

    #[test]
    fn misconfigurations_become_findings_with_mapped_severity() {
        let findings =
            parse_trivy_files(DIRTY.as_bytes(), b"", Some(0i32), &["Dockerfile"]).expect("parsed");
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].file, "Dockerfile");
        assert_eq!(findings[0].finding.tool_id, "trivy_config");
        assert_eq!(findings[0].finding.rule_id, "DS-0002");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(findings[0].finding.start.line, 1);
        assert_eq!(findings[0].finding.end.map(|end| end.line), Some(3));
        assert_eq!(findings[1].finding.severity, ToolSeverity::Info);
        assert_eq!(findings[1].finding.place(), Place::File);
    }

    #[test]
    fn medium_is_a_warning() {
        let medium = DIRTY.replace("HIGH", "MEDIUM");
        let findings =
            parse_trivy_files(medium.as_bytes(), b"", Some(0i32), &["Dockerfile"]).expect("parsed");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Warning);
    }

    #[test]
    fn a_finding_in_a_called_module_carries_its_module_calls() {
        let report = br#"{"Results":[{"Target":"../bucket/main.tf","Misconfigurations":[{"ID":"AWS-0092","Title":"Public ACL","Severity":"HIGH","CauseMetadata":{"Resource":"module.site","StartLine":5,"EndLine":5,"Occurrences":[{"Resource":"aws_s3_bucket_acl.b","Filename":"../bucket/main.tf","Location":{"StartLine":3,"EndLine":6}},{"Resource":"module.site","Filename":"main.tf","Location":{"StartLine":2,"EndLine":4}}]}}]}]}"#;
        let findings = parse_trivy_report(report, b"", Some(0i32)).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].found.file, "../bucket/main.tf");
        assert_eq!(findings[0].found.finding.start.line, 5);
        assert_eq!(
            findings[0].calls,
            [Ok(RelatedLocation {
                end: Some(TextPosition { line: 4, column: 1 }),
                file: "main.tf".to_owned(),
                start: TextPosition { line: 2, column: 0 },
            })]
        );
    }

    #[test]
    fn a_result_without_a_file_name_belongs_to_the_only_source() {
        let report = STORAGE_ACCOUNT_WITHOUT_PROPERTIES
            .replace(r#""Target":"0.json""#, r#""Target":"0/0.json""#);
        let findings =
            parse_trivy_files(report.as_bytes(), b"", Some(0i32), &["dx-bicep-arm/0.json"])
                .expect("parsed");
        let found: Vec<(&str, &str, ToolSeverity, u64)> = findings
            .iter()
            .map(|found| {
                let finding = &found.finding;
                (
                    found.file.as_str(),
                    finding.rule_id.as_str(),
                    finding.severity,
                    finding.start.line,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("dx-bicep-arm/0.json", "AZU-0011", ToolSeverity::Error, 0),
                ("dx-bicep-arm/0.json", "AZU-0057", ToolSeverity::Warning, 0),
                ("dx-bicep-arm/0.json", "AZU-0058", ToolSeverity::Info, 0),
                ("dx-bicep-arm/0.json", "AZU-0059", ToolSeverity::Error, 0),
                ("dx-bicep-arm/0.json", "AZU-0012", ToolSeverity::Error, 12),
                ("dx-bicep-arm/0.json", "AZU-0061", ToolSeverity::Warning, 12),
            ]
        );
    }

    #[test]
    fn a_target_that_is_missing_or_not_the_source_is_an_error() {
        let target = |value: &str| {
            format!(r#"{{"Results":[{{{value}"Misconfigurations":[]}}]}}"#).into_bytes()
        };
        for (value, accepted) in [
            (r#""Target":"","#, true),
            (r#""Target":"0/main.tf","#, true),
            (r#""Target":"main.tf","#, false),
            (r#""Target":"1/main.tf","#, false),
            (r#""Target":"other/main.tf","#, false),
            (r#""Target":null,"#, false),
            (r#""Target":[],"#, false),
            ("", false),
        ] {
            let parsed = parse_trivy_files(&target(value), b"", Some(0i32), &["infra/main.tf"]);
            assert_eq!(parsed.is_ok(), accepted, "{value}: {parsed:?}");
        }
    }

    #[test]
    fn an_unparsed_file_is_named_by_its_source_path() {
        let stderr =
            b"ts\tERROR\t[dockerfile scanner] Failed to parse file\tfile_path=\"1/Dockerfile\"";
        let error = parse_trivy_files(
            br#"{"Results":[]}"#,
            stderr,
            Some(0i32),
            &["app/Dockerfile", "web/Dockerfile"],
        )
        .expect_err("unparsed")
        .to_string();
        assert!(error.contains(r#"file_path="web/Dockerfile""#), "{error}");
    }

    #[test]
    fn unknown_files_severities_and_exits_are_errors() {
        assert!(
            parse_trivy_files(DIRTY.as_bytes(), b"", Some(0i32), &["other"])
                .err()
                .is_some()
        );
        let odd = DIRTY.replace("HIGH", "SEVERE");
        assert!(
            parse_trivy_files(odd.as_bytes(), b"", Some(0i32), &["Dockerfile"])
                .err()
                .is_some()
        );
        assert!(
            parse_trivy_files(b"", b"boom", Some(1i32), &["Dockerfile"])
                .err()
                .is_some()
        );
        assert!(
            parse_trivy_files(b"not json", b"", Some(0i32), &["Dockerfile"])
                .err()
                .is_some()
        );
    }
}
