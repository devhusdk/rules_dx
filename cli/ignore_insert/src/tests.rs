use super::{
    Edit, Finding, Form, Insertion, Left, LeftReason, Place, Span, Syntax, insert, refusing_form,
};
use core::ops::RangeInclusive;

const REASON: &str = "accepted as existing by dx";
const RUFF: &str = "# noqa: {rules} {reason}";
const LINT_IGNORE: &str = "//lint:ignore {rules} {reason}";
const TY: &str = "# ty: ignore[{rules}] {reason}";

fn forms(ty_first: bool) -> Vec<Form> {
    let mut forms = vec![
        Form::new("ruff", RUFF, Place::LineEnd, &["E999"]).unwrap(),
        Form::new("ty", TY, Place::LineEnd, &["invalid-syntax"]).unwrap(),
    ];
    if ty_first {
        forms.reverse();
    }
    forms
}

fn finding<'text>(tool: &'text str, rule: &'text str, line: usize) -> Finding<'text> {
    Finding {
        is_error: false,
        rule: Some(rule),
        span: Some(Span::Lines(line..=line)),
        tool,
    }
}

fn apply(source: &str, edits: &[Edit]) -> String {
    let mut written = String::new();
    let mut at = 0;
    for edit in edits {
        written.push_str(source.get(at..edit.range.start).unwrap());
        written.push_str(&edit.text);
        at = edit.range.end;
    }
    written.push_str(source.get(at..).unwrap());
    written
}

fn python(source: &str, findings: &[Finding<'_>], forms: &[Form]) -> Insertion {
    insert(Syntax::Python, source.as_bytes(), findings, forms, REASON)
}

fn go_forms() -> Vec<Form> {
    ["errcheck", "staticcheck"]
        .map(|tool| {
            Form::new(tool, LINT_IGNORE, Place::LineAbove, &[])
                .unwrap()
                .with_separator(",")
        })
        .to_vec()
}

fn go(source: &str, findings: &[Finding<'_>]) -> Insertion {
    insert(Syntax::Go, source.as_bytes(), findings, &go_forms(), REASON)
}

fn reasons(insertion: &Insertion) -> Vec<LeftReason> {
    insertion.left.iter().map(|left| left.reason).collect()
}

#[test]
fn an_ignore_is_written_once_where_python_allows_a_comment() {
    let ruff = |rule, line| finding("ruff", rule, line);
    let ty = |rule, line| finding("ty", rule, line);
    let cases = [
        (
            "rules on one line are merged, sorted and written once",
            "import b, a\n",
            vec![ruff("I001", 1), ruff("F401", 1), ruff("F401", 1)],
            "import b, a  # noqa: F401, I001 REASON\n",
        ),
        (
            "an existing ignore keeps its reason",
            "import a  # noqa: F401 used by a plugin\n",
            vec![ruff("I001", 1)],
            "import a  # noqa: F401, I001 used by a plugin\n",
        ),
        (
            "an existing ignore without a reason gets one",
            "import a  #NOQA:F401,E501\nb = 1  # ty: ignore[x, ]  # noqa: E1\n",
            vec![ruff("I001", 1), ty("y", 2), ruff("E2", 2)],
            "import a  #NOQA:F401,E501, I001 REASON\nb = 1  # ty: ignore[x, y, ] REASON  # noqa: E1, E2 REASON\n",
        ),
        (
            "an existing bracketed ignore keeps its reason",
            "a = b  # ty:ignore[x] why\n",
            vec![ty("y", 1)],
            "a = b  # ty:ignore[x, y] why\n",
        ),
        (
            "an ignore of another tool is no reason",
            "a = b  # noqa: E1  # ty: ignore[x] why\n",
            vec![ruff("E2", 1)],
            "a = b  # noqa: E1, E2 REASON  # ty: ignore[x] why\n",
        ),
        (
            "an ignore dx does not write is no reason",
            "a = b; c  # noqa: E702  # type: ignore\n",
            vec![ruff("F401", 1)],
            "a = b; c  # noqa: E702, F401 REASON  # type: ignore\n",
        ),
        (
            "a comment that is no ignore stays",
            "a = b  # see noqa: E1   \n",
            vec![ruff("E2", 1)],
            "a = b  # see noqa: E1  # noqa: E2 REASON   \n",
        ),
        (
            "a file level ignore is not extended",
            "# ruff: noqa: E1\n",
            vec![ruff("E2", 1)],
            "# ruff: noqa: E1  # noqa: E2 REASON\n",
        ),
        (
            "CRLF and a lone CR stay",
            "a\r\nb\r\nc\rd\r\n",
            vec![ruff("E1", 2), ruff("E1", 3)],
            "a\r\nb  # noqa: E1 REASON\r\nc  # noqa: E1 REASON\rd\r\n",
        ),
        (
            "no newline is added at the end of the file",
            "a\nb",
            vec![ruff("W292", 2)],
            "a\nb  # noqa: W292 REASON",
        ),
        (
            "a finding in a triple-quoted string moves past the quotes",
            "def a():\n\t\"\"\"One.\n\n\t# two \\\"\"\"\n\t'''\n\t\"\"\"\n\tb()\n",
            vec![ruff("D400", 2), ruff("E501", 4)],
            "def a():\n\t\"\"\"One.\n\n\t# two \\\"\"\"\n\t'''\n\t\"\"\"  # noqa: D400, E501 REASON\n\tb()\n",
        ),
        (
            "a string that opens where another one closes moves the ignore further",
            "a = ['''\n''', r'''\n\\'''', '''\n''',\n]\n",
            vec![ruff("E501", 1)],
            "a = ['''\n''', r'''\n\\'''', '''\n''',  # noqa: E501 REASON\n]\n",
        ),
        (
            "a finding on a line joined by a backslash moves to the last line",
            "a = 1 + \\\n  2 + \\\r\n  3\nb = 'x\\\ny'\n",
            vec![ruff("E1", 1), ruff("E2", 2), ruff("E3", 4)],
            "a = 1 + \\\n  2 + \\\r\n  3  # noqa: E1, E2 REASON\nb = 'x\\\ny'  # noqa: E3 REASON\n",
        ),
        (
            "lines in brackets take their own ignore",
            "a = [\n\t1,\n\t2,\t\n]\n",
            vec![ty("x", 3)],
            "a = [\n\t1,\n\t2,  # ty: ignore[x] REASON\t\n]\n",
        ),
        (
            "a number sign in a string is no comment",
            "a = '# noqa: E1' + \"\\\"# ty: ignore[x]\"\n",
            vec![ruff("E2", 1), ty("y", 1)],
            "a = '# noqa: E1' + \"\\\"# ty: ignore[x]\"  # noqa: E2 REASON  # ty: ignore[y] REASON\n",
        ),
        (
            "an f-string reuses its quotes in a field",
            "a = f\"{b[\"# noqa: E1\"]:{c[\"}\"]}>3} {{ '\" # d\n",
            vec![ruff("E2", 1)],
            "a = f\"{b[\"# noqa: E1\"]:{c[\"}\"]}>3} {{ '\" # d  # noqa: E2 REASON\n",
        ),
        (
            "an f-string field over several lines moves the ignore past the string",
            "a = rf'''{\n  b(  # noqa: E1 why\n  '''\n''')\n:>3} \\{c}\n''' + f'{\n  d}'\ne\n",
            vec![ruff("E1", 2), ruff("E2", 6)],
            "a = rf'''{\n  b(  # noqa: E1 why\n  '''\n''')\n:>3} \\{c}\n''' + f'{\n  d}'  # noqa: E1, E2 REASON\ne\n",
        ),
        (
            "a named character is no field",
            "a = f'\\N{NUMBER SIGN}{b}' + rf'\\N{c}' + t'{d!r}'\n",
            vec![ruff("E1", 1)],
            "a = f'\\N{NUMBER SIGN}{b}' + rf'\\N{c}' + t'{d!r}'  # noqa: E1 REASON\n",
        ),
        (
            "text before a quote that is no prefix makes a plain string",
            "a = 1 if'{' else b'{' + u'}'\n",
            vec![ruff("E1", 1)],
            "a = 1 if'{' else b'{' + u'}'  # noqa: E1 REASON\n",
        ),
        (
            "only the first line can be a shebang",
            "a\n#!b\n",
            vec![ruff("E265", 2)],
            "a\n#!b  # noqa: E265 REASON\n",
        ),
        (
            "text outside ASCII and a byte order mark stay",
            "\u{feff}é = 'ø'  # æ\n",
            vec![ruff("E1", 1)],
            "\u{feff}é = 'ø'  # æ  # noqa: E1 REASON\n",
        ),
    ];
    for (name, source, findings, expected) in cases {
        let forms = forms(false);
        let first = python(source, &findings, &forms);
        let written = apply(source, &first.edits);
        assert_eq!(written, expected.replace("REASON", REASON), "{name}");
        assert_eq!(first.left, [], "{name}");

        let second = python(&written, &findings, &forms);
        assert_eq!(second.edits, [], "{name}: second run");
        assert_eq!(
            reasons(&second),
            vec![LeftReason::AlreadyIgnored; findings.len()],
            "{name}: second run"
        );
    }
}

#[test]
fn two_tools_share_a_line_in_the_order_of_their_forms() {
    let ruff = "# noqa: E1 REASON";
    let ty = "# ty: ignore[x] REASON";
    for (source, ty_first, expected) in [
        ("a\n", false, format!("a  {ruff}  {ty}\n")),
        ("a\n", true, format!("a  {ty}  {ruff}\n")),
        (
            "a  # noqa: E2\n",
            true,
            format!("a  # noqa: E2, E1 REASON  {ty}\n"),
        ),
        (
            "a  # ty: ignore[y]\n",
            false,
            format!("a  # ty: ignore[y, x] REASON  {ruff}\n"),
        ),
    ] {
        for findings in [
            [finding("ruff", "E1", 1), finding("ty", "x", 1)],
            [finding("ty", "x", 1), finding("ruff", "E1", 1)],
        ] {
            let found = python(source, &findings, &forms(ty_first));
            let written = apply(source, &found.edits);
            assert_eq!(written, expected.replace("REASON", REASON), "{source:?}");
        }
    }
}

#[test]
fn tools_with_one_marker_write_all_rules_before_one_reason() {
    let forms = [
        Form::new("ty", TY, Place::LineEnd, &[]).unwrap(),
        Form::new("ruff", RUFF, Place::LineEnd, &["E999"]).unwrap(),
        Form::new("pydoclint", RUFF, Place::LineEnd, &["DOC9"]).unwrap(),
    ];
    let findings = [
        finding("pydoclint", "DOC1", 1),
        finding("ruff", "E2", 1),
        finding("ty", "x", 1),
        finding("pydoclint", "DOC9", 1),
    ];
    for (source, expected) in [
        (
            "a\n",
            "a  # ty: ignore[x] REASON  # noqa: DOC1, E2 REASON\n",
        ),
        (
            "a  # noqa: E1\n",
            "a  # noqa: E1, DOC1, E2 REASON  # ty: ignore[x] REASON\n",
        ),
        (
            "a  # noqa: E1 why\n",
            "a  # noqa: E1, DOC1, E2 why  # ty: ignore[x] REASON\n",
        ),
    ] {
        let found = python(source, &findings, &forms);
        let written = apply(source, &found.edits);
        assert_eq!(written, expected.replace("REASON", REASON), "{source:?}");
        assert_eq!(reasons(&found), [LeftReason::NeverAccepted], "{source:?}");
        assert_eq!(python(&written, &findings, &forms).edits, [], "{source:?}");
    }
}

#[test]
fn every_prefix_of_a_string_with_fields_is_known() {
    let written = |source: &str| {
        let found = python(source, &[finding("ruff", "E2", 1)], &forms(false));
        apply(source, &found.edits)
    };
    for prefix in [
        "f", "F", "t", "T", "fr", "Fr", "fR", "FR", "rf", "Rf", "rF", "RF", "tr", "Tr", "tR", "TR",
        "rt", "Rt", "rT", "RT",
    ] {
        let raw = prefix.len() == 2;
        let named = if raw { "\\N{'}'}" } else { "\\N{'}" };
        for body in ["{b['# noqa: E1 ']}", named] {
            let code = format!("a = {prefix}'{body}'");
            let expected = format!("{code}  # noqa: E2 {REASON}\n");
            assert_eq!(written(&format!("{code}\n")), expected);
        }
    }
}

#[test]
fn findings_left_for_different_reasons_keep_their_order() {
    let findings = [
        finding("ruff", "E1", 2),
        finding("ruff", "E1", 1),
        finding("ruff", "E999", 1),
        finding("ruff", "E1", 9),
    ];
    let found = python("a  # noqa\nb  # noqa: E1 why\n", &findings, &forms(false));
    let left: Vec<_> = found.left.iter().map(|left| left.finding).collect();
    assert_eq!(left, [0, 1, 2, 3]);
}

#[test]
fn an_edit_can_be_dropped_without_changing_the_others() {
    let source = "a  # noqa: E2\nb = '''\n'''\n";
    let findings = [
        finding("ty", "x", 1),
        finding("ruff", "E1", 1),
        finding("ruff", "E3", 2),
        finding("ruff", "E4", 3),
    ];
    let forms = forms(true);
    let all = python(source, &findings, &forms);
    let owners: Vec<_> = all.edits.iter().map(|edit| edit.findings.clone()).collect();
    assert_eq!(owners, [vec![1], vec![0], vec![2, 3]]);
    for dropped in 0..all.edits.len() {
        let mut kept = all.edits.clone();
        let gone = kept.remove(dropped);
        let remaining: Vec<_> = findings
            .iter()
            .enumerate()
            .filter(|(index, _)| !gone.findings.contains(index))
            .map(|(_, finding)| finding.clone())
            .collect();
        let alone = python(source, &remaining, &forms);
        assert_eq!(apply(source, &kept), apply(source, &alone.edits));
    }
}

#[test]
fn a_byte_range_places_an_ignore_like_its_first_line() {
    let source = "é = [\r\n  1,\r\n]\r\n";
    let forms = forms(false);
    let second = "é = [\r\n  1,  # noqa: E1 REASON\r\n]\r\n";
    for (range, expected) in [
        (0..17, Some("é = [  # noqa: E1 REASON\r\n  1,\r\n]\r\n")),
        (8..8, Some(second)),
        (12..12, Some(second)),
        (13..14, Some(second)),
        (1..2, None),
        (14..99, None),
    ] {
        let place = Finding {
            span: Some(Span::Bytes(range.clone())),
            ..finding("ruff", "E1", 1)
        };
        let found = python(source, &[place], &forms);
        let written = expected.map(|text| text.replace("REASON", REASON));
        let outcome = if found.edits.is_empty() {
            assert_eq!(reasons(&found), [LeftReason::NoRange], "{range:?}");
            None
        } else {
            Some(apply(source, &found.edits))
        };
        assert_eq!(outcome, written, "{range:?}");
    }
}

#[test]
fn a_finding_without_a_safe_ignore_is_left_with_the_reason() {
    let ruff = |rule, line| finding("ruff", rule, line);
    let without_rule = Finding {
        rule: None,
        ..ruff("E1", 1)
    };
    let without_span = Finding {
        span: None,
        ..ruff("E1", 1)
    };
    let backwards = Finding {
        span: Some(Span::Lines(RangeInclusive::new(2, 1))),
        ..ruff("E1", 1)
    };
    let cases: [(&[u8], Finding<'_>, LeftReason); 27] = [
        (b"a\n", finding("other", "E1", 1), LeftReason::NoForm),
        (b"a\n", without_rule, LeftReason::NoRule),
        (b"a\n", ruff("not-a-code", 1), LeftReason::NoRule),
        (b"a\n", finding("ty", "a]b", 1), LeftReason::NoRule),
        (b"a\n", ruff("E999", 1), LeftReason::NeverAccepted),
        (b"a\n", without_span, LeftReason::NoRange),
        (b"a\n", ruff("E1", 0), LeftReason::NoRange),
        (b"a\n", ruff("E1", 3), LeftReason::NoRange),
        (b"a\nb\n", backwards, LeftReason::NoRange),
        (b"", ruff("D100", 1), LeftReason::NoSafePlace),
        (b"a\n \t\nb\n", ruff("W293", 2), LeftReason::NoSafePlace),
        (b"a\n", ruff("W391", 2), LeftReason::NoSafePlace),
        (b"a = 1 \\\n\n", ruff("E1", 1), LeftReason::NoSafePlace),
        (b"#!/bin/python\n", ruff("EXE1", 1), LeftReason::NoSafePlace),
        (
            b"\xef\xbb\xbf#!/bin/python\n",
            ruff("EXE1", 1),
            LeftReason::NoSafePlace,
        ),
        (b"a  # noqa\n", ruff("E1", 1), LeftReason::UnclearIgnore),
        (
            b"a  # noqa: why\n",
            ruff("E1", 1),
            LeftReason::UnclearIgnore,
        ),
        (
            b"a  # noqa: E2: b\n",
            ruff("E1", 1),
            LeftReason::UnclearIgnore,
        ),
        (
            b"a  # ty: ignore[]\n",
            finding("ty", "x", 1),
            LeftReason::UnclearIgnore,
        ),
        (
            b"a  # ty: ignore[y\n",
            finding("ty", "x", 1),
            LeftReason::UnclearIgnore,
        ),
        (b"a = '\xff'\n", ruff("E1", 1), LeftReason::NotUtf8),
        (b"a = '''\n", ruff("E1", 1), LeftReason::UnreadableSource),
        (b"a = 'b\nc'\n", ruff("E1", 1), LeftReason::UnreadableSource),
        (b"a = 1 \\ \n", ruff("E1", 1), LeftReason::UnreadableSource),
        (b"a = f'{b'\n", ruff("E1", 1), LeftReason::UnreadableSource),
        (b"a = f'{b:'\n", ruff("E1", 1), LeftReason::UnreadableSource),
        (
            b"a = f'\\N{b\n}'\n",
            ruff("E1", 1),
            LeftReason::UnreadableSource,
        ),
    ];
    for (source, finding, reason) in cases {
        let found = insert(
            Syntax::Python,
            source,
            core::slice::from_ref(&finding),
            &forms(false),
            REASON,
        );
        let expected = Insertion {
            edits: Vec::new(),
            left: vec![Left { finding: 0, reason }],
        };
        let source = String::from_utf8_lossy(source);
        assert_eq!(found, expected, "{source:?} {finding:?}");
    }
}

#[test]
fn a_rule_ignored_already_does_not_stop_a_new_one() {
    let source = "a  # noqa: E1 why\n";
    let findings = [finding("ruff", "E1", 1), finding("ruff", "E2", 1)];
    let found = python(source, &findings, &forms(false));
    assert_eq!(apply(source, &found.edits), "a  # noqa: E1, E2 why\n");
    assert_eq!(
        found.left,
        [Left {
            finding: 0,
            reason: LeftReason::AlreadyIgnored
        }]
    );
}

#[test]
fn f_strings_nested_too_deeply_are_left() {
    let deep = |levels: usize| format!("{}1{}\n", "f'{".repeat(levels), "}'".repeat(levels));
    for (levels, readable) in [(150, true), (20_000, false)] {
        let found = python(&deep(levels), &[finding("ruff", "E1", 1)], &forms(false));
        assert_eq!(!found.edits.is_empty(), readable, "{levels}");
    }
}

#[test]
fn a_reason_that_would_change_an_ignore_is_refused() {
    let mut forms = forms(false);
    forms.push(Form::new("bare", "NOLINT({rules}) {reason}", Place::LineEnd, &[]).unwrap());
    for (reason, refused) in [
        (REASON, None),
        ("F-strings come later", None),
        (
            "Don't split it (see issue 12, E702); why/how is well-known!",
            None,
        ),
        ("\u{e6}ndres n\u{e5}r Python 3.15 er ude", None),
        (
            "\u{92a}\u{941}\u{930}\u{93e}\u{928}\u{940} \u{938}\u{92e}\u{938}\u{94d}\u{92f}\u{93e}",
            None,
        ),
        ("cafe\u{301} code", None),
        ("old noqa later", None),
        ("legacy coding later", None),
        ("see #12", Some("ruff")),
        ("", Some("ruff")),
        ("12", Some("ruff")),
        (" padded", Some("ruff")),
        ("two\nlines", Some("ruff")),
        ("E2E tests need it", Some("ruff")),
        (",E1 too", Some("ruff")),
        (", E702 old", Some("ruff")),
        ("e702 old", Some("ruff")),
        ("padded ", Some("ruff")),
        ("why # noqa", Some("ruff")),
        ("why # ty: ignore", Some("ruff")),
        ("legacy # type: ignore", Some("ruff")),
        ("legacy # nosec", Some("ruff")),
        ("legacy coding: later", Some("ruff")),
        ("legacy coding=later", Some("ruff")),
        ("old noqa: later", Some("ruff")),
        ("old nolint later", Some("bare")),
    ] {
        assert_eq!(
            refusing_form(reason, &forms).map(Form::tool),
            refused,
            "{reason:?}"
        );
        let findings = [finding("ruff", "E1", 1)];
        let found = insert(Syntax::Python, b"a\n", &findings, &forms, reason);
        assert_eq!(found.edits.is_empty(), refused.is_some(), "{reason:?}");
    }
}

#[test]
fn a_template_needs_a_marker_rules_and_a_reason_at_the_end() {
    for template in [
        "",
        "# noqa: {rules}",
        "# noqa: {reason}",
        "{rules} {reason}",
        "# noqa: {rules}{reason}",
        "# noqa: {rules} {reason} #",
        "# noqa: {rule} {reason}",
    ] {
        let error = Form::new("ruff", template, Place::LineEnd, &[]).unwrap_err();
        assert!(error.to_string().contains(template), "{template:?}");
    }
}

#[test]
fn a_go_ignore_is_written_once_on_the_line_above() {
    let errcheck = |line| finding("errcheck", "errcheck", line);
    let static_check = |rule, line| finding("staticcheck", rule, line);
    let cases = [
        (
            "tools on one line share one ignore",
            "\tf()\n",
            vec![static_check("SA1", 1), errcheck(1), static_check("SA1", 1)],
            "\t//lint:ignore SA1,errcheck REASON\n\tf()\n",
        ),
        (
            "a doc comment gets an empty line first",
            "// F runs.\nfunc F() {}\n",
            vec![static_check("U1000", 2)],
            "// F runs.\n//\n//lint:ignore U1000 REASON\nfunc F() {}\n",
        ),
        (
            "a directive above needs no empty line",
            "//go:noinline\nfunc F() {}\n",
            vec![static_check("U1000", 2)],
            "//go:noinline\n//lint:ignore U1000 REASON\nfunc F() {}\n",
        ),
        (
            "an indented comment above needs no empty line",
            "\t// size\n\tsize int\n",
            vec![static_check("U1000", 2)],
            "\t// size\n\t//lint:ignore U1000 REASON\n\tsize int\n",
        ),
        (
            "a comment after code above is no doc comment",
            "var a int // a\nvar b int\n",
            vec![static_check("U1000", 2)],
            "var a int // a\n//lint:ignore U1000 REASON\nvar b int\n",
        ),
        (
            "an ignore above a closing brace sits one level deeper",
            "\t} else if a == a {\n",
            vec![static_check("SA4000", 1)],
            "\t\t//lint:ignore SA4000 REASON\n\t} else if a == a {\n",
        ),
        (
            "an ignore above a closing parenthesis sits one level deeper",
            "\t), f())\n",
            vec![errcheck(1)],
            "\t\t//lint:ignore errcheck REASON\n\t), f())\n",
        ),
        (
            "an ignore above a closing bracket sits one level deeper",
            "\t], f())\n",
            vec![errcheck(1)],
            "\t\t//lint:ignore errcheck REASON\n\t], f())\n",
        ),
        (
            "a reason that is there stays",
            "\t//lint:ignore S1000 why\n\tf()\n",
            vec![errcheck(2)],
            "\t//lint:ignore S1000,errcheck why\n\tf()\n",
        ),
        (
            "a missing reason is written",
            "\t//lint:ignore S1000\n\tf()\n",
            vec![errcheck(2)],
            "\t//lint:ignore S1000,errcheck REASON\n\tf()\n",
        ),
        (
            "an ignore further up in the same comments is extended",
            "\t//lint:ignore S1000 why\n\t// more\n\tf()\n",
            vec![errcheck(3)],
            "\t//lint:ignore S1000,errcheck why\n\t// more\n\tf()\n",
        ),
        (
            "an ignore above other code stays",
            "\t//lint:ignore S1000 why\n\tf()\n\tg()\n",
            vec![errcheck(3)],
            "\t//lint:ignore S1000 why\n\tf()\n\t//lint:ignore errcheck REASON\n\tg()\n",
        ),
        (
            "a marker in a string is no comment",
            "\ta := \"//lint:ignore S1 b\"\n\tf()\n",
            vec![errcheck(2)],
            "\ta := \"//lint:ignore S1 b\"\n\t//lint:ignore errcheck REASON\n\tf()\n",
        ),
        (
            "quotes and escapes end where Go ends them",
            "\ta, b := '\"', \"\\\"`/*\"\n\tf()\n",
            vec![errcheck(2)],
            "\ta, b := '\"', \"\\\"`/*\"\n\t//lint:ignore errcheck REASON\n\tf()\n",
        ),
        (
            "a line that opens a raw string takes an ignore",
            "\tf(`\n`)\n\tg()\n",
            vec![errcheck(1), errcheck(3)],
            "\t//lint:ignore errcheck REASON\n\tf(`\n`)\n\t//lint:ignore errcheck REASON\n\tg()\n",
        ),
        (
            "CRLF line ends stay",
            "// F runs.\r\nfunc F() {}\r\n",
            vec![static_check("U1000", 2)],
            "// F runs.\r\n//\r\n//lint:ignore U1000 REASON\r\nfunc F() {}\r\n",
        ),
    ];
    for (name, source, findings, expected) in cases {
        let first = go(source, &findings);
        let written = apply(source, &first.edits);
        assert_eq!(written, expected.replace("REASON", REASON), "{name}");
        assert_eq!(first.left, [], "{name}");

        let moved: Vec<_> = findings
            .iter()
            .map(|found| {
                let Some(Span::Lines(lines)) = &found.span else {
                    panic!("{name}: no lines");
                };
                let code = source.lines().nth(lines.start() - 1).unwrap();
                let line = written.lines().position(|line| line == code).unwrap() + 1;
                finding(found.tool, found.rule.unwrap(), line)
            })
            .collect();
        let second = go(&written, &moved);
        assert_eq!(second.edits, [], "{name}: second run");
        assert_eq!(
            reasons(&second),
            vec![LeftReason::AlreadyIgnored; findings.len()],
            "{name}: second run"
        );
    }
}

#[test]
fn a_go_finding_without_a_safe_ignore_is_left_with_the_reason() {
    for (source, rule, line, reason) in [
        ("\tf(`\na`, b)\n", "SA1", 2, LeftReason::NoSafePlace),
        ("/*\na */ var b int\n", "SA1", 2, LeftReason::NoSafePlace),
        ("a\n\t\nb\n", "SA1", 2, LeftReason::NoSafePlace),
        ("\u{feff}package a\n", "SA1", 1, LeftReason::NoSafePlace),
        ("import \"C\"\n", "SA1", 1, LeftReason::NoSafePlace),
        ("\t\"C\" // c\n", "SA1", 1, LeftReason::NoSafePlace),
        ("f()\n", "SA1", 3, LeftReason::NoRange),
        ("f()\n", "a b", 1, LeftReason::NoRule),
        ("f()\n", "a,b", 1, LeftReason::NoRule),
        ("f()\n", "", 1, LeftReason::NoRule),
        ("//lint:ignore\nf()\n", "SA1", 2, LeftReason::UnclearIgnore),
        ("a := `\n", "SA1", 1, LeftReason::UnreadableSource),
        ("a /* b\n", "SA1", 1, LeftReason::UnreadableSource),
        ("a := \"b\n\"\n", "SA1", 1, LeftReason::UnreadableSource),
    ] {
        let found = go(source, &[finding("staticcheck", rule, line)]);
        let expected = Insertion {
            edits: Vec::new(),
            left: vec![Left { finding: 0, reason }],
        };
        assert_eq!(found, expected, "{source:?} {rule:?}");
    }
}

#[test]
fn the_registered_go_forms_share_one_ignore_and_leave_compile_errors() {
    let forms = crate::registered_forms().expect("forms");
    let findings = [
        finding("staticcheck", "SA5009", 1),
        finding("govet", "printf", 1),
        finding("errcheck", "errcheck", 1),
        finding("errcheck", "typecheck", 1),
        finding("govet", "typecheck", 1),
        finding("staticcheck", "typecheck", 1),
    ];
    let found = insert(Syntax::Go, b"\tf()\n", &findings, &forms, "legacy");
    assert_eq!(
        apply("\tf()\n", &found.edits),
        "\t//lint:ignore SA5009,errcheck,printf legacy\n\tf()\n"
    );
    assert_eq!(reasons(&found), [LeftReason::NeverAccepted; 3]);
}

fn registered(syntax: Syntax, source: &str, findings: &[Finding<'_>]) -> Insertion {
    let forms = crate::registered_forms().expect("forms");
    insert(syntax, source.as_bytes(), findings, &forms, REASON)
}

fn dart(line: usize) -> Finding<'static> {
    finding("dart", "dead_code", line)
}

fn stan(line: usize) -> Finding<'static> {
    finding("phpstan", "return.type", line)
}

fn written_once(syntax: Syntax, cases: Vec<(&str, Vec<Finding<'_>>, &str)>) {
    for (source, findings, expected) in cases {
        let first = registered(syntax, source, &findings);
        let written = apply(source, &first.edits);
        assert_eq!(written, expected.replace("REASON", REASON), "{source:?}");
        assert_eq!(first.left, [], "{source:?}");

        let moved: Vec<_> = findings
            .iter()
            .map(|found| {
                let Some(Span::Lines(lines)) = &found.span else {
                    panic!("{source:?}: no lines");
                };
                let code = source.lines().nth(lines.start() - 1).unwrap();
                let line = written.lines().position(|line| line == code).unwrap() + 1;
                finding(found.tool, found.rule.unwrap(), line)
            })
            .collect();
        let second = registered(syntax, &written, &moved);
        assert_eq!(second.edits, [], "{source:?}: second run");
        assert_eq!(
            reasons(&second),
            vec![LeftReason::AlreadyIgnored; findings.len()],
            "{source:?}: second run"
        );
    }
}

#[test]
fn a_dart_ignore_is_written_once_on_the_line_above() {
    written_once(
        Syntax::Dart,
        vec![
            (
                "  f();\n",
                vec![finding("dart", "unused_import", 1), dart(1), dart(1)],
                "  // ignore: dead_code, unused_import -- REASON\n  f();\n",
            ),
            (
                "/// F.\nvoid f() {}\n",
                vec![dart(2)],
                "/// F.\n// ignore: dead_code -- REASON\nvoid f() {}\n",
            ),
            (
                "  // ignore: avoid_print -- why\n  f();\n",
                vec![dart(2)],
                "  // ignore: avoid_print, dead_code -- why\n  f();\n",
            ),
            (
                "  // ignore: avoid_print -- why\n  // more\n  f();\n",
                vec![dart(3)],
                "  // ignore: avoid_print -- why\n  // more\n  // ignore: dead_code -- REASON\n  f();\n",
            ),
            (
                "  } else if (a) {\n",
                vec![dart(1)],
                "    // ignore: dead_code -- REASON\n  } else if (a) {\n",
            ),
            (
                "a = '${b['\"']}' + r'\\' + r\"${\";\nf();\n",
                vec![dart(2)],
                "a = '${b['\"']}' + r'\\' + r\"${\";\n// ignore: dead_code -- REASON\nf();\n",
            ),
            (
                "a = \"\"\"\n\" ${b(() {})}\n\"\"\"; /* /* */ '\n*/\nf();\n",
                vec![dart(5)],
                "a = \"\"\"\n\" ${b(() {})}\n\"\"\"; /* /* */ '\n*/\n// ignore: dead_code -- REASON\nf();\n",
            ),
        ],
    );
}

#[test]
fn a_php_ignore_with_a_reason_for_each_finding_is_written_once() {
    written_once(
        Syntax::Php,
        vec![
            (
                "<?php\n    f();\n",
                vec![stan(2), finding("phpstan", "argument.type", 2), stan(2)],
                "<?php\n    // @phpstan-ignore argument.type (REASON), return.type (REASON), return.type (REASON)\n    f();\n",
            ),
            (
                "<?php\n// @phpstan-ignore a.b (why (12)), c.d (so)\nf();\n",
                vec![stan(3)],
                "<?php\n// @phpstan-ignore a.b (why (12)), c.d (so), return.type (REASON)\nf();\n",
            ),
            (
                "<?php\n    } elseif ($a) {\n",
                vec![stan(2)],
                "<?php\n        // @phpstan-ignore return.type (REASON)\n    } elseif ($a) {\n",
            ),
            (
                "<?php\n\t} elseif ($a) {\n",
                vec![stan(2)],
                "<?php\n\t\t// @phpstan-ignore return.type (REASON)\n\t} elseif ($a) {\n",
            ),
            (
                "<?php\n$a = \"{$b[\"c\"]} ${d} \\\"\" . '\\'' . `\"`; # it's\nf();\n",
                vec![stan(3)],
                "<?php\n$a = \"{$b[\"c\"]} ${d} \\\"\" . '\\'' . `\"`; # it's\n// @phpstan-ignore return.type (REASON)\nf();\n",
            ),
            (
                "<?php\n$a = <<<\"END\"\n  ENDED \" {$b['c']}\n  END . 'd';\nf(<<<'X'\n{$\nX);\n#[A('b')]\ng();\n",
                vec![stan(5), stan(9)],
                "<?php\n$a = <<<\"END\"\n  ENDED \" {$b['c']}\n  END . 'd';\n// @phpstan-ignore return.type (REASON)\nf(<<<'X'\n{$\nX);\n#[A('b')]\n// @phpstan-ignore return.type (REASON)\ng();\n",
            ),
            (
                "<p>it's</p>\r\n<?php // a ?>\r\n<?= $b ?>\r\n<?php\r\nf();\r\n",
                vec![stan(5)],
                "<p>it's</p>\r\n<?php // a ?>\r\n<?= $b ?>\r\n<?php\r\n// @phpstan-ignore return.type (REASON)\r\nf();\r\n",
            ),
        ],
    );
}

fn left(syntax: Syntax, cases: Vec<(&str, Finding<'_>, LeftReason)>) {
    for (source, finding, reason) in cases {
        let found = registered(syntax, source, core::slice::from_ref(&finding));
        let expected = Insertion {
            edits: Vec::new(),
            left: vec![Left { finding: 0, reason }],
        };
        assert_eq!(found, expected, "{source:?} {finding:?}");
    }
}

#[test]
fn a_dart_finding_without_a_safe_ignore_is_left_with_the_reason() {
    let error = Finding {
        is_error: true,
        ..dart(1)
    };
    left(
        Syntax::Dart,
        vec![
            ("f();\n", error, LeftReason::NeverAccepted),
            ("a = '''\nb''';\n", dart(2), LeftReason::NoSafePlace),
            ("a = '''${\nb}''';\n", dart(2), LeftReason::NoSafePlace),
            ("/* /* */\n*/ f();\n", dart(2), LeftReason::NoSafePlace),
            ("#!/bin/dart\n", dart(1), LeftReason::NoSafePlace),
            ("// ignore: a\nf();\n", dart(2), LeftReason::UnclearIgnore),
            ("a = 'b\n';\n", dart(1), LeftReason::UnreadableSource),
            ("a = '${b';\n", dart(1), LeftReason::UnreadableSource),
            ("f(); /* b\n", dart(1), LeftReason::UnreadableSource),
        ],
    );
}

#[test]
fn a_php_finding_without_a_safe_ignore_is_left_with_the_reason() {
    left(
        Syntax::Php,
        vec![
            (
                "<?php\nf(\n",
                finding("phpstan", "phpstan.parse", 2),
                LeftReason::NeverAccepted,
            ),
            ("<?php f();\n", stan(1), LeftReason::NoSafePlace),
            ("<p>\n<?= f() ?>\n", stan(2), LeftReason::NoSafePlace),
            (
                "<?php\nf(); // a ?>\n<?php g();\n",
                stan(3),
                LeftReason::NoSafePlace,
            ),
            (
                "<?php\n$a = \"\n{$b->c()}\";\n",
                stan(3),
                LeftReason::NoSafePlace,
            ),
            (
                "<?php\n$a = <<<END\n{$b->c()}\nEND;\n",
                stan(3),
                LeftReason::NoSafePlace,
            ),
            (
                "<?php\n$a = <<<END\nb\nEND . f();\n",
                stan(4),
                LeftReason::NoSafePlace,
            ),
            (
                "<?php\n// @phpstan-ignore-next-line\nf();\n",
                stan(3),
                LeftReason::UnclearIgnore,
            ),
            (
                "<?php\n// @phpstan-ignore a.b (why\nf();\n",
                stan(3),
                LeftReason::UnclearIgnore,
            ),
            (
                "<?php\n$a = <<<END\nb\n",
                stan(2),
                LeftReason::UnreadableSource,
            ),
            (
                "<?php\nf();\n__halt_compiler();'\n",
                stan(2),
                LeftReason::UnreadableSource,
            ),
        ],
    );
}

#[test]
fn a_reason_in_parentheses_closes_each_one_it_opens() {
    let forms = crate::registered_forms().expect("forms");
    for (reason, refused) in [
        ("old (see issue 12) code", None),
        ("old (code", Some("phpstan")),
        ("old) code (", Some("phpstan")),
    ] {
        assert_eq!(refusing_form(reason, &forms).map(Form::tool), refused);
    }
}

#[test]
fn the_registered_forms_accept_findings_and_leave_syntax_errors() {
    let forms = crate::registered_forms().expect("forms");
    let findings = [
        finding("ruff", "F401", 1),
        finding("ty", "unresolved-import", 1),
        finding("ruff", "invalid-syntax", 1),
        finding("ty", "invalid-syntax", 1),
    ];
    let found = insert(Syntax::Python, b"import os\n", &findings, &forms, "legacy");
    assert_eq!(
        apply("import os\n", &found.edits),
        "import os  # noqa: F401 legacy  # ty: ignore[unresolved-import] legacy\n"
    );
    let left: Vec<_> = found
        .left
        .iter()
        .map(|left| (left.finding, left.reason))
        .collect();
    assert_eq!(
        left,
        [
            (2, LeftReason::NeverAccepted),
            (3, LeftReason::NeverAccepted)
        ]
    );
}

#[test]
fn a_ruff_code_needs_digits_after_its_letters() {
    let forms = forms(false);
    for (rule, written) in [("E501", true), ("PLW", false)] {
        let found = python("a = b\n", &[finding("ruff", rule, 1)], &forms);
        assert_eq!(!found.edits.is_empty(), written, "{rule}");
        assert_eq!(found.left.is_empty(), written, "{rule}");
    }
}

#[test]
fn a_colon_outside_brackets_starts_a_format_spec_that_may_hold_a_quote() {
    let found = python(
        "a = f\"{x:'>10}\"\n",
        &[finding("ruff", "E2", 1)],
        &forms(false),
    );
    assert_eq!(found.left, []);
}

#[test]
fn php_tags_and_single_quotes_are_read_as_php_reads_them() {
    written_once(
        Syntax::Php,
        vec![
            (
                "<p>\n<?= f(\n    $a\n) ?>\n",
                vec![stan(3)],
                "<p>\n<?= f(\n    // @phpstan-ignore return.type (REASON)\n    $a\n) ?>\n",
            ),
            (
                "<?phpx it's ?>\n<?php\nf();\n",
                vec![stan(3)],
                "<?phpx it's ?>\n<?php\n// @phpstan-ignore return.type (REASON)\nf();\n",
            ),
            (
                "<?php\n$a = '{$b[\"';\nf();\n",
                vec![stan(3)],
                "<?php\n$a = '{$b[\"';\n// @phpstan-ignore return.type (REASON)\nf();\n",
            ),
        ],
    );
}
