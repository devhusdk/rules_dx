use super::common::{FileFinding, ParseError, as_text, code_name, finding};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};
use quality_manifest::rendered::RenderedFile;

const TOOL: &str = "helm";
const CHART_ERRORS: [&str; 17] = [
    "an error occurred while checking for chart dependencies",
    "cannot load Chart.lock: ",
    "cannot load Chart.yaml: ",
    "cannot load requirements.lock: ",
    "cannot load requirements.yaml: ",
    "cannot load values.yaml: ",
    "chart dependencies processing failed: ",
    "double-star (**) syntax is not supported",
    "error unpacking subchart ",
    "failed to parse ",
    "invalid chart apiVersion",
    "library charts are not installable",
    "syntax error in pattern",
    "type mismatch on ",
    "unsupported chart version",
    "validation: ",
    "values don't meet the specifications of the schema(s)",
];

fn join(chart_dir: &str, rel: &str) -> String {
    if chart_dir.is_empty() {
        rel.to_owned()
    } else {
        format!("{chart_dir}/{rel}")
    }
}

fn location(message: &str) -> Option<(String, TextPosition)> {
    let delimiters = |ch: char| ch.is_whitespace() || matches!(ch, '(' | ')' | '"' | ',');
    for token in message.split(delimiters) {
        let trimmed = token.trim_end_matches(':');
        let Some((head, last_text)) = trimmed.rsplit_once(':') else {
            continue;
        };
        let Ok(last) = last_text.parse::<u64>() else {
            continue;
        };
        let (path, line, column) = head
            .rsplit_once(':')
            .and_then(|(path, line)| Some((path, line.parse::<u64>().ok()?, last)))
            .unwrap_or((head, last, 0));
        if let Some((_, rel)) = path.split_once('/')
            && !rel.is_empty()
        {
            return Some((rel.to_owned(), TextPosition { column, line }));
        }
    }
    None
}

fn pick_file(
    chart_dir: &str,
    named: Option<(String, TextPosition)>,
    files: &[&str],
) -> Result<(String, TextPosition), ParseError> {
    if let Some((rel, start)) = named {
        let candidate = join(chart_dir, &rel);
        if files.contains(&candidate.as_str()) {
            return Ok((candidate, start));
        }
    }
    let chart = join(chart_dir, "Chart.yaml");
    if files.contains(&chart.as_str()) {
        Ok((chart, TextPosition::FILE))
    } else {
        Err(ParseError::UnknownFile {
            path: chart,
            tool: TOOL,
        })
    }
}

fn one(
    rule: &str,
    message: &str,
    severity: ToolSeverity,
    named: Option<&str>,
    chart_dir: &str,
    files: &[&str],
) -> Result<FileFinding, ParseError> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err(ParseError::shape(TOOL, "a diagnostic without a message"));
    }
    let place = location(trimmed).or_else(|| named.map(|rel| (rel.to_owned(), TextPosition::FILE)));
    let (file, start) = pick_file(chart_dir, place, files)?;
    Ok(finding(
        TOOL,
        &file,
        rule.to_owned(),
        trimmed.to_owned(),
        severity,
        start,
        ColumnEncoding::Scalars,
    ))
}

#[inline]
pub fn parse_helm_lint(
    stdout: &[u8],
    code: Option<i32>,
    chart_dir: &str,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    if !matches!(code, Some(0i32 | 1i32)) {
        return Err(ParseError::shape(TOOL, format!("exit {}", code_name(code))));
    }
    let text = as_text(TOOL, stdout)?;
    let mut blocks: Vec<(ToolSeverity, bool, String, String)> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty()
            || line.starts_with("==> ")
            || line.starts_with("Error: ")
            || line.starts_with("1 chart(s) linted")
        {
            continue;
        }
        let level = [
            ("[ERROR] ", Some(ToolSeverity::Error)),
            ("[WARNING] ", Some(ToolSeverity::Warning)),
            ("[INFO] ", None),
        ]
        .into_iter()
        .find_map(|(prefix, level)| line.strip_prefix(prefix).map(|rest| (rest, level)));
        match level {
            Some((rest, level)) => {
                let (path, message) = rest.split_once(": ").unwrap_or(("", rest));
                let severity = level.unwrap_or(ToolSeverity::Warning);
                blocks.push((
                    severity,
                    level.is_none(),
                    path.trim().to_owned(),
                    message.to_owned(),
                ));
            }
            None if line.starts_with([' ', '\t']) => match blocks.last_mut() {
                Some(block) => {
                    block.3.push('\n');
                    block.3.push_str(line.trim());
                }
                None => return Err(ParseError::shape(TOOL, format!("stray line {line:?}"))),
            },
            None => {
                return Err(ParseError::shape(
                    TOOL,
                    format!(
                        "unrecognised line {:?}",
                        line.chars().take(80).collect::<String>()
                    ),
                ));
            }
        }
    }
    let errors = blocks
        .iter()
        .filter(|block| block.0 == ToolSeverity::Error)
        .count();
    if (code == Some(1i32)) != (errors > 0usize) {
        return Err(ParseError::shape(
            TOOL,
            format!(
                "exit {} disagrees with {errors} error line(s)",
                code_name(code)
            ),
        ));
    }
    let mut findings = Vec::new();
    for pair in &blocks {
        let severity = &pair.0;
        let info = &pair.1;
        let path = &pair.2;
        let message = &pair.3;
        if *info {
            continue;
        }
        let named = (!path.is_empty() && !path.ends_with('/')).then_some(path.as_str());
        let rule = if *severity == ToolSeverity::Error {
            "error"
        } else {
            "warning"
        };
        findings.push(one(rule, message, *severity, named, chart_dir, files)?);
    }
    Ok(findings)
}

fn blames_the_chart(text: &str, message: &str) -> bool {
    location(message).is_some()
        || text.lines().any(|line| line.starts_with("Use --debug"))
        || CHART_ERRORS.iter().any(|lead| message.starts_with(lead))
}

#[inline]
pub fn parse_helm_template_error(
    stderr: &[u8],
    chart_dir: &str,
    files: &[&str],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, stderr)?;
    let Some(start) = text.lines().position(|line| line.starts_with("Error: ")) else {
        return Err(ParseError::shape(
            TOOL,
            "helm template failed without an Error line",
        ));
    };
    let mut message = String::new();
    for (index, line) in text.lines().skip(start).enumerate() {
        if line.trim().is_empty() || line.starts_with("Use --debug") {
            break;
        }
        let body = if index == 0 {
            line.strip_prefix("Error: ").unwrap_or(line)
        } else {
            line.trim()
        };
        if !message.is_empty() {
            message.push('\n');
        }
        message.push_str(body);
    }
    if !blames_the_chart(text, &message) {
        return Err(ParseError::shape(
            TOOL,
            format!("helm template failed before rendering: {message}"),
        ));
    }
    Ok(vec![one(
        "template",
        &message,
        ToolSeverity::Error,
        None,
        chart_dir,
        files,
    )?])
}

#[inline]
pub fn split_rendered(stdout: &[u8]) -> Result<Vec<RenderedFile>, ParseError> {
    quality_manifest::rendered::split_rendered(stdout).map_err(|err| ParseError::shape(TOOL, err.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &[&str] = &["c/Chart.yaml", "c/templates/a.yaml", "c/values.yaml"];

    #[test]
    fn helm_lint_reads_the_v4_template_error_position() {
        let out = b"==> Linting c\n[ERROR] templates/: demo/templates/a.yaml:4:18\n  executing \"demo/templates/a.yaml\" at <.Values.x>:\n    nil pointer\n\nError: 1 chart(s) linted, 1 chart(s) failed\n";
        let found = parse_helm_lint(out, Some(1i32), "c", FILES).expect("parses");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "c/templates/a.yaml");
        assert_eq!(
            found[0].finding.start,
            TextPosition {
                line: 4,
                column: 18
            }
        );
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
    }

    #[test]
    fn helm_lint_maps_chart_yaml_and_levels() {
        let out = b"[ERROR] Chart.yaml: version 'bad' is not a valid SemVer\n[WARNING] Chart.yaml: odd\n[INFO] Chart.yaml: icon is recommended\n[ERROR] : unable to load chart\n\tvalidation: bad\n";
        let found = parse_helm_lint(out, Some(1i32), "c", FILES).expect("parses");
        assert_eq!(found.len(), 3);
        assert!(found.iter().all(|entry| entry.file == "c/Chart.yaml"));
        assert_eq!(found[1].finding.severity, ToolSeverity::Warning);
        assert!(found[2].finding.message.contains("validation: bad"));
    }

    #[test]
    fn helm_lint_fails_closed_on_disagreeing_exit() {
        assert!(
            parse_helm_lint(b"[ERROR] Chart.yaml: x\n", Some(0i32), "c", FILES)
                .err()
                .is_some()
        );
        assert!(parse_helm_lint(b"", Some(1i32), "c", FILES).err().is_some());
        assert!(parse_helm_lint(b"", Some(2i32), "c", FILES).err().is_some());
        assert!(parse_helm_lint(b"", None, "c", FILES).err().is_some());
        assert!(
            parse_helm_lint(b"weird\n", Some(0i32), "c", FILES)
                .err()
                .is_some()
        );
        let actual = parse_helm_lint(b"", Some(0i32), "c", FILES).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn helm_lint_drops_info_only_output() {
        let out = b"[INFO] Chart.yaml: icon is recommended\n";
        let actual = parse_helm_lint(out, Some(0i32), "c", FILES).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn helm_template_error_names_the_template() {
        let err = b"Error: execution error at (demo/templates/a.yaml:1:6): boom\n\nUse --debug flag to render out invalid YAML\n";
        let found = parse_helm_template_error(err, "c", FILES).expect("parses");
        assert_eq!(found[0].file, "c/templates/a.yaml");
        assert_eq!(found[0].finding.start, TextPosition { line: 1, column: 6 });
        let multi = b"Error: demo/templates/a.yaml:1:13\n  executing \"x\"\n\nUse --debug flag\n";
        let found_multi = parse_helm_template_error(multi, "c", FILES).expect("parses");
        assert_eq!(
            found_multi[0].finding.start,
            TextPosition {
                line: 1,
                column: 13
            }
        );
        let bare = b"Error: parse error at (demo/templates/a.yaml:1): missing value for if\n";
        let found_bare = parse_helm_template_error(bare, "c", FILES).expect("parses");
        assert_eq!(
            found_bare[0].finding.start,
            TextPosition { line: 1, column: 0 }
        );
        for (unplaced, rest) in [
            (
                "execution error at (demo/templates/gone.yaml:40:6): boom",
                "",
            ),
            (
                "chart requires kubeVersion: >=99.0.0 which is incompatible with Kubernetes v1.34.0",
                "\nUse --debug flag to render out invalid YAML\n",
            ),
            (
                "values don't meet the specifications of the schema(s) in the following chart(s):\ndemo:\n- at '/x': got string, want integer",
                "",
            ),
            (
                "cannot load Chart.yaml: error converting YAML to JSON: yaml: mapping values are not allowed in this context",
                "",
            ),
            (
                "chart dependencies processing failed: type mismatch on s: %!t(float64=3)",
                "",
            ),
            ("double-star (**) syntax is not supported", ""),
            ("error unpacking subchart z.tgz in demo: unexpected EOF", ""),
            ("invalid chart apiVersion", ""),
            ("library charts are not installable", ""),
            ("syntax error in pattern", ""),
            ("type mismatch on s: %!t(float64=3)", ""),
        ] {
            let found_chart = parse_helm_template_error(
                format!("Error: {unplaced}\n{rest}").as_bytes(),
                "c",
                FILES,
            )
            .expect("parses");
            assert_eq!(found_chart[0].file, "c/Chart.yaml");
            assert_eq!(found_chart[0].finding.message, unplaced);
            assert_eq!(found_chart[0].finding.start, TextPosition::FILE);
        }
    }

    #[test]
    fn helm_template_error_fails_closed() {
        for stderr in [
            "",
            "Error: no such thing\n",
            "Error: unknown flag: --frobnicate\n",
            "Error: open /work/c/values.yaml: no such file or directory\n",
            "Error: path \"/work/c\" not found\n",
        ] {
            assert!(
                parse_helm_template_error(stderr.as_bytes(), "c", FILES)
                    .err()
                    .is_some(),
                "{stderr}"
            );
        }
        let other = b"Error: execution error at (demo/templates/gone.yaml:1:6): boom\n";
        assert!(
            parse_helm_template_error(other, "c", &["c/templates/a.yaml"])
                .err()
                .is_some()
        );
    }
}
