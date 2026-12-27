use quality_finding::common::{FileFinding, finding};

pub use crate::suppression_guard_gen::MARKERS;
use crate::{ColumnEncoding, TextPosition, ToolSeverity};

const TOOL: &str = "ast_grep";

#[derive(Debug, Clone, Copy)]
pub struct Markers {
    pub message: &'static str,
    pub rule: &'static str,
    pub suffixes: &'static [&'static str],
    pub texts: &'static [&'static str],
}

#[must_use]
pub fn suppression_guard(file: &str, source: &str) -> Vec<FileFinding> {
    let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let mut findings = Vec::new();
    for markers in MARKERS.iter().filter(|markers| covers(markers, base)) {
        for (line, text) in (1..).zip(source.lines()) {
            let first = markers
                .texts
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

fn covers(markers: &Markers, base: &str) -> bool {
    markers.suffixes.iter().any(|suffix| {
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
        suppression_guard(file, source)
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
        let guarded: BTreeSet<&str> = MARKERS.iter().map(|markers| markers.rule).collect();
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
}
