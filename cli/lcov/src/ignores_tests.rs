use super::*;
use crate::LcovError;

fn marker(kind: &str) -> String {
    ["LCOV", "_EXCL", kind].concat()
}

fn file_lines(lines: &[String]) -> String {
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

#[test]
fn single_line_ignore_needs_same_line_reason() {
    let source = file_lines(&[
        "pub fn f() -> u32 {".to_owned(),
        format!("    // {} - reason: fixture, issue: 1055.", marker("_LINE")),
        "    1".to_owned(),
        "}".to_owned(),
    ]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert_eq!(ignores.singles.len(), 1);
    assert!(ignores.singles.contains_key(&2));
    assert!(is_ignored(&ignores, 2));
    assert!(!is_ignored(&ignores, 1));
    assert!(!is_ignored(&ignores, 3));
}

#[test]
fn single_line_ignore_accepts_previous_line_reason() {
    let source = file_lines(&[
        "    // reason: fixture explains the next line, issue: 1055.".to_owned(),
        format!("    // {}", marker("_LINE")),
        "    1".to_owned(),
    ]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert!(ignores.singles.contains_key(&2));
}

#[test]
fn single_line_ignore_accepts_marker_at_end_of_line() {
    let source = file_lines(&[
        "    // reason: fixture, issue: 1055.".to_owned(),
        format!("    // {}", marker("_LINE")),
        "    1".to_owned(),
    ]);
    assert!(
        find_ignores("t.rs", &source)
            .unwrap()
            .singles
            .contains_key(&2)
    );
}

#[test]
fn missing_reason_fails_on_first_line() {
    let source = file_lines(&[format!("// {}", marker("_LINE")), "fn f() {}".to_owned()]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::MissingReason {
            path: "t.rs".to_owned(),
            lineno: 1,
            directive: "LINE directive".to_owned(),
        }
    );
}

#[test]
fn missing_reason_fails_with_unrelated_previous_line() {
    let source = file_lines(&[
        "fn f() {".to_owned(),
        "    // nothing here.".to_owned(),
        format!("    // {} - oops, no reason key.", marker("_LINE")),
        "}".to_owned(),
    ]);
    assert_eq!(
        find_ignores("t.rs", &source),
        Err(LcovError::MissingReason {
            path: "t.rs".to_owned(),
            lineno: 3,
            directive: "LINE directive".to_owned(),
        })
    );
}

#[test]
fn empty_reason_fails() {
    let source = file_lines(&[
        "    // reason:   ".to_owned(),
        format!("    // {}", marker("_LINE")),
        "    1".to_owned(),
    ]);
    assert_eq!(
        find_ignores("t.rs", &source),
        Err(LcovError::MissingReason {
            path: "t.rs".to_owned(),
            lineno: 2,
            directive: "LINE directive".to_owned(),
        })
    );
}

#[test]
fn distant_reason_fails() {
    let source = file_lines(&[
        "    // reason: too far above.".to_owned(),
        "    // filler.".to_owned(),
        format!("    // {}", marker("_LINE")),
    ]);
    assert_eq!(
        find_ignores("t.rs", &source),
        Err(LcovError::MissingReason {
            path: "t.rs".to_owned(),
            lineno: 3,
            directive: "LINE directive".to_owned(),
        })
    );
}

#[test]
fn range_excludes_interior_and_boundaries() {
    let source = file_lines(&[
        "fn f() {".to_owned(),
        format!(
            "    // {} - reason: range opens, issue: 1055.",
            marker("_START")
        ),
        "    1".to_owned(),
        format!(
            "    // {} - reason: range closes, issue: 1055.",
            marker("_STOP")
        ),
        "}".to_owned(),
    ]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert_eq!(ignores.ranges.len(), 1);
    assert!(is_ignored(&ignores, 2));
    assert!(is_ignored(&ignores, 3));
    assert!(is_ignored(&ignores, 4));
    assert!(!is_ignored(&ignores, 1));
    assert!(!is_ignored(&ignores, 5));
}

#[test]
fn stop_without_reason_fails() {
    let source = file_lines(&[
        format!("// {} - reason: opens, issue: 1055.", marker("_START")),
        "code();".to_owned(),
        format!("// {}", marker("_STOP")),
    ]);
    assert_eq!(
        find_ignores("t.rs", &source),
        Err(LcovError::MissingReason {
            path: "t.rs".to_owned(),
            lineno: 3,
            directive: "STOP directive".to_owned(),
        })
    );
}

#[test]
fn stop_without_start_fails() {
    let source = file_lines(&[format!(
        "// {} - reason: stray stop, issue: 1055.",
        marker("_STOP")
    )]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::StopWithoutStart {
            path: "t.rs".to_owned(),
            lineno: 1,
        }
    );
}

#[test]
fn nested_start_fails() {
    let source = file_lines(&[
        format!("// {} - reason: outer, issue: 1055.", marker("_START")),
        format!("// {} - reason: inner, issue: 1055.", marker("_START")),
        format!("// {} - reason: close, issue: 1055.", marker("_STOP")),
        format!("// {} - reason: close, issue: 1055.", marker("_STOP")),
    ]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::NestedStart {
            path: "t.rs".to_owned(),
            lineno: 2,
        }
    );
}

#[test]
fn unclosed_start_fails() {
    let source = file_lines(&[
        "fn f() {".to_owned(),
        format!(
            "    // {} - reason: never closed, issue: 1055.",
            marker("_START")
        ),
        "}".to_owned(),
    ]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::UnclosedStart {
            path: "t.rs".to_owned(),
            start: 2,
        }
    );
}

#[test]
fn unrecognized_suffix_fails() {
    let source = file_lines(&[format!("// {} - reason: typo.", marker("_RANGE"))]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::UnrecognizedDirective {
            path: "t.rs".to_owned(),
            lineno: 1,
        }
    );
}

#[test]
fn bare_prefix_fails() {
    let source = file_lines(&[format!("// {} - reason: bare.", marker(""))]);
    assert_eq!(
        find_ignores("t.rs", &source),
        Err(LcovError::UnrecognizedDirective {
            path: "t.rs".to_owned(),
            lineno: 1,
        })
    );
}

#[test]
fn word_boundary_suffix_fails() {
    let source = file_lines(&[format!("// {}X - reason: glued.", marker("_LINE"))]);
    assert_eq!(
        find_ignores("t.rs", &source),
        Err(LcovError::UnrecognizedDirective {
            path: "t.rs".to_owned(),
            lineno: 1,
        })
    );
}

#[test]
fn markers_inside_string_literals_are_ignored() {
    let tricky = format!("let s = \"code with // {} inside\";", marker("_LINE"));
    let source = file_lines(&[tricky, "real();".to_owned()]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert!(ignores.singles.is_empty());
    assert_eq!(ignores.ranges, Vec::<(u32, u32, String)>::new());
}

#[test]
fn lexer_survives_escapes_and_char_literals() {
    let source = file_lines(&[
        "let s = \"a\\\"b\";".to_owned(),
        "let q = '\\'';".to_owned(),
        "let c = '/';".to_owned(),
        "code();".to_owned(),
    ]);
    assert!(find_ignores("t.rs", &source).unwrap().singles.is_empty());
}

#[test]
fn marker_after_a_rust_lifetime_is_recognized() {
    let source = file_lines(&[
        format!(
            "fn name(&self) -> &'static str {{ // {} - reason: can't happen, issue: 1055.",
            marker("_LINE")
        ),
        "let c = '\\u{2f}'; let d = '\\'';".to_owned(),
    ]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert_eq!(ignores.singles.keys().copied().collect::<Vec<_>>(), [1]);
}

#[test]
fn marker_after_string_state_is_recognized() {
    let source = file_lines(&[
        "let s = \"a\\\"b\";".to_owned(),
        format!(
            "// {} - reason: after strings, issue: 1055.",
            marker("_LINE")
        ),
        "code();".to_owned(),
    ]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert!(ignores.singles.contains_key(&2));
}

#[test]
fn hash_comment_markers_are_honored_for_python() {
    let source = file_lines(&[
        "def f():".to_owned(),
        format!(
            "    pass  # {} - reason: fixture defensive line, issue: 1055.",
            marker("_LINE")
        ),
        "    return 1".to_owned(),
    ]);
    let ignores = find_ignores("t.py", &source).unwrap();
    assert!(ignores.singles.contains_key(&2));
    assert!(!is_ignored(&ignores, 3));
}

#[test]
fn hash_markers_inside_python_strings_are_ignored() {
    let tricky = format!("s = \"code with # {} inside\";", marker("_LINE"));
    let source = file_lines(&[tricky, "real();".to_owned()]);
    let ignores = find_ignores("t.py", &source).unwrap();
    assert!(ignores.singles.is_empty());
    assert_eq!(ignores.ranges, Vec::<(u32, u32, String)>::new());
}

#[test]
fn slash_markers_are_not_honored_for_python() {
    let source = file_lines(&[format!("// {} - reason: wrong style.", marker("_LINE"))]);
    let ignores = find_ignores("t.py", &source).unwrap();
    assert!(ignores.singles.is_empty());
    assert_eq!(ignores.ranges, Vec::<(u32, u32, String)>::new());
}

#[test]
fn hash_marker_without_reason_fails_for_python() {
    let source = file_lines(&[format!("# {}", marker("_LINE")), "x = 1".to_owned()]);
    let err = find_ignores("t.py", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::MissingReason {
            path: "t.py".to_owned(),
            lineno: 1,
            directive: "LINE directive".to_owned(),
        }
    );
}

#[test]
fn hash_malformed_directive_fails_for_python() {
    let source = file_lines(&[format!("# {} - reason: typo.", marker("_RANGE"))]);
    let err = find_ignores("t.py", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::UnrecognizedDirective {
            path: "t.py".to_owned(),
            lineno: 1,
        }
    );
}

#[test]
fn hash_range_excludes_boundaries_for_python() {
    let source = file_lines(&[
        "def f():".to_owned(),
        format!(
            "    # {} - reason: range opens, issue: 1055.",
            marker("_START")
        ),
        "    pass".to_owned(),
        format!(
            "    # {} - reason: range closes, issue: 1055.",
            marker("_STOP")
        ),
    ]);
    let ignores = find_ignores("t.py", &source).unwrap();
    assert_eq!(ignores.ranges.len(), 1);
    assert!(is_ignored(&ignores, 2));
    assert!(is_ignored(&ignores, 3));
    assert!(is_ignored(&ignores, 4));
    assert!(!is_ignored(&ignores, 1));
}

#[test]
fn dash_comment_markers_are_honored_for_haskell() {
    let source = file_lines(&[
        "f = 1".to_owned(),
        format!(
            "g = 2 -- {} - reason: fixture, issue: 1055.",
            marker("_LINE")
        ),
        "h = \"--\"".to_owned(),
    ]);
    let ignores = find_ignores("t.hs", &source).unwrap();
    assert!(ignores.singles.contains_key(&2));
    assert!(!is_ignored(&ignores, 3));
}

#[test]
fn paren_comment_markers_are_honored_for_ocaml() {
    let source = file_lines(&[
        "let f = 1".to_owned(),
        format!(
            "let g = 2 (* {} - issue: 1055 - reason: fixture. *)",
            marker("_LINE")
        ),
        "let h = \"(*\"".to_owned(),
    ]);
    let ignores = find_ignores("t.ml", &source).unwrap();
    assert_eq!(ignores.singles[&2], "fixture.".to_owned());
    assert!(!is_ignored(&ignores, 3));
}

#[test]
fn percent_comment_markers_are_honored_for_erlang() {
    for (path, prefix) in [("t.erl", "%"), ("t.erl", "%%"), ("t.hrl", "%")] {
        let source = file_lines(&[
            "f() ->".to_owned(),
            format!(
                "    ok. {prefix} {} - reason: fixture, issue: 1055.",
                marker("_LINE")
            ),
            "    done.".to_owned(),
        ]);
        let ignores = find_ignores(path, &source).unwrap();
        assert!(ignores.singles.contains_key(&2), "{path} {prefix}");
        assert!(!is_ignored(&ignores, 3));
    }
}

#[test]
fn percent_markers_inside_erlang_strings_atoms_and_char_literals_are_ignored() {
    let tail = format!("% {} - reason: real, issue: 1055.", marker("_LINE"));
    for head in [
        "X = \"a % b\"; ",
        "X = 'a%b'; ",
        "X = $%; ",
        "X = $\\%; ",
        "X = $\"; ",
    ] {
        let source = file_lines(&[format!("{head}{tail}")]);
        let ignores = find_ignores("t.erl", &source).unwrap();
        assert!(ignores.singles.contains_key(&1), "{head}");
    }
    let hidden = format!("X = \"% {} inside\".", marker("_LINE"));
    let source = file_lines(&[hidden]);
    assert!(find_ignores("t.erl", &source).unwrap().singles.is_empty());
}

#[test]
fn percent_marker_without_reason_fails_for_erlang() {
    let source = file_lines(&[format!("% {}", marker("_LINE")), "x.".to_owned()]);
    let err = find_ignores("t.erl", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::MissingReason {
            path: "t.erl".to_owned(),
            lineno: 1,
            directive: "LINE directive".to_owned(),
        }
    );
}

#[test]
fn slash_markers_are_not_honored_for_erlang() {
    let source = file_lines(&[format!("// {} - reason: wrong style.", marker("_LINE"))]);
    let ignores = find_ignores("t.erl", &source).unwrap();
    assert!(ignores.singles.is_empty());
    assert_eq!(ignores.ranges, Vec::<(u32, u32, String)>::new());
}

#[test]
fn hash_comment_markers_are_honored_for_ruby() {
    let source = file_lines(&[
        format!(
            "x = 1  # {} - reason: fixture, issue: 1055.",
            marker("_LINE")
        ),
        "y = 2".to_owned(),
    ]);
    let ignores = find_ignores("t.rb", &source).unwrap();
    assert!(ignores.singles.contains_key(&1));
    assert!(!is_ignored(&ignores, 2));
}

#[test]
fn hash_comment_markers_are_honored_for_perl() {
    let source = file_lines(&[
        format!(
            "my $x = 1;  # {} - reason: fixture, issue: 7324.",
            marker("_LINE")
        ),
        "my $y = 2;".to_owned(),
    ]);
    let ignores = find_ignores("t.pm", &source).unwrap();
    assert!(ignores.singles.contains_key(&1));
    assert!(!is_ignored(&ignores, 2));
}

#[test]
fn hash_comment_markers_are_honored_for_powershell() {
    for path in ["t.ps1", "t.psm1"] {
        let source = file_lines(&[
            format!(
                "$x = 1  # {} - reason: fixture, issue: 7328.",
                marker("_LINE")
            ),
            "$y = 2".to_owned(),
        ]);
        let ignores = find_ignores(path, &source).unwrap();
        assert!(ignores.singles.contains_key(&1), "{path}");
        assert!(!is_ignored(&ignores, 2), "{path}");
    }
}

#[test]
fn slash_comment_markers_are_honored_for_kts() {
    let source = file_lines(&[
        format!(
            "val x = 1 // {} - reason: fixture, issue: 1055.",
            marker("_LINE")
        ),
        "val y = 2".to_owned(),
    ]);
    let ignores = find_ignores("t.kts", &source).unwrap();
    assert!(ignores.singles.contains_key(&1));
    assert!(!is_ignored(&ignores, 2));
}

#[test]
fn comments_outside_covered_languages_are_never_scanned() {
    let hash = format!("# {} - reason: hash, issue: 1055.", marker("_LINE"));
    let html = format!("<!-- {} - reason: html, issue: 1055. -->", marker("_LINE"));
    for (path, line) in [("t.bzl", hash.clone()), ("t.pyi", hash), ("t.md", html)] {
        let source = file_lines(&[line]);
        let ignores = find_ignores(path, &source).unwrap();
        assert!(ignores.singles.is_empty(), "{path}");
        assert!(ignores.ranges.is_empty(), "{path}");
    }
}

#[test]
fn regex_comment_scan_skips_string_then_finds_real_marker() {
    let line = format!(
        "let s = \"code with // {} inside\"; // {} - reason: real, issue: 1055.",
        marker("_LINE"),
        marker("_LINE")
    );
    let source = file_lines(&[line]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert!(ignores.singles.contains_key(&1));
}

#[test]
fn regex_hash_scan_skips_char_literal_hash() {
    let line = format!(
        "let c = '#'; # {} - reason: after char, issue: 1055.",
        marker("_LINE")
    );
    let source = file_lines(&[line]);
    let ignores = find_ignores("t.py", &source).unwrap();
    assert!(ignores.singles.contains_key(&1));
}

#[test]
fn word_boundary_rejects_glued_suffixes() {
    for suffix in ["_LINES", "_LINE2", "_LINE_", "_STARTX", "_STOPPED"] {
        let source = file_lines(&[format!("// {} - reason: glued.", marker(suffix))]);
        let err = find_ignores("t.rs", &source).unwrap_err();
        assert_eq!(
            err,
            LcovError::UnrecognizedDirective {
                path: "t.rs".to_owned(),
                lineno: 1,
            },
            "{suffix}"
        );
    }
}

#[test]
fn word_boundary_accepts_punctuation_suffix() {
    for suffix in ["_LINE", "_START", "_STOP"] {
        let open = marker(suffix);
        let source = if suffix == "_STOP" {
            file_lines(&[
                format!("// {} - reason: opens, issue: 1055.", marker("_START")),
                "code();".to_owned(),
                format!("// {open} - reason: closes, issue: 1055."),
            ])
        } else if suffix == "_START" {
            file_lines(&[
                format!("// {open} - reason: opens, issue: 1055."),
                "code();".to_owned(),
                format!("// {} - reason: closes, issue: 1055.", marker("_STOP")),
            ])
        } else {
            file_lines(&[format!("// {open} - reason: ok, issue: 1055.")])
        };
        drop(find_ignores("t.rs", &source).unwrap_or_else(|err| panic!("{suffix}: {err}")));
    }
}

#[test]
fn block_comment_markers_are_inert_wontfix() {
    let source = file_lines(&[
        "fn f() {".to_owned(),
        format!("    /* {} - reason: block. */", marker("_LINE")),
        "    1".to_owned(),
        "}".to_owned(),
    ]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert!(ignores.singles.is_empty());
    assert_eq!(ignores.ranges, Vec::<(u32, u32, String)>::new());
}

#[test]
fn raw_string_markers_are_inert_wontfix() {
    let tricky = format!("let s = r#\"code with // {} inside\"#;", marker("_LINE"));
    let source = file_lines(&[tricky, "real();".to_owned()]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert!(ignores.singles.is_empty());
    assert_eq!(ignores.ranges, Vec::<(u32, u32, String)>::new());
}

#[test]
fn bare_policy_without_reason_is_rejected() {
    let source = file_lines(&[format!(
        "// {} - policy: docs/cli/commands/build-test-coverage.md",
        marker("_LINE")
    )]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::BarePolicyWithoutReason {
            path: "t.rs".to_owned(),
            lineno: 1,
            directive: "LINE directive".to_owned(),
        }
    );
}

#[test]
fn bare_policy_on_previous_line_is_rejected() {
    let source = file_lines(&[
        "    // policy: docs/cli/commands/build-test-coverage.md".to_owned(),
        format!("    // {}", marker("_LINE")),
        "    1".to_owned(),
    ]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::BarePolicyWithoutReason {
            path: "t.rs".to_owned(),
            lineno: 2,
            directive: "LINE directive".to_owned(),
        }
    );
}

#[test]
fn reason_without_issue_is_rejected() {
    let source = file_lines(&[format!(
        "// {} - reason: specific but untracked.",
        marker("_LINE")
    )]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::MissingIssue {
            path: "t.rs".to_owned(),
            lineno: 1,
            directive: "LINE directive".to_owned(),
        }
    );
}

#[test]
fn issue_without_digit_is_rejected() {
    let source = file_lines(&[format!(
        "// {} - reason: fixture, issue: no-digit.",
        marker("_LINE")
    )]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::MissingIssue {
            path: "t.rs".to_owned(),
            lineno: 1,
            directive: "LINE directive".to_owned(),
        }
    );
}

#[test]
fn reason_plus_issue_plus_policy_is_accepted() {
    let source = file_lines(&[format!(
        "// {} - reason: thin shim, issue: 1055, policy: docs/cli/commands/build-test-coverage.md",
        marker("_LINE")
    )]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert!(ignores.singles.contains_key(&1));
}

#[test]
fn split_reason_and_issue_across_lines_is_accepted() {
    let source = file_lines(&[
        "    // reason: thin shim.".to_owned(),
        format!("    // {} - issue: 1055.", marker("_LINE")),
        "    1".to_owned(),
    ]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert!(ignores.singles.contains_key(&2));
}

#[test]
fn long_reason_fails_for_single_line() {
    let long = "x".repeat(MAX_REASON_LEN + 1);
    let source = file_lines(&[format!(
        "// {} - reason: {long}, issue: 1055",
        marker("_LINE")
    )]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::ReasonTooLong {
            path: "t.rs".to_owned(),
            lineno: 1,
            directive: "LINE directive".to_owned(),
            len: MAX_REASON_LEN + 1 + ", issue: 1055".len(),
            max: MAX_REASON_LEN,
        }
    );
}

#[test]
fn long_reason_fails_for_range_start() {
    let long = "y".repeat(MAX_REASON_LEN + 40);
    let source = file_lines(&[
        format!("// {} - reason: {long}, issue: 1055", marker("_START")),
        "code();".to_owned(),
        format!("// {} - reason: closes, issue: 1055.", marker("_STOP")),
    ]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err,
        LcovError::ReasonTooLong {
            path: "t.rs".to_owned(),
            lineno: 1,
            directive: "START directive".to_owned(),
            len: MAX_REASON_LEN + 40 + ", issue: 1055".len(),
            max: MAX_REASON_LEN,
        }
    );
}

#[test]
fn max_length_reason_passes_at_boundary() {
    let suffix = ", issue: 1055";
    let exact = "z".repeat(MAX_REASON_LEN - suffix.len());
    let source = file_lines(&[format!("// {} - reason: {exact}{suffix}", marker("_LINE"))]);
    assert!(
        find_ignores("t.rs", &source)
            .unwrap()
            .singles
            .contains_key(&1)
    );
}

#[test]
fn multibyte_reason_at_the_character_limit_passes() {
    let suffix = ", issue: 1055";
    let exact = "\u{e9}".repeat(MAX_REASON_LEN - suffix.len());
    let source = file_lines(&[format!("// {} - reason: {exact}{suffix}", marker("_LINE"))]);
    drop(find_ignores("t.rs", &source).expect("expected success"));
}

#[test]
fn multibyte_reason_reports_its_length_in_characters() {
    let suffix = ", issue: 1055";
    let long = "\u{e9}".repeat(MAX_REASON_LEN - suffix.len() + 1);
    let source = file_lines(&[format!("// {} - reason: {long}{suffix}", marker("_LINE"))]);
    let err = find_ignores("t.rs", &source).unwrap_err();
    assert_eq!(
        err.to_string(),
        format!(
            "coverage ignore reason too long at t.rs:1: LINE directive reason is {} chars, max {MAX_REASON_LEN}",
            MAX_REASON_LEN + 1
        )
    );
}

#[test]
fn empty_policy_reason_fails() {
    let source = file_lines(&[
        "    // policy:   ".to_owned(),
        format!("    // {}", marker("_LINE")),
        "    1".to_owned(),
    ]);
    assert_eq!(
        find_ignores("t.rs", &source),
        Err(LcovError::BarePolicyWithoutReason {
            path: "t.rs".to_owned(),
            lineno: 2,
            directive: "LINE directive".to_owned(),
        })
    );
}

#[test]
fn slash_markers_are_honored_for_wrapped_langs() {
    for path in [
        "t.java", "t.kt", "t.scala", "t.cs", "t.fs", "t.fsi", "t.mjs", "t.cjs", "t.mts", "t.cts",
    ] {
        let source = file_lines(&[format!(
            "// {} - reason: fixture, issue: 1055.",
            marker("_LINE")
        )]);
        let ignores = find_ignores(path, &source).unwrap();
        assert!(ignores.singles.contains_key(&1), "{path}");
    }
}

#[test]
fn reason_wins_when_line_carries_both_keys() {
    let source = file_lines(&[format!(
        "// {} - issue: 1055 - reason: first policy: second.",
        marker("_LINE")
    )]);
    let ignores = find_ignores("t.rs", &source).unwrap();
    assert!(ignores.singles.contains_key(&1));
    assert_eq!(ignores.singles[&1], "first policy: second.".to_owned());
}
