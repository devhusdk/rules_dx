use super::common::{FileFinding, ParseError, unplaced};
use super::trivy::{entries, report, severity, text};

const TOOL: &str = "trivy_image_config";

#[inline]
pub fn parse_trivy_image_config(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    input: &str,
    name: &str,
    file: &str,
) -> Result<Vec<FileFinding>, ParseError> {
    let report = report(TOOL, stdout, stderr, code)?;
    let results = entries(TOOL, &report, "Results")?.unwrap_or_default();
    let mut findings = Vec::new();
    for result in results {
        let target = text(TOOL, result, "Target")?;
        let place = if target == input {
            String::new()
        } else {
            format!(" in {target}")
        };
        let mut push = |entry: &serde_json::Value, rule: &str| -> Result<(), ParseError> {
            findings.push(unplaced(
                TOOL,
                &[file],
                text(TOOL, entry, rule)?.to_owned(),
                format!("{name}: {}{place}", text(TOOL, entry, "Title")?.trim()),
                severity(TOOL, entry)?,
            )?);
            Ok(())
        };
        for entry in entries(TOOL, result, "Misconfigurations")?.unwrap_or_default() {
            push(entry, "ID")?;
        }
        for entry in entries(TOOL, result, "Secrets")?.unwrap_or_default() {
            push(entry, "RuleID")?;
        }
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Place, ToolSeverity};

    const DIRTY: &str = r#"{"SchemaVersion":2,"Results":[{"Target":"/out/image","Class":"config","Type":"dockerfile","Misconfigurations":[{"ID":"DS-0002","Title":"Image user should not be 'root'","Severity":"HIGH"},{"ID":"DS-0026","Title":"No HEALTHCHECK defined","Severity":"LOW"}]},{"Target":"/out/image","Class":"secret","Secrets":[{"RuleID":"aws-access-key-id","Title":"AWS Access Key ID","Severity":"CRITICAL","StartLine":28}]},{"Target":"etc/key.pem","Class":"secret","Secrets":[{"RuleID":"private-key","Title":"Asymmetric Private Key","Severity":"HIGH"}]}]}"#;

    fn parse(stdout: &str) -> Result<Vec<FileFinding>, ParseError> {
        parse_trivy_image_config(
            stdout.as_bytes(),
            b"",
            Some(0),
            "/out/image",
            "image",
            "BUILD.bazel",
        )
    }

    #[test]
    fn a_clean_run_has_no_results() {
        let actual = parse("{\"SchemaVersion\":2}").expect("parsed");
        assert!(actual.is_empty(), "{actual:?}");
        let passing = r#"{"Results":[{"Target":"/out/image","Misconfigurations":null}]}"#;
        let passing_actual = parse(passing).expect("parsed");
        assert!(passing_actual.is_empty(), "{passing_actual:?}");
    }

    #[test]
    fn findings_land_on_the_build_file_and_name_the_image() {
        let findings = parse(DIRTY).expect("parsed");
        assert_eq!(findings.len(), 4);
        assert!(
            findings
                .iter()
                .all(|found| found.file == "BUILD.bazel" && found.finding.place() == Place::File)
        );
        assert!(
            findings
                .iter()
                .all(|found| found.finding.tool_id == "trivy_image_config")
        );
        assert_eq!(findings[0].finding.rule_id, "DS-0002");
        assert_eq!(
            findings[0].finding.message,
            "image: Image user should not be 'root'"
        );
        assert_eq!(findings[0].finding.severity, ToolSeverity::Error);
        assert_eq!(findings[1].finding.severity, ToolSeverity::Info);
        assert_eq!(findings[2].finding.rule_id, "aws-access-key-id");
        assert_eq!(findings[2].finding.severity, ToolSeverity::Error);
        assert_eq!(
            findings[3].finding.message,
            "image: Asymmetric Private Key in etc/key.pem"
        );
    }

    #[test]
    fn medium_is_a_warning() {
        let medium = DIRTY.replace("HIGH", "MEDIUM");
        assert_eq!(
            parse(&medium).expect("parsed")[0].finding.severity,
            ToolSeverity::Warning
        );
    }

    #[test]
    fn unknown_severities_and_exits_are_errors() {
        assert!(parse(&DIRTY.replace("HIGH", "SEVERE")).err().is_some());
        assert!(
            parse_trivy_image_config(
                b"",
                b"boom",
                Some(1i32),
                "/out/image",
                "image",
                "BUILD.bazel"
            )
            .err()
            .is_some()
        );
        assert!(parse("not json").err().is_some());
    }
}
