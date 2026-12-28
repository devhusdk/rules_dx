use quality_finding::common::{FileFinding, ParseError, finding};
use regex::{Captures, Regex};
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
    pub unparsed: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
pub struct Markers {
    pub forms: &'static [Form],
    pub message: &'static str,
    pub rule: &'static str,
}

struct Comments {
    ends: &'static str,
    starts: &'static str,
    suffixes: &'static [&'static str],
}

const COMMENTS: &[Comments] = &[
    Comments {
        ends: "$",
        starts: "#([^0-9]|$)",
        suffixes: &[
            ".bash",
            ".bazel",
            ".bzl",
            ".containerfile",
            ".dockerfile",
            ".gql",
            ".graphql",
            ".py",
            ".pyi",
            ".sh",
            ".star",
            ".template",
            ".toml",
            ".yaml",
            ".yml",
            "BUILD",
            "Containerfile",
            "Dockerfile",
            "WORKSPACE",
        ],
    },
    Comments {
        ends: r"\*/",
        starts: r"//|/\*",
        suffixes: &[
            ".bicep",
            ".bicepparam",
            ".c",
            ".cc",
            ".cjs",
            ".cpp",
            ".cs",
            ".cts",
            ".cu",
            ".cuh",
            ".cxx",
            ".d",
            ".fs",
            ".fsx",
            ".h",
            ".hh",
            ".hpp",
            ".hxx",
            ".inl",
            ".ipp",
            ".java",
            ".js",
            ".jsx",
            ".m",
            ".mjs",
            ".mm",
            ".mts",
            ".pkl",
            ".sc",
            ".scala",
            ".swift",
            ".tcc",
            ".ts",
            ".tsx",
        ],
    },
    Comments {
        ends: r"\*/|\?>",
        starts: r"#([^0-9]|$)|//|/\*",
        suffixes: &[".nix", ".php", ".tf", ".tfvars"],
    },
    Comments {
        ends: r"\*/|-->|#\}|\}\}|\{%",
        starts: r"//|/\*|<!--",
        suffixes: &[
            ".astro", ".gohtml", ".hbs", ".htm", ".html", ".j2", ".jinja", ".jinja2", ".mdx",
            ".njk", ".svelte", ".tmpl", ".vue",
        ],
    },
    Comments {
        ends: r"\]\]",
        starts: "--",
        suffixes: &[".lua"],
    },
    Comments {
        ends: "$",
        starts: "!",
        suffixes: &[".f", ".f03", ".f08", ".f90", ".f95"],
    },
    Comments {
        ends: "$",
        starts: "%",
        suffixes: &[".cls", ".sty", ".tex"],
    },
];

struct Bounds {
    ends: Regex,
    starts: Regex,
    suffixes: &'static [&'static str],
}

static BOUNDS: LazyLock<Vec<Bounds>> = LazyLock::new(|| {
    COMMENTS
        .iter()
        .filter_map(|comments| {
            Some(Bounds {
                ends: Regex::new(comments.ends).ok()?,
                starts: Regex::new(comments.starts).ok()?,
                suffixes: comments.suffixes,
            })
        })
        .collect()
});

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
        let finders: Vec<&Finder> = FINDERS
            .iter()
            .filter(|finder| {
                finder.rule == markers.rule
                    && (banned || !finder.form.enforced)
                    && named(finder.form.unparsed, base)
            })
            .collect();
        for (line, text) in (1..).zip(source.lines()) {
            let first = finders
                .iter()
                .filter_map(|finder| position(text, finder))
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
    let base = base_name(&entry.file);
    let Some(bounds) = BOUNDS.iter().find(|bounds| named(bounds.suffixes, base)) else {
        return Some(entry);
    };
    let Some(text) = reported_text(source, &entry.finding) else {
        return Some(entry);
    };
    let known: Vec<&Finder> = FINDERS
        .iter()
        .filter(|finder| named(finder.form.parsed, base) || named(finder.form.unparsed, base))
        .collect();
    let mut reasoned = false;
    for finder in known
        .iter()
        .filter(|finder| finder.rule == rule && !finder.form.enforced)
    {
        for marker in finder.marker.captures_iter(text) {
            let Some(reason) = &finder.reason else {
                return Some(entry);
            };
            let marker_end = marker.get(0).map_or(0, |whole| whole.end());
            let end = known
                .iter()
                .filter_map(|next| next.marker.captures_at(text, marker_end))
                .filter_map(|next| marker_start(&next))
                .min()
                .unwrap_or(text.len());
            let after = text.get(marker_end..end).unwrap_or_default();
            if !gives_reason(reason, bounds, &marker, after) {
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

fn marker_start(found: &Captures<'_>) -> Option<usize> {
    found
        .name("marker")
        .or_else(|| found.get(0))
        .map(|marker| marker.start())
}

fn gives_reason(
    reason: &Regex,
    bounds: &Bounds,
    marker: &Captures<'_>,
    after_marker: &str,
) -> bool {
    let own = before(&bounds.ends, after_marker);
    let Some(found) = reason.captures(own) else {
        return false;
    };
    let words = marker
        .name("reason")
        .or_else(|| found.name("reason"))
        .map_or_else(
            || {
                let start = found.get(0).map_or(0, |whole| whole.end());
                before(&bounds.starts, own.get(start..).unwrap_or_default())
            },
            |words| words.as_str(),
        );
    words.chars().any(char::is_alphabetic)
}

fn before<'text>(sign: &Regex, text: &'text str) -> &'text str {
    sign.find(text)
        .and_then(|found| text.get(..found.start()))
        .unwrap_or(text)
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

fn position(line: &str, finder: &Finder) -> Option<usize> {
    if finder.form.pattern.starts_with('^') {
        let code = line.trim_start();
        return finder
            .marker
            .captures(code)
            .and_then(|found| marker_start(&found))
            .map(|start| line.len() - code.len() + start);
    }
    finder
        .marker
        .captures_iter(line)
        .filter_map(|found| marker_start(&found))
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
        ("pkl_lsp_suppression", "a.pkl", "// noinspection X\n"),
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
        assert_eq!(found("a.pkl", "a = \"// noinspection X\"\n"), []);
        assert_eq!(found("a.txt", "# regal ignore:x\n"), []);
        assert_eq!(found("OLDBUILD", "# buildifier: disable=x\n"), []);
    }

    #[test]
    fn a_comment_that_the_tool_does_not_read_is_no_finding() {
        for (file, line) in [
            ("a.tex", "% run chktex before you commit"),
            ("a.tex", "a -- b \\% chktex 8"),
        ] {
            for banned in [false, true] {
                assert_eq!(suppression_guard(file, line, banned), [], "{line}");
            }
        }
    }

    #[test]
    fn a_marker_after_other_text_is_found_where_it_starts() {
        for (file, line, column) in [
            ("a.tex", "  \"50\\% off\" a -- b % chktex 8", 21),
            ("a.pkl", "a = \"http://x\" // noinspection X", 16),
            ("a.star", "x = 1 # why buildifier: disable=x", 13),
        ] {
            let columns: Vec<u64> = found(file, line).into_iter().map(|hit| hit.2).collect();
            assert_eq!(columns, [column], "{line}");
        }
    }

    #[test]
    fn every_pattern_and_reason_compiles() {
        let forms: usize = MARKERS.iter().map(|markers| markers.forms.len()).sum();
        assert_eq!(FINDERS.len(), forms);
        assert_eq!(BOUNDS.len(), COMMENTS.len());
    }

    #[test]
    fn every_file_type_that_takes_a_reason_has_its_comment_signs() {
        for suffix in MARKERS
            .iter()
            .flat_map(|markers| markers.forms)
            .filter(|form| !form.reason.is_empty())
            .flat_map(|form| form.parsed.iter().chain(form.unparsed))
        {
            let signs = COMMENTS
                .iter()
                .filter(|comments| comments.suffixes.contains(suffix))
                .count();
            assert_eq!(signs, 1, "{suffix}");
        }
    }

    const RUFF: &str = "This ruff ignore needs a rule and a reason. Write: # noqa: <rule> <reason>";
    const RUFF_DISABLE: &str =
        "This ruff ignore needs a rule and a reason. Write: # ruff: disable[<rule>] <reason>";
    const RUFF_FILE: &str =
        "This ruff ignore needs a rule and a reason. Write: # ruff: file-ignore[<rule>] <reason>";
    const RUFF_FILE_CODES: &str =
        "This ruff ignore needs a rule and a reason. Write: # ruff: noqa: <rule> <reason>";
    const RUFF_BRACKETS: &str =
        "This ruff ignore needs a rule and a reason. Write: # ruff: ignore[<rule>] <reason>";
    const TY: &str =
        "This ty ignore needs a rule and a reason. Write: # ty: ignore[<rule>] <reason>";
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
            ("ruff", "# noqa: F401  # type: ignore[x]", Some(RUFF)),
            ("ruff", "# noqa: E702  # pragma: no cover", Some(RUFF)),
            ("ruff", "# noqa: E702 two # pragma: no cover", None),
            ("ruff", "# ruff: disable[F401]", Some(RUFF_DISABLE)),
            ("ruff", "# ruff: file-ignore[F401]", Some(RUFF_FILE)),
            ("ruff", "# ruff: noqa: F401", Some(RUFF_FILE_CODES)),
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

    fn judged(file: &str, tool: &str, comment: &str) -> Option<FileFinding> {
        let entry = finding(
            TOOL,
            file,
            format!("{tool}_suppression"),
            UNTOUCHED.to_owned(),
            ToolSeverity::Error,
            TextPosition { column: 1, line: 1 },
            ColumnEncoding::Utf8,
        );
        without_reasoned(entry, comment)
    }

    #[test]
    fn a_reason_stands_where_the_tool_reads_past_it() {
        for (file, tool, comment) in [
            ("a.bash", "shellcheck", "#shellcheck\tdisable=SC1 # why"),
            (
                "a.sh",
                "shellcheck",
                "# shellcheck shell=sh disable=SC1 # why",
            ),
            ("a.tf", "tflint", "// tflint-ignore: a, b // why"),
            ("a.tf", "tflint", "/* tflint-ignore: a # why */"),
            ("a.toml", "tombi", "#:tombi \"lint\".disabled = true # why"),
            ("a.toml", "tombi", "# tombi: lint.rules.x = \"a#b\" # why"),
            ("a.bicep", "bicep", "#disable-next-line a b // why"),
            (
                "a.html",
                "djlint",
                "{# djlint:off H006, H013 the 3 images #}",
            ),
            (
                "a.html",
                "djlint",
                "<!-- djlint:off H006 HTML5 sets it, see #123 -->",
            ),
            (
                "a.d",
                "dscanner",
                "@(\"nolint(a)\", \"the API (x) needs it\") int x;",
            ),
            ("a.d", "dscanner", "@nolint(\"a\", \"b\") // why"),
            ("a.lua", "luals", "--[=[ @diagnostic disable: a why ]=]"),
            (
                "A.java",
                "spotbugs",
                "@SuppressFBWarnings(justification = \"why\", value = \"A\")",
            ),
            (
                "A.java",
                "spotbugs",
                "@SuppressFBWarnings(value = \"A\", justification = Reasons.WHY)",
            ),
            ("a.f90", "fortitude", "!! allow( C001 ) why"),
            ("a.tex", "chktex", "% ChkTeX 8 why"),
            ("a.tex", "chktex", "% chktex 8 chktex 15 why"),
            ("a.yml", "zizmor", "# zizmor: ignore[a,b] why"),
            ("a.nix", "deadnix", "/* deadnix: skip why */"),
            ("a.lua", "selene", "--[[ selene : allow (a) why ]]"),
            ("a.lua", "luals", "---@diagnostic disable-line: a, b why"),
            (
                "a.swift",
                "swiftlint",
                "// swiftlint: disable:this a b - why",
            ),
            (
                "a.swift",
                "swiftc",
                "@diagnose(A, as: ignored, reason: \"why\")",
            ),
            ("a.js", "eslint", "/* eslint-disable a -- why */ f(a -- b);"),
            ("a.vue", "eslint", "<!-- eslint-disable a --- why -->"),
            ("a.gql", "graphql_eslint", "# eslint-disable-line a -- why"),
            ("A.java", "pmd", "// NOPMD why"),
            (
                "A.java",
                "spotbugs",
                "@SuppressFBWarnings(value = \"A\", justification=\"why\")",
            ),
            ("a.php", "phpcs", "# phpcs:Ignore A.B --why"),
            ("a.php", "phpcs", "// phpcs:ignoreFile -- why"),
            (
                "a.bzl",
                "buildifier",
                "# why buildifier: disable=print, a-b",
            ),
            (
                "a.bzl",
                "buildifier",
                "# #123 loads it buildozer: disable=print",
            ),
            (
                "a.tex",
                "chktex",
                "He said \"50\\% off\" a -- b % chktex 8 why",
            ),
            ("a.php", "phpcs", "// phpcs:ignoreFile  -- why"),
            ("a.php", "phpcs", "// phpcs:ignore A.B -- #123 tracks it"),
            ("a.f90", "fortitude", "! allow(C001) needed by X!"),
            (
                "a.cs",
                "roslyn",
                "SuppressMessage(\"\", \"A\", Justification = @\"why it is\")",
            ),
            (
                "a.cs",
                "roslyn",
                "SuppressMessage(\"\", \"A\", Justification = \"\"\"why\"\"\")",
            ),
            (
                "a.cs",
                "roslyn",
                "SuppressMessage(\"\", \"A\", Justification = Reasons.Null)",
            ),
            (
                "A.java",
                "spotbugs",
                "@SuppressFBWarnings(justification = \"why\", matchType = M.X, value = \"A\")",
            ),
            ("a.py", "ruff", "# noqa: E501 #123 tracks it"),
            (
                "a.toml",
                "tombi",
                "# tombi: 'lint'.rules.key-empty.disabled = true # why",
            ),
            (
                "a.sh",
                "shellcheck",
                "# shellcheck source=a#b disable=SC2086 # why",
            ),
            (
                "a.sh",
                "shellcheck",
                "# shellcheck disable=SC1,SC2 source=a#b # why",
            ),
            (
                "a.swift",
                "swiftlint",
                "// swiftlint:disable al a all_x allow - why",
            ),
            ("a.tf", "tflint", "# tflint-ignore: all_rules # why"),
            ("a.swift", "swiftlint", "// swiftlint:disable a - why"),
            ("a.scala", "scalafix", "// scalafix:ok A, B; why"),
            (
                "a.d",
                "dscanner",
                "@( \"nolint(a)\", `nolint(b)`, \"why\") int x;",
            ),
            ("a.pkl", "pkl_lsp", "//noinspection A,B why"),
            (
                "a.c",
                "clang_syntax",
                "# pragma GCC diagnostic ignored \"-Wa\" /* why */",
            ),
            ("a.cc", "clang_tidy", "f(); // NOLINT(a, b): why"),
            ("a.cu", "nvcc_syntax", "#pragma nv_diag_suppress 1 // why"),
            ("a.cs", "csc", "#pragma warning disable A, B // why"),
            ("a.fs", "fsc", "#nowarn \"40\" // why"),
            (
                "a.cs",
                "roslyn",
                "SuppressMessage(\"\", \"A\", Justification=\"why\")",
            ),
        ] {
            assert_eq!(judged(file, tool, comment), None, "{comment}");
        }
    }

    #[test]
    fn words_that_are_no_reason_leave_the_finding() {
        for (file, tool, comment) in [
            ("a.sh", "shellcheck", "# shellcheck disable=SC1 why"),
            ("a.sh", "shellcheck", "# shellcheck disable=SC1 # 1 # why"),
            ("a.tf", "tflint", "# tflint-ignore: a why"),
            ("a.toml", "tombi", "# tombi: lint.x = \"a#b\""),
            ("a.bicep", "bicep", "#disable-next-line a why"),
            ("a.html", "djlint", "<!-- djlint:off H006 --> <p>words</p>"),
            ("a.html", "djlint", "<!-- djlint:off H006 not H013 -->"),
            ("a.html", "djlint", "<!-- djlint:off why -->"),
            ("a.f90", "fortitude", "x = 1 ! allow(C001) ! why"),
            ("a.f90", "fortitude", "! allow(C001) why (C003)"),
            ("a.bicep", "trivy_config", "// trivy:ignore:A why"),
            ("a.tf", "trivy_config", "# trivy:ignore:* why"),
            ("a.tf", "trivy_config", "# tfsec:ignore:* why"),
            ("a.d", "dscanner", "@nolint(\"a\") int x;"),
            ("a.html", "djlint", "<!-- djlint:off H006 not xH013 -->"),
            ("a.cc", "clang_tidy", "/* NOLINT(a,\n b): why */"),
            ("a.cc", "clang_tidy", "// NOLINT_x(a): why"),
            (
                "A.java",
                "spotbugs",
                "@SuppressFBWarnings(justification = \"\", value = \"A\")",
            ),
            ("a.tex", "chktex", "% chktex 8 why chktex 15"),
            ("a.nix", "deadnix", "/* deadnix: skip */ a = b;"),
            ("a.lua", "selene", "-- selene: allow(a) -- why"),
            ("a.lua", "luals", "---@diagnostic disable-next-line: a, b"),
            ("a.swift", "swiftlint", "// swiftlint:disable:next a why"),
            ("a.swift", "swiftc", "@diagnose(A, as: ignored)"),
            ("a.js", "eslint", "/* eslint-disable a */ f(a -- b);"),
            ("a.js", "eslint", "// eslint-disable-line a - why"),
            ("a.js", "eslint", "// eslint-disable-line a -- // why"),
            ("a.vue", "eslint", "<!-- eslint-disable --> <p>a -- b</p>"),
            ("A.java", "pmd", "// NOPMD // why"),
            ("A.java", "spotbugs", "@SuppressFBWarnings(\"A\")"),
            (
                "A.java",
                "spotbugs",
                "@SuppressFBWarnings(value = \"A\", justification = \"\")",
            ),
            ("a.php", "phpcs", "// phpcs:ignore A.B - why"),
            ("a.scala", "scalafix", "// scalafix:ok A why"),
            ("a.d", "dscanner", "@(\"nolint(a)\", \"nolint(b)\") int x;"),
            ("a.d", "dscanner", "@(\"nolint(a)\") int x = f(1, \"why\");"),
            ("a.pkl", "pkl_lsp", "// noinspection A,B"),
            (
                "a.c",
                "clang_syntax",
                "#pragma GCC diagnostic ignored \"-Wa\"",
            ),
            ("a.cc", "clang_tidy", "// NOLINT (some-check)"),
            ("a.cc", "clang_tidy", "// NOLINT (some-check): why"),
            ("a.cc", "clang_tidy", "// NOLINT: why"),
            ("a.cc", "clang_tidy", "// NOLINTNEXTLINE(): why"),
            ("a.js", "eslint", "// eslint-disable-next-line -- why"),
            ("a.js", "eslint", "/* eslint-disable -- why -- so */"),
            ("a.gql", "graphql_eslint", "# eslint-disable -- why"),
            ("a.php", "phpcs", "// phpcs:ignore -- why"),
            ("a.php", "phpcs", "// phpcs:disable -- why"),
            ("a.scala", "scalafix", "// scalafix:ok; why"),
            ("a.toml", "tombi", "# tombi: lint.disabled = true # why"),
            ("a.swift", "swiftlint", "// swiftlint:disable a"),
            (
                "A.java",
                "spotbugs",
                "@SuppressFBWarnings(justification = \"why\")",
            ),
            ("a.cs", "csc", "#pragma warning disable // why"),
            ("a.cc", "clang_tidy", "// NOLINTBEGIN(some-check)"),
            ("a.cs", "csc", "#pragma warning disable CS0168"),
            ("a.bzl", "buildifier", "# buildifier: disable=a"),
            ("a.bzl", "buildifier", "# buildifier: disable=print load"),
            (
                "a.bzl",
                "buildifier",
                "# buildifier: disable=print the load is needed",
            ),
            (
                "a.bzl",
                "buildifier",
                "# why buildifier: disable=print the loads",
            ),
            (
                "a.bzl",
                "buildifier",
                "# why buildifier: disable=print # load",
            ),
            ("a.bzl", "buildifier", "# why buildifier: disable"),
            (
                "a.bzl",
                "buildifier",
                "# buildifier: disable=a # why buildifier: disable=b",
            ),
            ("a.tex", "chktex", "\"50\\% off\" a -- b % chktex 8"),
            ("a.php", "phpcs", "// phpcs:ignoreFile  --"),
            ("a.f90", "fortitude", "! allow(C001) 1 ! why"),
            (
                "a.cs",
                "roslyn",
                "SuppressMessage(\"\", \"A\", Justification = null)",
            ),
            (
                "a.cs",
                "roslyn",
                "SuppressMessage(\"\", \"A\", Justification = \"\", Scope = \"why\")",
            ),
            (
                "A.java",
                "spotbugs",
                "@SuppressFBWarnings(justification = \"why\", matchType = M.X)",
            ),
            ("a.py", "ruff", "# noqa: E501 #123"),
            ("a.py", "ruff", "# noqa: E501 #123 # why"),
            ("a.sh", "shellcheck", "# shellcheck disable=SC1 source=a#b"),
            ("a.sh", "shellcheck", "# shellcheck disable=all # why"),
            ("a.sh", "shellcheck", "# shellcheck disable=SC1,all # why"),
            ("a.swift", "swiftlint", "// swiftlint:disable all - legacy"),
            (
                "a.swift",
                "swiftlint",
                "// swiftlint:disable:next a all - legacy",
            ),
            (
                "a.swift",
                "swiftlint",
                "// swiftlint:disable a -- all - legacy",
            ),
            ("a.swift", "swiftlint", "// swiftlint:disable - legacy"),
            ("a.tf", "tflint", "# tflint-ignore: all # why"),
            ("a.tf", "tflint", "# tflint-ignore-file: a, all # why"),
            ("a.bzl", "buildifier", "# buildifier: disable=a, load"),
            ("a.bzl", "buildifier", "# buildifier: disable=a no-effect"),
        ] {
            assert!(judged(file, tool, comment).is_some(), "{comment}");
        }
    }

    #[test]
    fn a_spelling_that_the_tool_takes_is_a_finding() {
        for (file, line) in [
            ("a.star", "# Buildifier: Disable=x"),
            ("a.html", "{# djlint: off #}"),
            ("a.html", "<!-- DJLINT:OFF -->"),
            ("a.pkl", "// see noinspection X"),
            ("a.d", "@nolint(\"x\") int x;"),
            ("a.m", "int x; // NOLINT_x"),
            ("a.f90", "x = 1 !allow(C001)"),
            ("a.f90", "!! allow(C001)"),
            ("a.tex", "% ChkTeX 8"),
            ("a.tex", "% why chktex 8"),
            ("a.tex", "He said \"50\\% off\" a -- b % chktex 8"),
            ("a.tex", "a `` -- b % see \"x chktex\t8"),
            ("a.toml", "# tombi: 'lint'.rules.key-empty.disabled = true"),
            ("a.toml", "#:tombi 'lint'.disabled = true"),
            ("a.pkl", "a = \"http://x\" // noinspection X"),
            ("a.toml", "#tombi:lint.disabled = true"),
            ("a.toml", "#:tombi \"lint\".disabled = true"),
            ("a.mm", "#pragma  GCC\tdiagnostic ignored \"-Wx\""),
            ("a.d", "@( `nolint(dscanner.x)`) int x;"),
        ] {
            for banned in [false, true] {
                assert_eq!(suppression_guard(file, line, banned).len(), 1, "{line}");
            }
        }
    }

    #[test]
    fn the_end_of_an_ignored_range_is_no_finding() {
        assert_eq!(found("a.m", "// NOLINTEND(some-check)\n"), []);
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
