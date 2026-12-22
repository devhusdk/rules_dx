use super::common::{FileFinding, ParseError, as_text, code_name, finding};
use crate::{ColumnEncoding, TextPosition, ToolSeverity};
use quality_manifest::rendered::RenderedFile;

const TOOL: &str = "helm";
const TEMPLATE_ONLY_ERRORS: [&str; 6] = [
    "an error occurred while checking for chart dependencies",
    "chart dependencies processing failed: ",
    "invalid chart apiVersion",
    "type mismatch on ",
    "unsupported chart version",
    "values don't meet the specifications of the schema(s)",
];

#[derive(Debug, Clone, Copy)]
pub struct Chart<'run> {
    pub dir: &'run str,
    pub files: &'run [&'run str],
    pub values: &'run [(&'run str, &'run str)],
}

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
    chart: &Chart<'_>,
    named: Option<(String, TextPosition)>,
) -> Result<(String, TextPosition), ParseError> {
    if let Some((rel, start)) = named {
        let candidate = join(chart.dir, &rel);
        if chart.files.contains(&candidate.as_str()) {
            return Ok((candidate, start));
        }
    }
    let chart_yaml = join(chart.dir, "Chart.yaml");
    if chart.files.contains(&chart_yaml.as_str()) {
        Ok((chart_yaml, TextPosition::FILE))
    } else {
        Err(ParseError::UnknownFile {
            path: chart_yaml,
            tool: TOOL,
        })
    }
}

fn one(
    rule: &str,
    message: &str,
    severity: ToolSeverity,
    named: Option<&str>,
    chart: &Chart<'_>,
) -> Result<FileFinding, ParseError> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err(ParseError::shape(TOOL, "a diagnostic without a message"));
    }
    let place = location(trimmed).or_else(|| named.map(|rel| (rel.to_owned(), TextPosition::FILE)));
    let (file, start) = pick_file(chart, place)?;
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

fn error_message(stderr: &str) -> Option<String> {
    let mut lines = stderr
        .lines()
        .skip_while(|line| !line.starts_with("Error: "));
    let first = lines.next()?.strip_prefix("Error: ")?.trim();
    let rest = lines
        .take_while(|line| !line.trim().is_empty() && !line.starts_with("Use --debug"))
        .map(str::trim);
    let message = core::iter::once(first)
        .chain(rest)
        .collect::<Vec<_>>()
        .join("\n");
    (!message.is_empty()).then_some(message)
}

fn broken_values<'text>(message: &'text str, chart: &Chart<'_>) -> Option<(String, &'text str)> {
    let blamed = message.strip_prefix("failed to parse ")?;
    chart.values.iter().find_map(|&(file, path)| {
        let why = blamed.strip_prefix(path)?.strip_prefix(": ")?;
        Some((file.to_owned(), why))
    })
}

#[inline]
pub fn parse_helm_lint(
    stdout: &[u8],
    stderr: &[u8],
    code: Option<i32>,
    chart: &Chart<'_>,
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
            None => {
                let Some(block) = blocks.last_mut() else {
                    return Err(ParseError::shape(
                        TOOL,
                        format!(
                            "unrecognised line {:?}",
                            line.chars().take(80).collect::<String>()
                        ),
                    ));
                };
                block.3.push('\n');
                block.3.push_str(line.trim());
            }
        }
    }
    if code == Some(1i32)
        && blocks.is_empty()
        && let Some(message) = error_message(as_text(TOOL, stderr)?)
        && let Some((file, why)) = broken_values(&message, chart)
    {
        return Ok(vec![finding(
            TOOL,
            &file,
            "error".to_owned(),
            why.to_owned(),
            ToolSeverity::Error,
            TextPosition::FILE,
            ColumnEncoding::Scalars,
        )]);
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
        findings.push(one(rule, message, *severity, named, chart)?);
    }
    Ok(findings)
}

fn blames_the_chart(text: &str, message: &str) -> bool {
    location(message).is_some()
        || text.lines().any(|line| line.starts_with("Use --debug"))
        || TEMPLATE_ONLY_ERRORS
            .iter()
            .any(|lead| message.starts_with(lead))
}

fn repeats(linted: &FileFinding, message: &str) -> bool {
    let said: Vec<&str> = linted.finding.message.lines().collect();
    linted.finding.severity == ToolSeverity::Error
        && message.lines().all(|line| said.contains(&line))
}

#[inline]
pub fn parse_helm_template_error(
    stderr: &[u8],
    chart: &Chart<'_>,
    linted: &[FileFinding],
) -> Result<Vec<FileFinding>, ParseError> {
    let text = as_text(TOOL, stderr)?;
    let Some(message) = error_message(text) else {
        return Err(ParseError::shape(
            TOOL,
            "helm template failed without an Error line",
        ));
    };
    let why = broken_values(&message, chart).map_or(message.as_str(), |(_, why)| why);
    if linted.iter().any(|item| repeats(item, why)) {
        return Ok(Vec::new());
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
        chart,
    )?])
}

#[inline]
pub fn split_rendered(stdout: &[u8]) -> Result<Vec<RenderedFile>, ParseError> {
    quality_manifest::rendered::split_rendered(stdout).map_err(|err| ParseError::shape(TOOL, err.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHART: Chart<'_> = Chart {
        dir: "c",
        files: &[
            "c/Chart.yaml",
            "c/extra.yaml",
            "c/templates/a.yaml",
            "c/values.yaml",
        ],
        values: &[("c/extra.yaml", "/work/c/extra.yaml")],
    };
    const SCHEMA_LINT: &str = "==> Linting /work/c\n[ERROR] values.yaml: - at '/a': got string, want integer\n- at '/name': got number, want string\n\n[ERROR] templates/: values don't meet the specifications of the schema(s) in the following chart(s):\ndemo:\n- at '/name': got number, want string\n- at '/a': got string, want integer\n\n\n";
    const INCLUDE_LINT: &str = "==> Linting /work/c\n[ERROR] templates/: demo/templates/a.yaml:1:6\n  executing \"demo/templates/a.yaml\" at <include \"nope\" .>:\n    error calling include:\ntemplate: no template \"nope\" associated with template \"gotpl\"\n\n";

    #[test]
    fn helm_lint_reads_the_v4_template_error_position() {
        let out = b"==> Linting c\n[ERROR] templates/: demo/templates/a.yaml:4:18\n  executing \"demo/templates/a.yaml\" at <.Values.x>:\n    nil pointer\n\nError: 1 chart(s) linted, 1 chart(s) failed\n";
        let found = parse_helm_lint(out, b"", Some(1i32), &CHART).expect("parses");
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
        let found = parse_helm_lint(out, b"", Some(1i32), &CHART).expect("parses");
        assert_eq!(found.len(), 3);
        assert!(found.iter().all(|entry| entry.file == "c/Chart.yaml"));
        assert_eq!(found[1].finding.severity, ToolSeverity::Warning);
        assert!(found[2].finding.message.contains("validation: bad"));
    }

    #[test]
    fn helm_lint_fails_closed_on_disagreeing_exit() {
        assert!(
            parse_helm_lint(b"[ERROR] Chart.yaml: x\n", b"", Some(0i32), &CHART)
                .err()
                .is_some()
        );
        assert!(
            parse_helm_lint(b"", b"", Some(1i32), &CHART)
                .err()
                .is_some()
        );
        assert!(
            parse_helm_lint(b"", b"", Some(2i32), &CHART)
                .err()
                .is_some()
        );
        assert!(parse_helm_lint(b"", b"", None, &CHART).err().is_some());
        assert!(
            parse_helm_lint(b"weird\n", b"", Some(0i32), &CHART)
                .err()
                .is_some()
        );
        let actual = parse_helm_lint(b"", b"", Some(0i32), &CHART).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn helm_lint_drops_info_only_output() {
        let out = b"[INFO] Chart.yaml: icon is recommended\n";
        let actual = parse_helm_lint(out, b"", Some(0i32), &CHART).expect("clean");
        assert!(actual.is_empty(), "{actual:?}");
    }

    #[test]
    fn helm_template_error_names_the_template() {
        let err = b"Error: execution error at (demo/templates/a.yaml:1:6): boom\n\nUse --debug flag to render out invalid YAML\n";
        let found = parse_helm_template_error(err, &CHART, &[]).expect("parses");
        assert_eq!(found[0].file, "c/templates/a.yaml");
        assert_eq!(found[0].finding.start, TextPosition { line: 1, column: 6 });
        let multi = b"Error: demo/templates/a.yaml:1:13\n  executing \"x\"\n\nUse --debug flag\n";
        let found_multi = parse_helm_template_error(multi, &CHART, &[]).expect("parses");
        assert_eq!(
            found_multi[0].finding.start,
            TextPosition {
                line: 1,
                column: 13
            }
        );
        let bare = b"Error: parse error at (demo/templates/a.yaml:1): missing value for if\n";
        let found_bare = parse_helm_template_error(bare, &CHART, &[]).expect("parses");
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
                "an error occurred while checking for chart dependencies. You may need to run 'helm dependency build' to fetch missing dependencies: found in Chart.yaml, but missing in charts/ directory: sub",
                "",
            ),
            (
                "chart dependencies processing failed: type mismatch on s: %!t(float64=3)",
                "",
            ),
            ("invalid chart apiVersion", ""),
            ("type mismatch on s: %!t(float64=3)", ""),
            ("unsupported chart version", ""),
        ] {
            let found_chart = parse_helm_template_error(
                format!("Error: {unplaced}\n{rest}").as_bytes(),
                &CHART,
                &[],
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
            "Error: \n",
            "Error: no such thing\n",
            "Error: syntax error in pattern\n",
            "Error: error unpacking subchart z.tgz in demo: unexpected EOF\n",
            "Error: unknown flag: --frobnicate\n",
            "Error: open /work/c/values.yaml: no such file or directory\n",
            "Error: path \"/work/c\" not found\n",
        ] {
            assert!(
                parse_helm_template_error(stderr.as_bytes(), &CHART, &[])
                    .err()
                    .is_some(),
                "{stderr}"
            );
        }
        let other = b"Error: execution error at (demo/templates/gone.yaml:1:6): boom\n";
        let no_chart_yaml = Chart {
            files: &["c/templates/a.yaml"],
            ..CHART
        };
        assert!(
            parse_helm_template_error(other, &no_chart_yaml, &[])
                .err()
                .is_some()
        );
    }

    fn linted(stdout: &str, code: i32) -> Vec<FileFinding> {
        parse_helm_lint(stdout.as_bytes(), b"", Some(code), &CHART).expect("lint parses")
    }

    #[test]
    fn helm_lint_reads_messages_of_several_lines() {
        for (stdout, expected) in [
            (
                SCHEMA_LINT,
                vec![
                    (
                        "c/values.yaml",
                        "- at '/a': got string, want integer\n- at '/name': got number, want string",
                    ),
                    (
                        "c/Chart.yaml",
                        "values don't meet the specifications of the schema(s) in the following chart(s):\ndemo:\n- at '/name': got number, want string\n- at '/a': got string, want integer",
                    ),
                ],
            ),
            (
                INCLUDE_LINT,
                vec![(
                    "c/templates/a.yaml",
                    "demo/templates/a.yaml:1:6\nexecuting \"demo/templates/a.yaml\" at <include \"nope\" .>:\nerror calling include:\ntemplate: no template \"nope\" associated with template \"gotpl\"",
                )],
            ),
        ] {
            let found = linted(stdout, 1);
            let shown: Vec<(&str, &str)> = found
                .iter()
                .map(|item| (item.file.as_str(), item.finding.message.as_str()))
                .collect();
            assert_eq!(shown, expected);
        }
    }

    #[test]
    fn helm_template_adds_only_what_lint_did_not_report() {
        for (stdout, code, stderr, added) in [
            (
                SCHEMA_LINT,
                1,
                "Error: values don't meet the specifications of the schema(s) in the following chart(s):\ndemo:\n- at '/a': got string, want integer\n- at '/name': got number, want string\n\n",
                Some(0),
            ),
            (
                INCLUDE_LINT,
                1,
                "Error: demo/templates/a.yaml:1:6\n  executing \"demo/templates/a.yaml\" at <include \"nope\" .>:\n    error calling include:\ntemplate: no template \"nope\" associated with template \"gotpl\"\n\nUse --debug flag to render out invalid YAML\n",
                Some(0),
            ),
            (
                "==> Linting /work/c\n[WARNING] templates/: directory does not exist\n[ERROR] : unable to load chart\n\tsyntax error in pattern\n\n",
                1,
                "Error: syntax error in pattern\n",
                Some(0),
            ),
            (
                "==> Linting /work/c\n[ERROR] templates/: error unpacking subchart z-1.0.0.tgz in demo: unexpected EOF\n[ERROR] : unable to load chart\n\terror unpacking subchart z-1.0.0.tgz in demo: unexpected EOF\n\n",
                1,
                "Error: error unpacking subchart z-1.0.0.tgz in demo: unexpected EOF\n",
                Some(0),
            ),
            (
                "==> Linting /work/c\n[ERROR] values.yaml: - at '/name': got string, want integer\n\n[WARNING] templates/: directory does not exist\n\n",
                1,
                "Error: values don't meet the specifications of the schema(s) in the following chart(s):\ndemo:\n- at '/name': got string, want integer\n\n",
                Some(1),
            ),
            (
                "==> Linting /work/c\n[ERROR] /work/c: chart metadata is missing these dependencies: sub\n\n",
                1,
                "Error: type mismatch on sub: %!t(float64=3)\n",
                Some(1),
            ),
            (
                "==> Linting /work/c\n[ERROR] Chart.yaml: apiVersion 'v3' is not valid. The value must be either \"v1\" or \"v2\"\n\n",
                1,
                "Error: invalid chart apiVersion\n",
                Some(1),
            ),
            (
                "==> Linting /work/c\n[WARNING] /work/c: chart directory is missing these dependencies: sub\n\n1 chart(s) linted, 0 chart(s) failed\n",
                0,
                "Error: an error occurred while checking for chart dependencies. You may need to run 'helm dependency build' to fetch missing dependencies: found in Chart.yaml, but missing in charts/ directory: sub\n",
                Some(1),
            ),
            (
                SCHEMA_LINT,
                1,
                "Error: open /work/c/values.yaml: permission denied\n",
                None,
            ),
            (SCHEMA_LINT, 1, "Error: \n", None),
            (SCHEMA_LINT, 1, "panic: runtime error\n", None),
        ] {
            let found = parse_helm_template_error(stderr.as_bytes(), &CHART, &linted(stdout, code));
            assert_eq!(found.ok().map(|items| items.len()), added, "{stderr}");
        }
    }

    #[test]
    fn helm_places_a_broken_values_file_on_that_file() {
        let why = "cannot unmarshal yaml document: error converting YAML to JSON: yaml: mapping values are not allowed in this context";
        let stderr = format!("Error: failed to parse /work/c/extra.yaml: {why}\n");
        let found =
            parse_helm_lint(b"", stderr.as_bytes(), Some(1i32), &CHART).expect("lint parses");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "c/extra.yaml");
        assert_eq!(found[0].finding.message, why);
        assert_eq!(found[0].finding.severity, ToolSeverity::Error);
        assert_eq!(found[0].finding.start, TextPosition::FILE);
        let repeated = parse_helm_template_error(stderr.as_bytes(), &CHART, &found);
        assert_eq!(repeated.expect("template parses"), Vec::new());
        for crash in [
            "Error: failed to parse /work/other.yaml: cannot unmarshal yaml document\n",
            "Error: open /work/c/extra.yaml: permission denied\n",
            "Error: unknown flag: --frobnicate\n",
        ] {
            assert!(
                parse_helm_lint(b"", crash.as_bytes(), Some(1i32), &CHART)
                    .err()
                    .is_some(),
                "{crash}"
            );
        }
    }
}
