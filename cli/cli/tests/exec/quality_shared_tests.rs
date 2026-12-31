use super::test_support::*;
use core::cell::RefCell;
use dx_digest::blake3 as digest;
use dx_process::{ChildStatus, Runner};
use quality_result::proto;
use quality_result::proto::FileSnapshot;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::Path;
use std::{fs, io};

fn result_for(original_digest: &[u8], terminal: &[u8], edits: Vec<proto::Edit>) -> Vec<u8> {
    Harness::result_full(
        vec![Harness::diagnostic("unused", true)],
        vec![],
        vec![Harness::replacement_at(
            "src/a.py",
            original_digest.to_vec(),
            edits,
        )],
        vec![FileSnapshot {
            path: "src/a.py".to_owned(),
            digest: digest(terminal).to_vec(),
        }],
    )
}

fn edit(replacement: &[u8]) -> Vec<proto::Edit> {
    vec![proto::Edit {
        start_byte: 0,
        end_byte: 1,
        replacement: replacement.to_vec(),
    }]
}

fn setup(name: &str) -> (Harness, Vec<u8>) {
    let harness = Harness::new(name);
    harness.write_source("src/a.py", "x = 1\n");
    let original = fs::read(harness.workspace.join("src/a.py")).expect("source");
    (harness, original)
}

fn source(harness: &Harness) -> Vec<u8> {
    fs::read(harness.workspace.join("src/a.py")).expect("source")
}

#[test]
fn disagreeing_candidates_leave_the_file_untouched_in_every_order() {
    for swap in [false, true] {
        let (mut harness, original) = setup("shared-conflict");
        let digest_bytes = digest(&original).to_vec();
        let one = result_for(&digest_bytes, b"y = 1\n", edit(b"y"));
        let two = result_for(&digest_bytes, b"z = 1\n", edit(b"z"));
        let (first, second) = if swap { (two, one) } else { (one, two) };
        drop(harness.results.insert("//test:one".to_owned(), first));
        drop(harness.results.insert("//test:two".to_owned(), second));
        let (code, out, err) = harness.run(&["lint", "--apply", "--output=json"]);
        assert_eq!(code, 1i32);
        assert_eq!(source(&harness), original);
        let events = json_events(&out);
        let refusals = events_of_kind(&events, "change");
        assert_eq!(refusals.len(), 1);
        assert_eq!(refusals[0]["path"], serde_json::json!("src/a.py"));
        assert_eq!(refusals[0]["effect"], serde_json::json!("refused"));
        assert_eq!(refusals[0]["edit_count"], serde_json::json!(0i32));
        assert_eq!(
            refusals[0]["reason"],
            serde_json::json!("conflicting_digests")
        );
        assert_eq!(
            event(&events, "command_finished")["changes"],
            serde_json::json!({"create": 0i32, "modify": 0i32, "applied": 0i32, "refused": 1i32})
        );
        assert!(err.contains("Conflict: src/a.py"), "{err}");
        assert!(
            err.contains("//test:one") && err.contains("//test:two"),
            "{err}"
        );
    }
}

#[test]
fn identical_candidates_apply_once() {
    let (mut harness, original) = setup("shared-identical");
    let digest_bytes = digest(&original).to_vec();
    let terminal = b"y = 1\n";
    let one = result_for(&digest_bytes, terminal, edit(b"y"));
    let two = result_for(&digest_bytes, terminal, edit(b"y"));
    drop(harness.results.insert("//test:one".to_owned(), one));
    drop(harness.results.insert("//test:two".to_owned(), two));
    let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 0i32);
    assert_eq!(source(&harness), terminal);
    let events = json_events(&out);
    let changes = events_of_kind(&events, "change");
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["effect"], serde_json::json!("applied"));
    assert!(
        events_of_kind(&events, "diagnostic").is_empty(),
        "a shared finding both producers fixed is never reported again: {out}"
    );
    let finished = events_of_kind(&events, "command_finished")[0];
    assert_eq!(
        finished["diagnostics"],
        serde_json::json!({"info": 0i32, "warning": 0i32, "error": 0i32})
    );
    assert_eq!(
        finished["changes"],
        serde_json::json!({"create": 0i32, "modify": 1i32, "applied": 1i32, "refused": 0i32})
    );
}

#[test]
fn different_edit_encodings_of_the_same_bytes_agree() {
    let (mut harness, original) = setup("shared-encodings");
    let digest_bytes = digest(&original).to_vec();
    let terminal = b"y = 1\n";
    let one = result_for(&digest_bytes, terminal, edit(b"y"));
    let two = result_for(
        &digest_bytes,
        terminal,
        vec![proto::Edit {
            start_byte: 0,
            end_byte: 5,
            replacement: b"y = 1".to_vec(),
        }],
    );
    drop(harness.results.insert("//test:one".to_owned(), one));
    drop(harness.results.insert("//test:two".to_owned(), two));
    let (code, _, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 0i32);
    assert_eq!(source(&harness), terminal);
}

#[test]
fn differing_original_digests_conflict_in_check_mode() {
    let (mut harness, original) = setup("shared-original");
    let digest_bytes = digest(&original).to_vec();
    let one = result_for(&digest_bytes, b"y = 1\n", edit(b"y"));
    let two = result_for(digest(b"other\n").as_ref(), b"y = 1\n", edit(b"y"));
    drop(harness.results.insert("//test:one".to_owned(), one));
    drop(harness.results.insert("//test:two".to_owned(), two));
    let (code, _, err) = harness.run(&["lint"]);
    assert_eq!(code, 1i32);
    assert_eq!(source(&harness), original);
    assert!(
        err.contains("Conflict: src/a.py (conflicting_digests"),
        "{err}"
    );
    assert_eq!(
        next_steps(&err),
        [
            "resolve the Conflict files listed above by hand or fix one producer, then run the command again."
        ],
        "{err}"
    );
}

#[test]
fn text_mode_reports_one_not_applied_file_for_a_conflict() {
    let (mut harness, original) = setup("shared-text");
    let digest_bytes = digest(&original).to_vec();
    let one = result_for(&digest_bytes, b"y = 1\n", edit(b"y"));
    let two = result_for(&digest_bytes, b"y = 1\n", edit(b"z"));
    drop(harness.results.insert("//test:one".to_owned(), one));
    drop(harness.results.insert("//test:two".to_owned(), two));
    let (code, _, err) = harness.run(&["lint", "--apply"]);
    assert_eq!(code, 1i32);
    assert_eq!(source(&harness), original);
    assert!(err.contains("conflicting_candidates"), "{err}");
}

#[test]
fn json_check_mode_proposes_apply_in_a_notice_but_apply_does_not() {
    let (mut harness, original) = setup("shared-proposed");
    let digest_bytes = digest(&original).to_vec();
    let one = result_for(&digest_bytes, b"y = 1\n", edit(b"y"));
    drop(harness.results.insert("//test:one".to_owned(), one));
    let (code, out, _) = harness.run(&["lint", "--output=json"]);
    assert_eq!(code, 1i32, "{out}");
    let events = json_events(&out);
    let notice = event(&events, "notice");
    assert_eq!(notice["code"], serde_json::json!("changes_proposed"));
    assert_eq!(notice["related_command"], serde_json::json!("lint"));
    assert!(
        notice["message"]
            .as_str()
            .is_some_and(|message| message.contains("--apply")),
        "{notice}"
    );
    let (code_2, out_2, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code_2, 0i32, "{out_2}");
    assert!(
        events_of_kind(&json_events(&out_2), "notice").is_empty(),
        "{out_2}"
    );
}

fn observer(original_digest: &[u8], message: &str) -> Vec<u8> {
    Harness::result_full(
        vec![],
        vec![Harness::diagnostic(message, false)],
        vec![],
        vec![FileSnapshot {
            path: "src/a.py".to_owned(),
            digest: original_digest.to_vec(),
        }],
    )
}

#[test]
fn observer_on_the_editor_original_does_not_conflict_on_apply() {
    for swap in [false, true] {
        let (mut harness, original) = setup("shared-observer-apply");
        let digest_bytes = digest(&original).to_vec();
        let editor = result_for(&digest_bytes, b"y = 1\n", edit(b"y"));
        let watcher = observer(&digest_bytes, "observer finding");
        let (first, second) = if swap {
            (watcher, editor)
        } else {
            (editor, watcher)
        };
        drop(harness.results.insert("//test:editor".to_owned(), first));
        drop(harness.results.insert("//test:observer".to_owned(), second));
        let (code, out, err) =
            harness.run(&["lint", "--apply", "--fail-on=error", "--output=json"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert_eq!(source(&harness), b"y = 1\n");
        assert!(!err.contains("Conflict:"), "{err}");
        let events = json_events(&out);
        let changes = events_of_kind(&events, "change");
        assert_eq!(changes.len(), 1, "{out}");
        assert_eq!(changes[0]["effect"], serde_json::json!("applied"));
        let findings = events_of_kind(&events, "diagnostic");
        assert_eq!(findings.len(), 1, "{out}");
        assert_eq!(
            findings[0]["message"],
            serde_json::json!("observer finding")
        );
        assert_eq!(findings[0]["snapshot"], serde_json::json!("initial"));
    }
}

#[test]
fn observer_on_the_editor_original_proposes_in_check_mode() {
    for swap in [false, true] {
        let (mut harness, original) = setup("shared-observer-check");
        let digest_bytes = digest(&original).to_vec();
        let editor = result_for(&digest_bytes, b"y = 1\n", edit(b"y"));
        let watcher = observer(&digest_bytes, "observer finding");
        let (first, second) = if swap {
            (watcher, editor)
        } else {
            (editor, watcher)
        };
        drop(harness.results.insert("//test:editor".to_owned(), first));
        drop(harness.results.insert("//test:observer".to_owned(), second));
        let (_, out, err) = harness.run(&["lint", "--output=json"]);
        assert_eq!(source(&harness), original);
        assert!(!err.contains("Conflict:"), "{err}");
        let events = json_events(&out);
        let changes = events_of_kind(&events, "change");
        assert_eq!(changes.len(), 1, "{out}");
        assert_eq!(changes[0]["effect"], serde_json::json!("proposed"));
    }
}

#[test]
fn observer_on_a_stale_original_still_conflicts() {
    for swap in [false, true] {
        let (mut harness, original) = setup("shared-observer-stale");
        let digest_bytes = digest(&original).to_vec();
        let editor = result_for(&digest_bytes, b"y = 1\n", edit(b"y"));
        let watcher = observer(&digest(b"other\n"), "observer finding");
        let (first, second) = if swap {
            (watcher, editor)
        } else {
            (editor, watcher)
        };
        drop(harness.results.insert("//test:editor".to_owned(), first));
        drop(harness.results.insert("//test:observer".to_owned(), second));
        let (code, out, err) = harness.run(&["lint", "--apply", "--output=json"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert_eq!(source(&harness), original);
        assert!(err.contains("Conflict: src/a.py"), "{err}");
        let events = json_events(&out);
        let refusals = events_of_kind(&events, "change");
        assert_eq!(refusals.len(), 1, "{out}");
        assert_eq!(refusals[0]["effect"], serde_json::json!("refused"));
        assert_eq!(
            refusals[0]["reason"],
            serde_json::json!("conflicting_digests")
        );
    }
}

fn two_fixed_files(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    for (path, label) in [("src/a.py", "//test:one"), ("src/b.py", "//test:two")] {
        harness.write_source(path, "x = 1\n");
        let result = Harness::result_full(
            vec![Harness::diagnostic_with(
                proto::Severity::Warning as i32,
                "ruff",
                path,
                "unused",
                true,
            )],
            vec![],
            vec![Harness::replacement_at(
                path,
                digest(b"x = 1\n").to_vec(),
                edit(b"y"),
            )],
            vec![FileSnapshot {
                path: path.to_owned(),
                digest: digest(b"y = 1\n").to_vec(),
            }],
        );
        drop(harness.results.insert(label.to_owned(), result));
    }
    harness
}

#[test]
fn lint_fixes_stay_only_when_the_build_still_passes() {
    for (command, codes, text, builds) in [
        ("lint", vec![0i32, 0i32], "y = 1\n", 2usize),
        ("lint", vec![0i32, 1i32], "x = 1\n", 2),
        ("format", vec![0i32, 1i32], "y = 1\n", 1),
    ] {
        let mut harness = two_fixed_files("lint-build");
        harness.launch_codes = codes.clone();
        let (code, out, err) = harness.run(&[command, "--apply", "--output=json"]);
        let kept = text == "y = 1\n";
        assert_eq!(code, i32::from(!kept), "{out}{err}");
        assert_eq!(harness.build_argv.borrow().len(), builds);
        let mut shown = two_fixed_files("lint-build-diff");
        shown.launch_codes = codes;
        let (_, patch, _) = shown.run(&[command, "--apply", "--diff"]);
        let listed: &[&str] = if kept { &["src/a.py", "src/b.py"] } else { &[] };
        assert_eq!(patch_paths(&patch), listed, "{patch}");
        let events = json_events(&out);
        let changes = events_of_kind(&events, "change");
        assert_eq!(changes.len(), 2, "{out}");
        for path in ["src/a.py", "src/b.py"] {
            let written = fs::read_to_string(harness.workspace.join(path)).expect("source");
            assert_eq!(written, text, "{command} {path}");
        }
        for change in changes {
            let effect = if kept { "applied" } else { "refused" };
            assert_eq!(change["effect"], serde_json::json!(effect));
            if !kept {
                assert_eq!(change["reason"], serde_json::json!("breaks_build"));
            }
        }
        let errors = events_of_kind(&events, "error");
        assert_eq!(errors.len(), usize::from(!kept), "{out}");
        if !kept {
            assert_eq!(errors[0]["code"], serde_json::json!("verification_failed"));
            assert_eq!(events_of_kind(&events, "diagnostic").len(), 2, "{out}");
        }
    }
}

#[test]
fn only_the_lint_fixes_a_compile_error_names_go_back_when_the_rest_builds() {
    for (codes, others, named, kept) in [
        (vec![0i32, 1i32, 0i32], "y = 1\n", "src/a.py", 1usize),
        (vec![0i32, 1i32, 1i32], "x = 1\n", "every file", 0),
    ] {
        let mut harness = two_fixed_files("lint-build-named");
        harness.launch_codes = codes;
        let stderr = stderr_file(
            &harness,
            "e",
            "error[E0425]: cannot find type\n --> src/a.py:1:1\n",
        );
        let mut bep = encode_bep(&failed_action("//test:one", "c1", "Clippy", "out", &stderr))
            .expect("failed action");
        let mut runner = harness.runner();
        bep.append(&mut runner.bep);
        runner.bep = bep;
        let inv = invocation(&["lint", "--apply", "--output=json"]);
        let (code, out, err) = harness.execute_with(&inv, &runner);
        assert_eq!(code, 1i32, "{out}{err}");
        assert_eq!(harness.build_argv.borrow().len(), 3, "{out}{err}");
        for (path, text) in [("src/a.py", "x = 1\n"), ("src/b.py", others)] {
            let written = fs::read_to_string(harness.workspace.join(path)).expect("source");
            assert_eq!(written, text, "{path} {out}");
        }
        let events = json_events(&out);
        let applied = events_of_kind(&events, "change")
            .iter()
            .filter(|change| change["effect"] == "applied")
            .count();
        assert_eq!(applied, kept, "{out}");
        let errors = events_of_kind(&events, "error");
        assert_eq!(errors.len(), 1, "{out}");
        assert_eq!(errors[0]["code"], serde_json::json!("verification_failed"));
        assert!(
            errors[0]["message"]
                .as_str()
                .is_some_and(|text| text.contains(named)),
            "{out}"
        );
    }
}

struct ErrorPerBuild<R> {
    beps: RefCell<VecDeque<Vec<u8>>>,
    inner: R,
}

impl<R: Runner> Runner for ErrorPerBuild<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let status = self.inner.run(argv, cwd, env)?;
        if let Some(written) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            let mut bep = self.beps.borrow_mut().pop_front().unwrap_or_default();
            bep.append(&mut fs::read(written)?);
            fs::write(written, bep)?;
        }
        Ok(status)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

#[test]
fn each_build_puts_back_the_lint_fixes_its_own_error_names() {
    let mut harness = two_fixed_files("lint-build-rounds");
    harness.launch_codes = vec![0i32, 1i32, 1i32, 0i32];
    let failure = |name: &str, path: &str| {
        let text = format!("error[E0425]: cannot find type\n --> {path}:1:1\n");
        let stderr = stderr_file(&harness, name, &text);
        encode_bep(&failed_action("//test:one", name, "Clippy", "out", &stderr))
            .expect("failed action")
    };
    let runner = ErrorPerBuild {
        beps: RefCell::new(VecDeque::from([
            Vec::new(),
            failure("first", "src/a.py"),
            failure("second", "src/b.py"),
        ])),
        inner: harness.runner(),
    };
    let inv = invocation(&["lint", "--apply", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    for path in ["src/a.py", "src/b.py"] {
        let written = fs::read_to_string(harness.workspace.join(path)).expect("source");
        assert_eq!(written, "x = 1\n", "{path} {out}");
    }
    assert_eq!(
        change_effects(&out),
        ["src/a.py", "src/b.py"].map(|path| refused_change(path, "breaks_build"))
    );
    assert_eq!(harness.build_argv.borrow().len(), 3, "{out}{err}");
}

struct ResultsPerBuild<R> {
    builds: RefCell<VecDeque<R>>,
}

impl<R: Runner> Runner for ResultsPerBuild<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let mut builds = self.builds.borrow_mut();
        let status = builds.front().expect("a build").run(argv, cwd, env);
        if builds.len() > 1 {
            drop(builds.pop_front());
        }
        status
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.builds
            .borrow()
            .front()
            .map(Runner::vars)
            .unwrap_or_default()
    }
}

fn step(before: &[u8], after: &[u8], start: u64, end: u64, replacement: &[u8]) -> Vec<u8> {
    let edits = vec![proto::Edit {
        start_byte: start,
        end_byte: end,
        replacement: replacement.to_vec(),
    }];
    result_for(&digest(before), after, edits)
}

#[test]
fn lint_applies_the_fixes_its_own_fixes_introduce() {
    for (codes, text, builds) in [
        (vec![0i32, 0i32, 0i32], "y = 2\n", 3usize),
        (vec![0i32, 0i32, 1i32], "y = 1\n", 3),
    ] {
        let (mut harness, _) = setup("lint-follow-on");
        harness.launch_codes = codes;
        let mut results = VecDeque::new();
        for (label, result) in [
            ("//test:one", step(b"x = 1\n", b"y = 1\n", 0, 1, b"y")),
            ("//test:two", step(b"y = 1\n", b"y = 2\n", 4, 5, b"2")),
            ("//test:three", step(b"y = 1\n", b"y = 2\n", 4, 5, b"2")),
        ] {
            harness.results.clear();
            drop(harness.results.insert(label.to_owned(), result));
            results.push_back(harness.runner());
        }
        let runner = ResultsPerBuild {
            builds: RefCell::new(results),
        };
        let inv = invocation(&["lint", "--apply", "--output=json"]);
        let (_, out, err) = harness.execute_with(&inv, &runner);
        assert_eq!(source(&harness), text.as_bytes(), "{out}{err}");
        assert_eq!(harness.build_argv.borrow().len(), builds, "{out}{err}");
        let events = json_events(&out);
        let changes = events_of_kind(&events, "change");
        assert_eq!(changes.len(), 1, "{out}");
        assert_eq!(changes[0]["effect"], serde_json::json!("applied"), "{out}");
        assert_eq!(events_of_kind(&events, "error").len(), 0, "{out}");
    }
}

fn finding_at(tool: &str, start: u64, end: u64) -> proto::Diagnostic {
    let mut finding = Harness::diagnostic_with(
        proto::Severity::Warning as i32,
        tool,
        "src/a.py",
        "unused",
        true,
    );
    finding.start_byte = Some(start);
    finding.end_byte = Some(end);
    finding
}

fn result_finding(findings: Vec<proto::Diagnostic>) -> Vec<u8> {
    let edits =
        [(0, 1, b"y"), (4, 5, b"2")].map(|(start_byte, end_byte, replacement)| proto::Edit {
            start_byte,
            end_byte,
            replacement: replacement.to_vec(),
        });
    Harness::result_full(
        findings,
        vec![],
        vec![Harness::replacement_at(
            "src/a.py",
            digest(b"x = 1\n").to_vec(),
            edits.to_vec(),
        )],
        vec![FileSnapshot {
            path: "src/a.py".to_owned(),
            digest: digest(b"y = 2\n").to_vec(),
        }],
    )
}

#[test]
fn a_rule_whose_fix_breaks_the_build_leaves_the_other_fixes_of_its_file() {
    let (mut harness, _) = setup("lint-build-partial");
    harness.launch_codes = vec![0i32, 1i32, 1i32, 0i32];
    let both = vec![finding_at("breaking", 4, 5), finding_at("safe", 0, 1)];
    let mut results = VecDeque::new();
    for (label, findings) in [
        ("//test:one", both.clone()),
        ("//test:two", both.clone()),
        ("//test:three", both),
        ("//test:four", vec![finding_at("breaking", 4, 5)]),
    ] {
        harness.results.clear();
        let result = result_finding(findings);
        drop(harness.results.insert(label.to_owned(), result));
        results.push_back(harness.runner());
    }
    let text = "error[E0425]: cannot find type\n --> src/a.py:1:1\n";
    let stderr = stderr_file(&harness, "e", text);
    let failure = encode_bep(&failed_action("//test:one", "c1", "Clippy", "out", &stderr))
        .expect("failed action");
    let runner = ErrorPerBuild {
        beps: RefCell::new(VecDeque::from([Vec::new(), failure])),
        inner: ResultsPerBuild {
            builds: RefCell::new(results),
        },
    };
    let inv = invocation(&["lint", "--apply", "--output=json"]);
    let (code, out, err) = harness.execute_with(&inv, &runner);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(source(&harness), b"y = 1\n", "{out}{err}");
    assert_eq!(harness.build_argv.borrow().len(), 4, "{out}{err}");
    let events = json_events(&out);
    let changes = events_of_kind(&events, "change");
    assert_eq!(changes.len(), 1, "{out}");
    assert_eq!(changes[0]["effect"], serde_json::json!("applied"), "{out}");
    let found = events_of_kind(&events, "diagnostic");
    assert_eq!(found.len(), 1, "{out}");
    assert_eq!(found[0]["tool"], serde_json::json!("breaking"), "{out}");
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors.len(), 1, "{out}");
    assert!(
        errors[0]["message"]
            .as_str()
            .is_some_and(|said| said.contains("left out those of breaking/rule in src/a.py")),
        "{out}"
    );
}
