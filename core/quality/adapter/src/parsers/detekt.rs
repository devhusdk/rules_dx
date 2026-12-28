use dx_tool_sys::text::strip_ansi;
use quick_xml::XmlVersion;
use quick_xml::encoding::Decoder;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use super::common::{FileFinding, ParseError, code_name, missing};
use crate::{ColumnEncoding, Finding, TextPosition, ToolSeverity};

const TOOL: &str = "detekt";

const INVALID_CONFIG: i32 = 3;

fn attribute(
    element: &BytesStart<'_>,
    name: &str,
    decoder: Decoder,
) -> Result<Option<String>, ParseError> {
    for item in element.attributes() {
        let candidate = item.map_err(|err| ParseError::Shape {
            detail: format!("unreadable {name} attribute: {err}"),
            tool: TOOL,
        })?;
        if candidate.key.as_ref() == name.as_bytes() {
            return candidate
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, decoder)
                .map(|value| Some(value.into_owned()))
                .map_err(|err| ParseError::Shape {
                    detail: format!("unreadable {name} value: {err}"),
                    tool: TOOL,
                });
        }
    }
    Ok(None)
}

fn required(element: &BytesStart<'_>, name: &str, decoder: Decoder) -> Result<String, ParseError> {
    attribute(element, name, decoder)?
        .ok_or_else(|| missing(TOOL, name, &String::from_utf8_lossy(element)))
}

fn severity_of(word: &str, tag: &str) -> Result<ToolSeverity, ParseError> {
    match word {
        "error" => Ok(ToolSeverity::Error),
        "warning" => Ok(ToolSeverity::Warning),
        "info" => Ok(ToolSeverity::Info),
        _ => Err(missing(TOOL, "severity", tag)),
    }
}

fn checked<'input>(files: &[&'input str], reported: &str) -> Result<&'input str, ParseError> {
    let normalized = reported.replace('\\', "/");
    let found = files
        .iter()
        .copied()
        .filter(|file| {
            let candidate = file.replace('\\', "/");
            normalized == candidate
                || normalized.ends_with(&format!("/{}", candidate.trim_start_matches("./")))
        })
        .max_by_key(|file| file.len());
    match found {
        Some(file) => Ok(file),
        None => Err(ParseError::UnknownFile {
            path: normalized,
            tool: TOOL,
        }),
    }
}

fn rule_of(source: &str) -> &str {
    source.strip_prefix("detekt.").unwrap_or(source)
}

fn finding(
    element: &BytesStart<'_>,
    file: &str,
    decoder: Decoder,
) -> Result<FileFinding, ParseError> {
    let tag = String::from_utf8_lossy(element).into_owned();
    let line = required(element, "line", decoder)?
        .parse()
        .map_err(|error| ParseError::shape(TOOL, format!("malformed line: {tag}: {error}")))?;
    let column = required(element, "column", decoder)?
        .parse()
        .map_err(|error| ParseError::shape(TOOL, format!("malformed column: {tag}: {error}")))?;
    let severity = severity_of(&required(element, "severity", decoder)?, &tag)?;
    let message = required(element, "message", decoder)?;
    let source = required(element, "source", decoder)?;
    let start = TextPosition { column, line };
    Ok(FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: TOOL.to_owned(),
            rule_id: rule_of(&source).to_owned(),
            message,
            severity,
            start,
            end: Some(start),
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Utf16,
            related: Vec::new(),
        },
    })
}

#[inline]
pub fn detekt_took_config(stdout: &[u8], code: Option<i32>) -> Result<(), ParseError> {
    if code != Some(INVALID_CONFIG) {
        return Ok(());
    }
    let text = String::from_utf8_lossy(stdout);
    let problems: Vec<String> = text
        .lines()
        .filter_map(|line| Some(strip_ansi(line).trim().strip_prefix("- ")?.to_owned()))
        .collect();
    let sections: Vec<&str> = problems
        .iter()
        .filter_map(|problem| {
            problem
                .strip_prefix("Property '")?
                .strip_suffix("' is misspelled or does not exist.")
        })
        .filter(|property| !property.contains('>'))
        .collect();
    let hint = if sections.is_empty() {
        String::new()
    } else {
        format!(
            " The detekt of dx has no plugins: when a section belongs to one, remove it or add `config: {{excludes: \"{}\"}}` to the config",
            sections.join(",")
        )
    };
    Err(ParseError::shape(
        TOOL,
        format!("detekt refused its config: {}{hint}", problems.join(" ")),
    ))
}

#[inline]
pub fn parse_detekt(
    report: &[u8],
    code: Option<i32>,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    if !matches!(code, Some(0i32 | 2i32)) {
        return Err(ParseError::Shape {
            detail: format!("exit {}", code_name(code)),
            tool: TOOL,
        });
    }
    let text = core::str::from_utf8(report).map_err(|err| ParseError::Shape {
        detail: err.to_string(),
        tool: TOOL,
    })?;
    let mut reader = Reader::from_str(text);
    let decoder = reader.decoder();
    let mut findings = Vec::new();
    let mut rooted = false;
    let mut current: Option<String> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element)) => {
                match element.local_name().as_ref() {
                    b"checkstyle" => rooted = true,
                    b"file" => {
                        let name = required(&element, "name", decoder)?;
                        current = Some(checked(files, &name)?.to_owned());
                    }
                    b"error" => {
                        let Some(file) = current.as_deref() else {
                            return Err(missing(TOOL, "file", &String::from_utf8_lossy(&element)));
                        };
                        findings.push(finding(&element, file, decoder)?);
                    }
                    _ => {}
                }
            }
            Ok(Event::End(element)) if element.local_name().as_ref() == b"file" => current = None,
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => {
                return Err(ParseError::Shape {
                    detail: err.to_string(),
                    tool: TOOL,
                });
            }
        }
    }
    if !rooted {
        return Err(ParseError::Shape {
            detail: "no <checkstyle> root".to_owned(),
            tool: TOOL,
        });
    }
    if findings.is_empty() && code == Some(2i32) {
        return Err(ParseError::Shape {
            detail: "exit 2 with no error elements".to_owned(),
            tool: TOOL,
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n<file name=\"/scratch/src/A.kt\">\n\t<error line=\"3\" column=\"13\" severity=\"info\" message=\"Private function `unused` is unused.\" source=\"detekt.UnusedPrivateMember\" />\n</file>\n</checkstyle>\n";
    const CLEAN: &str =
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n</checkstyle>\n";

    #[test]
    fn detekt_reports_info_findings_for_the_checked_file() {
        let findings = parse_detekt(DIRTY.as_bytes(), Some(2i32), &["src/A.kt"]).expect("parsed");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].file, "src/A.kt");
        assert_eq!(findings[0].finding.rule_id, "UnusedPrivateMember");
        assert_eq!(findings[0].finding.severity, ToolSeverity::Info);
        assert_eq!(
            findings[0].finding.start,
            TextPosition {
                line: 3,
                column: 13
            }
        );
    }

    #[test]
    fn detekt_names_the_plugin_sections_of_a_config_it_refused() {
        let unknown = "' is misspelled or does not exist.";
        let hint = "no plugins";
        for (properties, plugins) in [
            (
                &["formatting", "Compose"][..],
                Some("\"formatting,Compose\""),
            ),
            (&["style>MagikNumber", "formatting"], Some("\"formatting\"")),
            (&["style>MagikNumber"], None),
        ] {
            let listed: Vec<String> = properties
                .iter()
                .map(|property| format!("\t- \u{1b}[31mProperty '{property}{unknown}\u{1b}[0m"))
                .collect();
            let stdout = format!(
                "\u{1b}[31mRun failed with invalid config.\u{1b}[0m\n{}\n",
                listed.join("\n")
            );
            let error = detekt_took_config(stdout.as_bytes(), Some(3i32))
                .expect_err("refused")
                .to_string();
            for property in properties {
                assert!(
                    error.contains(&format!("'{property}{unknown}")),
                    "{property}: {error}"
                );
            }
            assert_eq!(error.contains(hint), plugins.is_some(), "{error}");
            assert!(error.contains(plugins.unwrap_or_default()), "{error}");
        }
        for code in [Some(0i32), Some(2i32)] {
            detekt_took_config(b"\t- a finding\n", code).expect("the config was read");
        }
    }

    #[test]
    fn detekt_clean_run_has_no_findings() {
        let findings = parse_detekt(CLEAN.as_bytes(), Some(0i32), &["src/A.kt"]).expect("parsed");
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn detekt_rejects_failed_runs_and_unknown_files() {
        assert!(
            parse_detekt(CLEAN.as_bytes(), Some(2i32), &["src/A.kt"])
                .err()
                .is_some()
        );
        assert!(
            parse_detekt(CLEAN.as_bytes(), Some(3i32), &["src/A.kt"])
                .err()
                .is_some()
        );
        assert!(
            parse_detekt(CLEAN.as_bytes(), None, &["src/A.kt"])
                .err()
                .is_some()
        );
        assert!(
            parse_detekt(DIRTY.as_bytes(), Some(2i32), &["other/B.kt"])
                .err()
                .is_some()
        );
        assert!(
            parse_detekt(b"not xml", Some(0i32), &["src/A.kt"])
                .err()
                .is_some()
        );
        assert!(
            parse_detekt(b"<checkstyle><file ", Some(0i32), &["x"])
                .err()
                .is_some()
        );
    }
}
