use quality_finding::common::{FileFinding, ParseError, finding};
use regex::Regex;
use serde::Deserialize as _;
use std::sync::LazyLock;
use yaml_serde::{Deserializer, Value};

pub use crate::suppression_guard_gen::MARKERS;
use crate::{ColumnEncoding, Finding, PlacementText, TextPosition, ToolSeverity};

const TOOL: &str = "ast_grep";

#[derive(Debug, Clone, Copy)]
pub struct Form {
    pub enforced: bool,
    pub parsed: &'static [&'static str],
    pub pattern: &'static str,
    pub reason: &'static str,
    pub reasonless: &'static str,
    pub texts: &'static [&'static str],
    pub unparsed: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct Markers {
    pub forms: &'static [Form],
    pub message: &'static str,
    pub rule: &'static str,
}

struct Finder {
    form: &'static Form,
    marker: Regex,
    reason: Option<Regex>,
    rule: &'static str,
}

static FINDERS: LazyLock<Vec<Finder>> = LazyLock::new(|| {
    MARKERS
        .iter()
        .flat_map(|markers| markers.forms.iter().map(|form| (markers.rule, form)))
        .filter_map(|(rule, form)| {
            Some(Finder {
                form,
                marker: Regex::new(form.pattern).ok()?,
                reason: if form.reason.is_empty() {
                    None
                } else {
                    Some(Regex::new(&format!("^(?:{})", form.reason)).ok()?)
                },
                rule,
            })
        })
        .collect()
});

pub fn bans_ignores(pack: &str) -> Result<bool, ParseError> {
    for document in Deserializer::from_str(pack) {
        let rule = Value::deserialize(document).map_err(|error| {
            ParseError::shape(TOOL, format!("the bound rules are not YAML: {error}"))
        })?;
        let ignores = rule
            .get("metadata")
            .and_then(|metadata| metadata.get("ignores"));
        if ignores.and_then(Value::as_str) == Some("banned") {
            return Ok(true);
        }
    }
    Ok(false)
}

#[must_use]
pub fn suppression_guard(file: &str, source: &str, banned: bool) -> Vec<FileFinding> {
    let base = base_name(file);
    let mut findings = Vec::new();
    for markers in MARKERS {
        let texts: Vec<&str> = markers
            .forms
            .iter()
            .filter(|form| (banned || !form.enforced) && named(form.unparsed, base))
            .flat_map(|form| form.texts.iter().copied())
            .collect();
        for (line, text) in (1..).zip(source.lines()) {
            let first = texts
                .iter()
                .filter_map(|marker| position(text, marker))
                .min();
            if let Some(offset) = first {
                findings.push(finding(
                    TOOL,
                    file,
                    markers.rule.to_owned(),
                    markers.message.to_owned(),
                    ToolSeverity::Error,
                    TextPosition {
                        column: u64::try_from(offset).unwrap_or(u64::MAX - 1) + 1,
                        line,
                    },
                    ColumnEncoding::Utf8,
                ));
            }
        }
    }
    findings
}

#[must_use]
pub fn without_reasoned(mut entry: FileFinding, source: &str) -> Option<FileFinding> {
    let rule = &entry.finding.rule_id;
    let takes_reasons = MARKERS
        .iter()
        .filter(|markers| markers.rule == rule)
        .flat_map(|markers| markers.forms)
        .any(|form| !form.reason.is_empty());
    if !takes_reasons {
        return Some(entry);
    }
    let Some(text) = reported_text(source, &entry.finding) else {
        return Some(entry);
    };
    let base = base_name(&entry.file);
    let known: Vec<&Finder> = FINDERS
        .iter()
        .filter(|finder| {
            finder.rule == rule
                || named(finder.form.parsed, base)
                || named(finder.form.unparsed, base)
        })
        .collect();
    let mut reasoned = false;
    for finder in known
        .iter()
        .filter(|finder| finder.rule == rule && !finder.form.enforced)
    {
        for marker in finder.marker.find_iter(text) {
            let Some(reason) = &finder.reason else {
                return Some(entry);
            };
            let end = known
                .iter()
                .filter_map(|next| next.marker.find_at(text, marker.end()))
                .map(|next| next.start())
                .min()
                .unwrap_or(text.len());
            if !gives_reason(reason, text.get(marker.end()..end).unwrap_or_default()) {
                finder
                    .form
                    .reasonless
                    .clone_into(&mut entry.finding.message);
                return Some(entry);
            }
            reasoned = true;
        }
    }
    (!reasoned).then_some(entry)
}

fn gives_reason(reason: &Regex, after_marker: &str) -> bool {
    reason
        .find(after_marker)
        .and_then(|found| after_marker.get(found.end()..))
        .is_some_and(|words| words.chars().any(char::is_alphabetic))
}

fn reported_text<'source>(source: &'source str, finding: &Finding) -> Option<&'source str> {
    let text = PlacementText::new(source).ok()?;
    let start =
        text.line_col_to_byte(finding.start.line, finding.start.column, finding.encoding)?;
    let end = match finding.end {
        Some(end) => text.line_col_to_byte(end.line, end.column, finding.encoding)?,
        None => text.line_end_to_byte(finding.start.line)?,
    };
    source.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
}

fn base_name(file: &str) -> &str {
    file.rsplit(['/', '\\']).next().unwrap_or(file)
}

fn named(suffixes: &[&str], base: &str) -> bool {
    suffixes.iter().any(|suffix| {
        if suffix.starts_with('.') {
            base.ends_with(suffix)
        } else {
            base == *suffix
        }
    })
}

fn position(line: &str, marker: &str) -> Option<usize> {
    if marker.starts_with(['@', '#', '-']) {
        let code = line.trim_start();
        return code.starts_with(marker).then_some(line.len() - code.len());
    }
    line.match_indices(marker)
        .map(|(offset, _)| offset)
        .find(|offset| !line.get(..*offset).is_some_and(quoted))
}

fn quoted(before: &str) -> bool {
    let mut open = None;
    let mut escaped = false;
    for ch in before.chars() {
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if open == Some(ch) {
            open = None;
        } else if open.is_none() && matches!(ch, '"' | '`') {
            open = Some(ch);
        }
    }
    open.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn found(file: &str, source: &str) -> Vec<(String, u64, u64)> {
        suppression_guard(file, source, false)
            .into_iter()
            .map(|entry| {
                assert_eq!(entry.finding.severity, ToolSeverity::Error);
                (
                    entry.finding.rule_id,
                    entry.finding.start.line,
                    entry.finding.start.column,
                )
            })
            .collect()
    }

    const SAMPLES: &[(&str, &str, &str)] = &[
        ("biome_suppression", "a.jsonc", "// biome-ignore lint: x\n"),
        ("bicep_suppression", "a.bicep", "#disable-next-line no-x\n"),
        (
            "buildifier_suppression",
            "BUILD",
            "# buildifier: disable=x\n",
        ),
        ("chktex_suppression", "a.tex", "a -- b % chktex 8\n"),
        (
            "clang_syntax_suppression",
            "a.mm",
            "#pragma clang diagnostic ignored \"-Wx\"\n",
        ),
        ("clang_tidy_suppression", "a.m", "int x; // NOLINT\n"),
        (
            "cmakelint_suppression",
            "CMakeLists.txt",
            "# lint_cmake: -linelength\n",
        ),
        ("dialyzer_suppression", "a.erl", "-dialyzer(no_return).\n"),
        ("djlint_suppression", "a.html", "<!-- djlint:off H001 -->\n"),
        (
            "dscanner_suppression",
            "a.d",
            "@(\"nolint(dscanner.x)\") int x;\n",
        ),
        (
            "elvis_suppression",
            "a.erl",
            "-elvis([{elvis_style, x, disable}]).\n",
        ),
        (
            "erlc_suppression",
            "a.erl",
            "-compile(nowarn_unused_vars).\n",
        ),
        ("eslint_suppression", "a.vue", "<!-- eslint-disable -->\n"),
        ("fortitude_suppression", "a.f90", "! allow(C001)\n"),
        ("fsc_suppression", "a.fs", "#nowarn \"40\"\n"),
        ("fsharplint_suppression", "a.fs", "// fsharplint:disable\n"),
        (
            "graphql_eslint_suppression",
            "a.graphql",
            "# eslint-disable-next-line\n",
        ),
        (
            "nvcc_syntax_suppression",
            "a.cuh",
            "#pragma nv_diag_suppress 1\n",
        ),
        (
            "ocaml_suppression",
            "a.ml",
            "let f () = () [@@warning \"-32\"]\n",
        ),
        ("qmllint_suppression", "a.qml", "// qmllint disable\n"),
        ("regal_suppression", "a.rego", "# regal ignore:x\n"),
        (
            "rubocop_suppression",
            "a.rake",
            "x = 1 # rubocop:disable Lint\n",
        ),
        (
            "stylelint_suppression",
            "a.less",
            "/* stylelint-disable */\n",
        ),
        (
            "tombi_suppression",
            "a.toml",
            "# tombi: lint.disabled = true\n",
        ),
        (
            "trivy_config_suppression",
            "Dockerfile",
            "# trivy:ignore:DS002\n",
        ),
    ];

    #[test]
    fn the_marker_of_every_tool_is_a_finding() {
        for (rule, file, source) in SAMPLES {
            let rules: Vec<String> = found(file, source).into_iter().map(|hit| hit.0).collect();
            assert_eq!(rules, [*rule], "{file}: {source}");
        }
        let sampled: BTreeSet<&str> = SAMPLES.iter().map(|sample| sample.0).collect();
        let guarded: BTreeSet<&str> = MARKERS
            .iter()
            .filter(|markers| markers.forms.iter().any(|form| !form.unparsed.is_empty()))
            .map(|markers| markers.rule)
            .collect();
        assert_eq!(sampled, guarded);
    }

    #[test]
    fn a_marker_is_found_where_it_starts() {
        assert_eq!(
            found("dir/a.rego", "x := 1\ny := \"a\" # regal ignore:x\n"),
            [("regal_suppression".to_owned(), 2, 12)]
        );
        assert_eq!(
            found("dir\\a.erl", "  -elvis([]).\n"),
            [("elvis_suppression".to_owned(), 1, 3)]
        );
    }

    #[test]
    fn a_quoted_marker_or_another_file_type_is_no_finding() {
        assert_eq!(found("a.rego", "x := \"# regal ignore:x\"\n"), []);
        assert_eq!(found("a.rego", "x := \"\\\" # regal ignore:x\"\n"), []);
        assert_eq!(found("a.rego", "x := `\"# regal ignore:x`\n"), []);
        assert_eq!(found("a.erl", "X = \"-elvis(\", Y = a.\n"), []);
        assert_eq!(found("a.txt", "# regal ignore:x\n"), []);
        assert_eq!(found("OLDBUILD", "# buildifier: disable=x\n"), []);
    }

    #[test]
    fn every_pattern_and_reason_compiles() {
        let forms: usize = MARKERS.iter().map(|markers| markers.forms.len()).sum();
        assert_eq!(FINDERS.len(), forms);
    }

    const RUFF: &str = "This ruff ignore gives no reason. Write: # noqa: <rule> <reason>";
    const RUFF_BRACKETS: &str =
        "This ruff ignore gives no reason. Write: # ruff: ignore[<rule>] <reason>";
    const TY: &str = "This ty ignore gives no reason. Write: # ty: ignore[<rule>] <reason>";
    const UNTOUCHED: &str = "the message of the rule";

    #[test]
    fn an_ignore_passes_when_it_gives_a_reason() {
        for (rule, comment, message) in [
            ("ruff", "# noqa: F401 the plugin loads it", None),
            ("ruff", "# NOQA:F401,E501 the plugin loads it", None),
            ("ruff", "# noqa : F401 F841 - \u{e5}rsag", None),
            ("ruff", "# flake8: noqa: F401 generated", None),
            ("ruff", "# ruff: file-ignore[F401, E501] generated", None),
            ("ruff", "# noqa: F401 one # noqa: E501 two", None),
            ("ruff", "# ty: ignore[x] one # noqa: E501 two", None),
            ("ruff", "# noqa: F401", Some(RUFF)),
            ("ruff", "# noqa: F401, E501", Some(RUFF)),
            ("ruff", "# noqa: F401 -- 123.", Some(RUFF)),
            ("ruff", "# noqa: the plugin loads it", Some(RUFF)),
            ("ruff", "# noqa: F401 # noqa: E501 two", Some(RUFF)),
            ("ruff", "# noqa: F401 # ty: ignore[x] one", Some(RUFF)),
            ("ruff", "# noqa: F401 # ty: ignore", Some(RUFF)),
            ("ruff", "# ruff: disable[F401]", Some(RUFF_BRACKETS)),
            (
                "ruff",
                "# ruff: ignore[F401 the plugin",
                Some(RUFF_BRACKETS),
            ),
            ("ruff", "# a user's own rule", Some(UNTOUCHED)),
            ("ty", "# ty: ignore[unresolved-import] made later", None),
            (
                "ty",
                "# type: ignore[ty:unresolved-import] made later",
                None,
            ),
            ("ty", "# ty: ignore[unresolved-import]", Some(TY)),
            ("ty", "# ty: ignore[a] made later # ty: ignore[b]", Some(TY)),
            (
                "rubocop",
                "# rubocop:disable Lint a reason",
                Some(UNTOUCHED),
            ),
            ("custom", "# noqa: F401 a reason", Some(UNTOUCHED)),
        ] {
            let source = format!("\u{e5} = 1  {comment}\nx = 2\n");
            let width = u64::try_from(comment.chars().count()).unwrap();
            for end in [
                None,
                Some(TextPosition {
                    column: 8 + width,
                    line: 1,
                }),
            ] {
                let mut entry = finding(
                    TOOL,
                    "dir/a.py",
                    format!("{rule}_suppression"),
                    UNTOUCHED.to_owned(),
                    ToolSeverity::Error,
                    TextPosition { column: 8, line: 1 },
                    ColumnEncoding::Scalars,
                );
                entry.finding.end = end;
                let left = without_reasoned(entry, &source).map(|entry| entry.finding.message);
                assert_eq!(left.as_deref(), message, "{rule}: {comment}: {end:?}");
            }
        }
    }

    #[test]
    fn only_a_pack_with_the_ban_bans_every_ignore() {
        for (pack, banned) in [
            ("", false),
            ("id: a\nmetadata:\n  ignores: banned\n", true),
            (
                "---\nid: a\n---\nid: b\nmetadata:\n  ignores: banned\n",
                true,
            ),
            ("id: a\nmessage: 'ignores: banned'\n", false),
            ("id: a\nmetadata:\n  ignores: allowed\n", false),
        ] {
            assert_eq!(bans_ignores(pack), Ok(banned), "{pack}");
        }
        assert!(matches!(
            bans_ignores("id: [a\n"),
            Err(ParseError::Shape { tool: TOOL, .. })
        ));
    }
}
