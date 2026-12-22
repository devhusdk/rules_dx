use super::*;
use crate::LcovError;

const HONORED: &[(&str, &str, &[u32])] = &[
    (
        "t.rs",
        "pub fn f() -> u32 {\n    // @_LINE - reason: fixture, issue: 1055.\n    1\n}",
        &[2],
    ),
    (
        "t.rs",
        "    // reason: explains the next line, issue: 1055.\n    // @_LINE\n    1",
        &[2],
    ),
    (
        "t.rs",
        "    // reason: thin shim.\n    // @_LINE - issue: 1055.\n    1",
        &[2],
    ),
    (
        "t.rs",
        "// @_LINE - reason: thin shim, issue: 1055, policy: docs/cli/commands/build-test-coverage.md",
        &[1],
    ),
    (
        "t.rs",
        "fn name(&self) -> &'static str { // @_LINE - reason: can't happen, issue: 1055.\nlet c = '\\u{2f}'; let d = '\\'';",
        &[1],
    ),
    (
        "t.rs",
        "let s = \"a\\\"b\";\n// @_LINE - reason: after strings, issue: 1055.\ncode();",
        &[2],
    ),
    (
        "t.rs",
        "let s = \"code with // @_LINE inside\"; // @_LINE - reason: real, issue: 1055.",
        &[1],
    ),
    (
        "t.py",
        "def f():\n    pass  # @_LINE - reason: fixture defensive line, issue: 1055.\n    return 1",
        &[2],
    ),
    (
        "t.py",
        "let c = '#'; # @_LINE - reason: after char, issue: 1055.",
        &[1],
    ),
    (
        "t.hs",
        "f = 1\ng = 2 -- @_LINE - reason: fixture, issue: 1055.\nh = \"--\"",
        &[2],
    ),
    (
        "t.erl",
        "f() ->\n    ok. % @_LINE - reason: fixture, issue: 1055.\n    done.",
        &[2],
    ),
    (
        "t.erl",
        "f() ->\n    ok. %% @_LINE - reason: fixture, issue: 1055.\n    done.",
        &[2],
    ),
    (
        "t.hrl",
        "f() ->\n    ok. % @_LINE - reason: fixture, issue: 1055.\n    done.",
        &[2],
    ),
    (
        "t.erl",
        "X = \"a % b\"; % @_LINE - reason: real, issue: 1055.",
        &[1],
    ),
    (
        "t.erl",
        "X = 'a%b'; % @_LINE - reason: real, issue: 1055.",
        &[1],
    ),
    (
        "t.erl",
        "X = $%; % @_LINE - reason: real, issue: 1055.",
        &[1],
    ),
    (
        "t.erl",
        "X = $\\%; % @_LINE - reason: real, issue: 1055.",
        &[1],
    ),
    (
        "t.erl",
        "X = $\"; % @_LINE - reason: real, issue: 1055.",
        &[1],
    ),
    (
        "t.rb",
        "x = 1  # @_LINE - reason: fixture, issue: 1055.\ny = 2",
        &[1],
    ),
    (
        "t.pm",
        "my $x = 1;  # @_LINE - reason: fixture, issue: 7324.\nmy $y = 2;",
        &[1],
    ),
    (
        "t.ps1",
        "$x = 1  # @_LINE - reason: fixture, issue: 7328.\n$y = 2",
        &[1],
    ),
    (
        "t.psm1",
        "$x = 1  # @_LINE - reason: fixture, issue: 7328.\n$y = 2",
        &[1],
    ),
    (
        "t.kts",
        "val x = 1 // @_LINE - reason: fixture, issue: 1055.\nval y = 2",
        &[1],
    ),
];

const INERT: &[(&str, &str)] = &[
    ("t.rs", "let s = \"code with // @_LINE inside\";\nreal();"),
    (
        "t.rs",
        "let s = r#\"code with // @_LINE inside\"#;\nreal();",
    ),
    (
        "t.rs",
        "let s = \"a\\\"b\";\nlet q = '\\'';\nlet c = '/';\ncode();",
    ),
    (
        "t.rs",
        "fn f() {\n    /* @_LINE - reason: block. */\n    1\n}",
    ),
    ("t.py", "s = \"code with # @_LINE inside\";\nreal();"),
    ("t.py", "// @_LINE - reason: wrong style."),
    ("t.erl", "X = \"% @_LINE inside\"."),
    ("t.erl", "// @_LINE - reason: wrong style."),
    ("t.bzl", "# @_LINE - reason: hash, issue: 1055."),
    ("t.pyi", "# @_LINE - reason: hash, issue: 1055."),
    ("t.md", "<!-- @_LINE - reason: html, issue: 1055. -->"),
];

fn source(text: &str) -> String {
    let marker = ["LCOV", "_EXCL"].concat();
    format!("{}\n", text.replace('@', &marker))
}

fn ignored_lines(path: &str, text: &str) -> Vec<u32> {
    let ignores =
        find_ignores(path, &source(text)).unwrap_or_else(|error| panic!("{path}: {text}: {error}"));
    assert!(ignores.ranges.is_empty(), "{path}: {text}");
    ignores.singles.into_keys().collect()
}

#[test]
fn a_line_marker_in_a_comment_ignores_its_own_line() {
    for &(path, text, lines) in HONORED {
        assert_eq!(ignored_lines(path, text), lines, "{path}: {text}");
    }
    for path in [
        "t.java", "t.kt", "t.scala", "t.cs", "t.fs", "t.fsi", "t.mjs", "t.cjs", "t.mts", "t.cts",
    ] {
        let text = "// @_LINE - reason: fixture, issue: 1055.";
        assert_eq!(ignored_lines(path, text), [1], "{path}");
    }
}

#[test]
fn a_marker_outside_a_line_comment_of_the_language_is_inert() {
    for &(path, text) in INERT {
        assert!(ignored_lines(path, text).is_empty(), "{path}: {text}");
    }
}

#[test]
fn the_reason_text_is_kept_without_the_issue() {
    for (path, text, line, reason) in [
        (
            "t.ml",
            "let f = 1\nlet g = 2 (* @_LINE - issue: 1055 - reason: fixture. *)\nlet h = \"(*\"",
            2,
            "fixture.",
        ),
        (
            "t.rs",
            "// @_LINE - issue: 1055 - reason: first policy: second.",
            1,
            "first policy: second.",
        ),
    ] {
        let ignores = find_ignores(path, &source(text)).unwrap();
        assert_eq!(
            ignores,
            Ignores {
                ranges: Vec::new(),
                singles: BTreeMap::from([(line, reason.to_owned())]),
            }
        );
    }
}

#[test]
fn a_range_ignores_its_interior_and_boundaries() {
    for (path, text) in [
        (
            "t.rs",
            "fn f() {\n    // @_START - reason: range opens, issue: 1055.\n    1\n    // @_STOP - reason: range closes, issue: 1055.\n}",
        ),
        (
            "t.py",
            "def f():\n    # @_START - reason: range opens, issue: 1055.\n    pass\n    # @_STOP - reason: range closes, issue: 1055.\nx = 1",
        ),
    ] {
        let ignores = find_ignores(path, &source(text)).unwrap();
        assert_eq!(ignores.ranges.len(), 1, "{path}");
        assert_eq!(
            [1, 2, 3, 4, 5].map(|line| is_ignored(&ignores, line)),
            [false, true, true, true, false],
            "{path}"
        );
    }
}

#[test]
fn a_directive_without_a_reason_fails_on_its_line() {
    for (path, text, lineno, directive) in [
        ("t.rs", "// @_LINE\nfn f() {}", 1, "LINE directive"),
        ("t.py", "# @_LINE\nx = 1", 1, "LINE directive"),
        ("t.erl", "% @_LINE\nx.", 1, "LINE directive"),
        (
            "t.rs",
            "fn f() {\n    // nothing here.\n    // @_LINE - oops, no reason key.\n}",
            3,
            "LINE directive",
        ),
        (
            "t.rs",
            "    // reason:   \n    // @_LINE\n    1",
            2,
            "LINE directive",
        ),
        (
            "t.rs",
            "    // reason: too far above.\n    // filler.\n    // @_LINE",
            3,
            "LINE directive",
        ),
        (
            "t.rs",
            "// @_START - reason: opens, issue: 1055.\ncode();\n// @_STOP",
            3,
            "STOP directive",
        ),
    ] {
        assert_eq!(
            find_ignores(path, &source(text)),
            Err(LcovError::MissingReason {
                path: path.to_owned(),
                lineno,
                directive: directive.to_owned(),
            }),
            "{text}"
        );
    }
}

#[test]
fn a_policy_without_a_reason_is_rejected() {
    for (text, lineno) in [
        (
            "// @_LINE - policy: docs/cli/commands/build-test-coverage.md",
            1,
        ),
        (
            "    // policy: docs/cli/commands/build-test-coverage.md\n    // @_LINE\n    1",
            2,
        ),
        ("    // policy:   \n    // @_LINE\n    1", 2),
    ] {
        assert_eq!(
            find_ignores("t.rs", &source(text)),
            Err(LcovError::BarePolicyWithoutReason {
                path: "t.rs".to_owned(),
                lineno,
                directive: "LINE directive".to_owned(),
            }),
            "{text}"
        );
    }
}

#[test]
fn a_reason_without_an_issue_number_is_rejected() {
    for text in [
        "// @_LINE - reason: specific but untracked.",
        "// @_LINE - reason: fixture, issue: no-digit.",
    ] {
        assert_eq!(
            find_ignores("t.rs", &source(text)),
            Err(LcovError::MissingIssue {
                path: "t.rs".to_owned(),
                lineno: 1,
                directive: "LINE directive".to_owned(),
            }),
            "{text}"
        );
    }
}

#[test]
fn an_unknown_directive_is_rejected() {
    for (path, text) in [
        ("t.py", "# @_RANGE - reason: typo."),
        ("t.rs", "// @_RANGE - reason: typo."),
        ("t.rs", "// @ - reason: bare."),
        ("t.rs", "// @_LINEX - reason: glued."),
        ("t.rs", "// @_LINES - reason: glued."),
        ("t.rs", "// @_LINE2 - reason: glued."),
        ("t.rs", "// @_LINE_ - reason: glued."),
        ("t.rs", "// @_STARTX - reason: glued."),
        ("t.rs", "// @_STOPPED - reason: glued."),
    ] {
        assert_eq!(
            find_ignores(path, &source(text)),
            Err(LcovError::UnrecognizedDirective {
                path: path.to_owned(),
                lineno: 1,
            }),
            "{text}"
        );
    }
}

#[test]
fn unbalanced_ranges_are_rejected() {
    let path = || "t.rs".to_owned();
    for (text, error) in [
        (
            "// @_STOP - reason: stray stop, issue: 1055.",
            LcovError::StopWithoutStart {
                path: path(),
                lineno: 1,
            },
        ),
        (
            "// @_START - reason: outer, issue: 1055.\n// @_START - reason: inner, issue: 1055.\n// @_STOP - reason: close, issue: 1055.\n// @_STOP - reason: close, issue: 1055.",
            LcovError::NestedStart {
                path: path(),
                lineno: 2,
            },
        ),
        (
            "fn f() {\n    // @_START - reason: never closed, issue: 1055.\n}",
            LcovError::UnclosedStart {
                path: path(),
                start: 2,
            },
        ),
    ] {
        assert_eq!(find_ignores("t.rs", &source(text)), Err(error), "{text}");
    }
}

#[test]
fn a_reason_up_to_the_character_limit_passes() {
    let suffix = ", issue: 1055";
    for letter in ["z", "\u{e9}"] {
        let reason = letter.repeat(MAX_REASON_LEN - suffix.len());
        let text = format!("// @_LINE - reason: {reason}{suffix}");
        assert_eq!(ignored_lines("t.rs", &text), [1], "{letter}");
    }
}

#[test]
fn a_longer_reason_reports_its_length_in_characters() {
    let suffix = ", issue: 1055";
    for (letter, len, directive, rest) in [
        ("x", MAX_REASON_LEN + 1, "LINE", ""),
        ("\u{e9}", MAX_REASON_LEN + 1, "LINE", ""),
        (
            "y",
            MAX_REASON_LEN + 40,
            "START",
            "\ncode();\n// @_STOP - reason: closes, issue: 1055.",
        ),
    ] {
        let reason = letter.repeat(len - suffix.len());
        let text = format!("// @_{directive} - reason: {reason}{suffix}{rest}");
        let error = find_ignores("t.rs", &source(&text)).unwrap_err();
        assert_eq!(
            error,
            LcovError::ReasonTooLong {
                path: "t.rs".to_owned(),
                lineno: 1,
                directive: format!("{directive} directive"),
                len,
                max: MAX_REASON_LEN,
            },
            "{letter}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "coverage ignore reason too long at t.rs:1: {directive} directive reason is {len} chars, max {MAX_REASON_LEN}"
            )
        );
    }
}
