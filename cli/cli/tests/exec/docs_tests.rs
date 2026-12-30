use super::test_support::{
    Harness, event, event_codes, event_kinds, events_of_kind, graph_rule, invocation, json_events,
};
use core::cell::RefCell;
use dx_error::code::ErrorCode;
use dx_exec_docs::{PreviewServer, RunningPreview, execute_docs_with};
use dx_plan::args;
use dx_plan::plan::BAZEL_SETTINGS;
use dx_plan::resolve::QueryResult;
use dx_process::{ChildStatus, Runner};
use dx_testing::cli::{graph_rule_from, plan_summaries, stderr_diagnostics, strings};
use dx_testing::env_rlocation;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::io::Error;
use std::path::Path;
use std::path::PathBuf;
use std::sync::mpsc;

#[derive(Default)]
struct FakePreview {
    bind_error: bool,
    bound: RefCell<Vec<(String, u16, PathBuf)>>,
    run_error: bool,
}

struct FakeRunning {
    fail: bool,
}

impl PreviewServer for FakePreview {
    fn bind(&self, host: &str, port: u16, root: &Path) -> io::Result<Box<dyn RunningPreview>> {
        if self.bind_error {
            return Err(Error::other("address in use"));
        }
        self.bound
            .borrow_mut()
            .push((host.to_owned(), port, root.to_path_buf()));
        Ok(Box::new(FakeRunning {
            fail: self.run_error,
        }))
    }
}

impl RunningPreview for FakeRunning {
    fn run(self: Box<Self>) -> io::Result<()> {
        if self.fail {
            Err(Error::other("listener died"))
        } else {
            Ok(())
        }
    }
}

struct Served {
    argvs: Vec<Vec<String>>,
    code: i32,
    err: String,
    out: String,
}

fn site_bep(harness: &Harness, rels: &[&str]) -> Vec<String> {
    let mut lines = Vec::new();
    for (index, rel) in rels.iter().enumerate() {
        let manifest = format!("bazel-bin/site{index}/site.dx_docs_site");
        harness.write_source(&manifest, rel);
        let uri = format!("file://{}", harness.workspace.join(&manifest).display());
        lines.push(
            serde_json::json!({
                "id": {"namedSet": {"id": index.to_string()}},
                "namedSetOfFiles": {"files": [{"uri": uri}]},
            })
            .to_string(),
        );
        lines.push(
            serde_json::json!({
                "id": {"targetCompleted": {"label": format!("//site{index}:site")}},
                "completed": {
                    "success": true,
                    "outputGroup": [{"name": "dx_docs_sites", "fileSets": [{"id": index.to_string()}]}],
                },
            })
            .to_string(),
        );
    }
    lines
}

fn group_bep(harness: &Harness, groups: &[(&str, &[&str])]) -> Vec<String> {
    let mut lines = Vec::new();
    for (index, &(group, files)) in groups.iter().enumerate() {
        let files_2: Vec<_> = files
            .iter()
            .map(|file| {
                serde_json::json!({
                    "uri": format!("file://{}", harness.workspace.join(file).display())
                })
            })
            .collect();
        lines.push(
            serde_json::json!({
                "id": {"namedSet": {"id": index.to_string()}},
                "namedSetOfFiles": {"files": files_2},
            })
            .to_string(),
        );
        lines.push(
            serde_json::json!({
                "id": {"targetCompleted": {"label": format!("//t{index}:t")}},
                "completed": {
                    "success": true,
                    "outputGroup": [{"name": group, "fileSets": [{"id": index.to_string()}]}],
                },
            })
            .to_string(),
        );
    }
    lines
}

fn shards_bep(harness: &Harness, with_site: bool) -> Vec<String> {
    harness.write_source(
        "bazel-bin/tools.dx_docs_tools",
        "mdbook\tbazel-bin/mdbook\n",
    );
    harness.write_source("bazel-bin/a/a.shard", "not a shard");
    harness.write_source("bazel-bin/b/b.shard", "not a shard");
    let mut groups: Vec<(&str, &[&str])> = vec![
        ("dx_docs_tools", &["bazel-bin/tools.dx_docs_tools"]),
        (
            "dx_docs_shards",
            &["bazel-bin/a/a.shard", "bazel-bin/b/b.shard"],
        ),
    ];
    if with_site {
        harness.write_source("bazel-bin/site.dx_docs_site", "bazel-bin/site");
        harness.write_source("bazel-bin/site/index.html", "<!doctype html>\n");
        groups.push(("dx_docs_sites", &["bazel-bin/site.dx_docs_site"]));
    }
    group_bep(harness, &groups)
}

fn site_failure(harness: &Harness, words: &[&str]) -> String {
    let (code, out, err) = harness.run(words);
    assert_eq!(code, 1i32, "{out}{err}");
    let err_3 = dx_path::posix_str(&err);
    let [(kind, message)] = stderr_diagnostics(&err_3)[..] else {
        panic!("one diagnostic: {err_3}");
    };
    assert_eq!(kind, "docs_site_failed", "{err_3}");
    message.replace(&dx_path::posix(&harness.workspace), "")
}

#[test]
fn docs_aggregates_every_shard_in_scope() {
    for with_site in [false, true] {
        let mut harness = Harness::new("docs-shards");
        harness.raw_bep = Some(shards_bep(&harness, with_site));
        assert_eq!(
            site_failure(&harness, &["docs", "--output=text"]),
            "site_aggregate: shard '/bazel-bin/a/a.shard' is not a valid DocIr shard: failed to decode Protobuf message: invalid wire type value: 6"
        );
    }
}

fn tools_bep(harness: &Harness) -> Vec<String> {
    harness.write_source(
        "bazel-bin/tools.dx_docs_tools",
        "mdbook\tbazel-bin/mdbook\n",
    );
    group_bep(
        harness,
        &[("dx_docs_tools", &["bazel-bin/tools.dx_docs_tools"])],
    )
}

#[test]
fn docs_reads_the_book_of_its_scope() {
    let mut harness = Harness::new("docs-book");
    harness.write_source("lib/BUILD.bazel", "");
    harness.write_source("lib/docs/book.toml", "[book\n");
    harness.write_source(".cache/dx/docs/site/index.html", "last good");
    harness.raw_bep = Some(tools_bep(&harness));
    let message = site_failure(&harness, &["docs", "lib", "--output=text"]);
    assert_eq!(
        fs::read_to_string(harness.workspace.join(".cache/dx/docs/site/index.html"))
            .expect("the failed build keeps the last site"),
        "last good"
    );
    assert!(
        message.starts_with("site_build: cannot read '/lib/docs/book.toml'"),
        "{message}"
    );
    let (code, out, err) = harness.run(&["docs", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
}

#[test]
fn docs_builds_its_own_book_next_to_a_site_only_when_the_book_has_pages() {
    for (site, pages, builds) in [
        (false, false, true),
        (false, true, true),
        (true, false, false),
        (true, true, true),
    ] {
        let mut harness = Harness::new("docs-own-book");
        harness.write_source("docs/book.toml", "[book]\n");
        if pages {
            harness.write_source("docs/src/SUMMARY.md", "# Summary\n");
        }
        if site {
            script_site_tree(&mut harness, "bazel-bin/a/site");
        } else {
            harness.raw_bep = Some(Vec::new());
        }
        let (code, out, err) = harness.run(&["docs", "--output=text"]);
        assert_eq!(code, i32::from(builds), "{site} {pages}: {out}{err}");
        let refusal = (
            "docs_site_failed",
            "the docs build did not report the mdbook tool",
        );
        let expected: &[_] = if builds { &[refusal] } else { &[] };
        assert_eq!(stderr_diagnostics(&err), expected, "{site} {pages}");
    }
}

fn rendering_harness(page: &str) -> Harness {
    let mut harness = Harness::new("docs-render");
    harness.write_source("docs/book.toml", "[book]\ntitle = \"t\"\n");
    harness.write_source("docs/src/SUMMARY.md", "# Summary\n\n[Home](README.md)\n");
    harness.write_source("docs/src/README.md", page);
    harness.write_source(
        "bazel-bin/tools.dx_docs_tools",
        &format!("mdbook\t{}\n", env_rlocation("DX_MDBOOK").display()),
    );
    harness.raw_bep = Some(group_bep(
        &harness,
        &[("dx_docs_tools", &["bazel-bin/tools.dx_docs_tools"])],
    ));
    harness
}

#[test]
fn docs_names_the_rendered_site_unless_quiet() {
    let harness = rendering_harness("# Home\n");
    let page = harness.workspace.join(".cache/dx/docs/site/index.html");
    for (words, printed) in [
        (&["docs", "--output=text"][..], true),
        (&["docs", "--output=text", "--quiet"][..], false),
        (&["docs", "--output=json"][..], false),
    ] {
        let (code, out, err) = harness.run(words);
        assert_eq!(code, 0i32, "{words:?}: {out}{err}");
        assert!(page.is_file(), "{words:?}");
        let named = out
            .lines()
            .any(|line| line.strip_prefix("Docs site: ").map(Path::new) == Some(page.as_path()));
        assert_eq!(named, printed, "{out}");
    }
}

#[test]
fn docs_refuses_a_site_with_a_broken_link() {
    let harness = rendering_harness("# Home\n\n[gone](missing.html)\n");
    let message = site_failure(&harness, &["docs", "--output=text"]);
    assert!(
        message.starts_with("site_check: ") && message.contains("missing.html"),
        "{message}"
    );
    assert!(!harness.workspace.join(".cache/dx/docs/site").exists());
}

#[test]
fn docs_without_shards_or_sites_exits_zero() {
    let mut harness = Harness::new("docs-index-empty");
    harness.raw_bep = Some(Vec::new());
    let (code, out, err) = harness.run(&["docs", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(!harness.workspace.join(".cache/dx/docs").exists());
}

fn script_site_tree(harness: &mut Harness, rel: &str) {
    harness.write_source(&format!("{rel}/index.html"), "<!doctype html>\n");
    harness.raw_bep = Some(site_bep(harness, &[rel]));
}

fn docs_argv(harness: &Harness, words: &[&str]) -> Vec<String> {
    let (code, out, err) = harness.run(words);
    assert_eq!(code, 0i32, "{words:?}: {out}{err}");
    let argv = harness.build_argv.borrow()[0].clone();
    assert!(
        argv.iter()
            .any(|arg| arg
                .starts_with("--aspects=@rules_dx//tools/docs:aspect.bzl%real_docs_aspect")),
        "{argv:?}"
    );
    let groups = argv
        .iter()
        .find_map(|arg| arg.strip_prefix("--output_groups="))
        .expect("output groups");
    for group in ["dx_docs_sites", "dx_docs_shards", "dx_docs_tools"] {
        assert!(
            groups.split(',').any(|candidate| candidate == group),
            "{group}: {argv:?}"
        );
    }
    assert_eq!(
        argv.last().map(String::as_str),
        Some("@rules_dx//tools/docs/site/mdbook:scope_tools"),
        "{argv:?}"
    );
    argv
}

#[test]
fn docs_explicit_scopes_and_process_failures_keep_exit_contract() {
    for json in [false, true] {
        let output = if json {
            "--output=json"
        } else {
            "--output=text"
        };
        let harness = Harness::new("docs-scope");
        let (code, out, err) = harness.run(&["docs", "//docs:page", output]);
        assert_eq!(code, 0i32, "{out}{err}");
        if json {
            let events = json_events(&out);
            let scopes: Vec<&serde_json::Value> = events_of_kind(&events, "operation")
                .iter()
                .map(|operation| &operation["scope"])
                .collect();
            assert_eq!(scopes, [&serde_json::json!(["//docs:page"]); 2], "{out}");
        } else {
            assert_eq!(
                plan_summaries(&out),
                [("docs build", "//docs:page (mdBook render)")],
                "{out}"
            );
        }
        for (signalled, diagnostic) in [
            (
                false,
                (
                    "launch_failed",
                    "failed to launch Bazel: fake launch failure",
                ),
            ),
            (true, ("bazel_signalled", "Bazel terminated by signal")),
        ] {
            let mut failing = Harness::new("docs-process-failure");
            failing.signalled = signalled;
            failing.io_error = !signalled;
            let (code_4, out_4, err_2) = failing.run(&["docs", output]);
            assert_eq!(code_4, 1i32, "{out_4}{err_2}");
            assert_eq!(stderr_diagnostics(&err_2), [diagnostic], "{err_2}");
        }
    }
    let harness = Harness::new("docs-missing-scope");
    let (code, _, err) = harness.run(&["docs", "missing.md"]);
    assert_eq!(code, 2i32);
    assert!(!err.is_empty(), "expected non-empty");
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn docs_builds_and_renders() {
    let harness = Harness::new("docs-build");
    let (code, out, _) = harness.run(&["docs", "--output=text"]);
    assert_eq!(code, 0i32, "{out}");
    assert_eq!(
        plan_summaries(&out),
        [("docs build", "//... (mdBook render)")],
        "{out}"
    );
}

#[test]
fn docs_no_scope_covers_the_repository() {
    let harness = Harness::new("docs-no-scope");
    let argv = docs_argv(&harness, &["docs", "--output=text"]);
    assert_eq!(argv.get(argv.len() - 2).map(String::as_str), Some("//..."));
}

#[test]
fn docs_dir_scope_is_its_tree() {
    let harness = Harness::new("docs-dir-scope");
    harness.write_source("a/BUILD.bazel", "");
    let argv = docs_argv(&harness, &["docs", "a", "--output=text"]);
    assert_eq!(
        argv.get(argv.len() - 2).map(String::as_str),
        Some("//a/...")
    );
}

#[test]
fn docs_aspects_follow_the_rules_in_scope_and_not_the_files() {
    let harness = Harness::new("docs-languages");
    harness.write_source("stray.rs", "");
    let rule = |name, key| graph_rule_from(name, &format!("@@{key}"), &[]);
    harness.query.stand_rules(
        0,
        &[
            rule("//:a", "rules_dx+//python/private:defs.bzl%py_library"),
            rule("//:b", "rules_go+//go/private/rules:binary.bzl%go_binary"),
        ],
    );
    let argv = docs_argv(&harness, &["docs", "--output=text"]);
    let aspects = argv
        .iter()
        .find_map(|arg| arg.strip_prefix("--aspects="))
        .expect("aspects");
    let folders: Vec<&str> = aspects
        .split(',')
        .filter_map(|label| label.strip_prefix("@rules_dx//tools/docs"))
        .filter_map(|label| label.split(':').next())
        .collect();
    assert_eq!(folders, ["", "/go", "/python"], "{aspects}");
}

#[test]
fn docs_stop_when_the_graph_cannot_be_read() {
    let harness = Harness::new("docs-graph");
    harness.query.stand_rules(1, &[]);
    let (code, out, err) = harness.run(&["docs", "--output=text"]);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(harness.build_argv.borrow().is_empty());
    assert_eq!(stderr_diagnostics(&err).len(), 1, "{err}");
}

#[test]
fn docs_file_scope_is_its_owning_rule() {
    let harness = Harness::new("docs-file-scope");
    harness.write_source("a/BUILD.bazel", "");
    harness.write_source("a/page.md", "# page\n");
    harness
        .query
        .script_graph(&[graph_rule("//a:site", &["//a:page.md"], &[])]);
    let argv = docs_argv(&harness, &["docs", "a/page.md", "--output=text"]);
    assert_eq!(
        argv.get(argv.len() - 2).map(String::as_str),
        Some("//a:site")
    );
}

#[test]
fn docs_here_is_the_current_tree() {
    let mut harness = Harness::new("docs-here");
    harness.write_source("a/BUILD.bazel", "");
    harness.cwd = harness.workspace.join("a");
    let argv = docs_argv(&harness, &["docs", "--here", "--output=text"]);
    assert_eq!(
        argv.get(argv.len() - 2).map(String::as_str),
        Some("//a/...")
    );
}

#[test]
fn docs_scope_without_docs_targets_exits_zero() {
    let mut harness = Harness::new("docs-empty-scope");
    harness.write_source("b/BUILD.bazel", "");
    harness.raw_bep = Some(Vec::new());
    let (code, out, err) = harness.run(&["docs", "b", "--output=text"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        plan_summaries(&out),
        [("docs build", "//b/... (mdBook render)")],
        "{out}"
    );
}

#[test]
fn docs_forwards_command_options_to_inner_bazel() {
    let harness = Harness::new("docs-forward");
    let argv = docs_argv(&harness, &["docs", "--", "--config=ci", "--jobs=4"]);
    assert_eq!(harness.build_argv.borrow().len(), 1);
    assert!(argv.contains(&"--config=ci".to_owned()), "{argv:?}");
    assert!(argv.contains(&"--jobs=4".to_owned()), "{argv:?}");
}

#[test]
fn docs_conflicting_and_startup_options_are_pre_exec() {
    for words in [
        vec!["docs", "--", "--home_rc"],
        vec!["docs", "--", "--test_arg=foo"],
    ] {
        let harness = Harness::new("docs-reject");
        let (code, _, err) = harness.run(&words);
        assert_eq!(code, 2i32, "{words:?}: {err}");
    }
}

#[test]
fn docs_port_requires_serve() {
    for (word, option) in [
        ("--port=8080", "--port without --serve"),
        ("--host=example.test", "--host without --serve"),
        ("--open", "--open without --serve"),
    ] {
        let rejected =
            args::parse(&strings(&["docs", word])).expect_err("docs option without serve");
        assert_eq!(
            rejected.to_string(),
            format!("option \"{option}\" is not supported by dx docs: run dx docs --help"),
            "{word}"
        );
    }
    let zero = args::parse(&strings(&["docs", "--port=0", "--serve"])).expect_err("port zero");
    assert!(
        matches!(
            &zero,
            args::ArgsError::Usage { text }
                if text.lines().next() == Some("error: invalid value '0' for '--port <PORT>': 0 is not in 1..=65535")
        ),
        "{zero:?}"
    );
}

#[test]
fn docs_rejects_apply() {
    let err =
        args::parse(&strings(&["docs", "--serve", "--apply"])).expect_err("docs takes no --apply");
    assert!(
        matches!(
            &err,
            args::ArgsError::UnsupportedOption { command: "docs", option } if option == "--apply"
        ),
        "{err:?}"
    );
}

#[test]
fn docs_json_streams_started_operation_finished() {
    let harness = Harness::new("docs-json");
    let (code, out, _) = harness.run(&["docs", "--output=json"]);
    assert_eq!(code, 0i32, "{out}");
    let events = json_events(&out);
    assert_eq!(
        event_kinds(&events),
        [
            "command_started",
            "operation",
            "operation",
            "command_finished"
        ],
        "{out}"
    );
    let phases: Vec<&serde_json::Value> = events_of_kind(&events, "operation")
        .iter()
        .map(|operation| &operation["phase"])
        .collect();
    assert_eq!(phases, ["summary", "render"], "{out}");
}

#[test]
fn docs_json_pre_exec_errors_open_the_stream() {
    let argv = &["docs", "--output=json", "--", "--home_rc"][..];
    let harness = Harness::new("docs-pre-exec");
    let (code, out, err) = harness.run(argv);
    assert_eq!(code, 2i32, "{argv:?}: {out}{err}");
    let events = json_events(&out);
    assert_eq!(
        event_kinds(&events),
        ["command_started", "error", "command_finished"],
        "{argv:?}: {out}"
    );
    assert_eq!(
        events[1]["code"],
        serde_json::json!("invalid_arguments"),
        "{argv:?}: {out}"
    );
    assert_eq!(
        events[events.len() - 1]["exit_code"],
        serde_json::json!(2i32),
        "{argv:?}: {out}"
    );
}

#[test]
fn docs_scope_resolution_failures_use_resolve_codes() {
    let harness = Harness::new("docs-resolve-missing");
    let (code, out, _) = harness.run(&["docs", "missing.md", "--output=json"]);
    assert_eq!(code, 2i32, "{out}");
    let events = json_events(&out);
    assert_eq!(
        events[1]["code"],
        serde_json::json!("invalid_scope"),
        "{out}"
    );
    assert_eq!(
        event_kinds(&events),
        ["command_started", "error", "command_finished"],
        "{out}"
    );

    let harness_3 = Harness::new("docs-resolve-launch");
    harness_3.query.cannot_start.set(true);
    fs::create_dir_all(harness_3.workspace.join("docs")).expect("docs dir");
    fs::write(harness_3.workspace.join("docs/page.md"), "# page\n").expect("page");
    fs::write(harness_3.workspace.join("docs/BUILD.bazel"), "").expect("build");
    let (code_3, out_3, _) = harness_3.run(&["docs", "docs/page.md", "--output=json"]);
    assert_eq!(code_3, 1i32, "{out_3}");
    let events_3 = json_events(&out_3);
    assert_eq!(
        events_3[1]["code"],
        serde_json::json!("query_launch_failed"),
        "{out_3}"
    );
    assert_eq!(
        event_kinds(&events_3),
        ["command_started", "error", "command_finished"],
        "{out_3}"
    );

    let harness_2 = Harness::new("docs-resolve-query");
    fs::create_dir_all(harness_2.workspace.join("docs")).expect("docs dir");
    fs::write(harness_2.workspace.join("docs/page.md"), "# page\n").expect("page");
    fs::write(harness_2.workspace.join("docs/BUILD.bazel"), "").expect("build");
    harness_2.query.outputs.borrow_mut().push(QueryResult {
        code: Some(1i32),
        stderr: b"no such package\n".to_vec(),
        stdout: Vec::new(),
    });
    let (code_2, out_2, _) = harness_2.run(&["docs", "docs/page.md", "--output=json"]);
    assert_eq!(code_2, 2i32, "{out_2}");
    let events_2 = json_events(&out_2);
    assert_eq!(
        events_2[1]["code"],
        serde_json::json!("query_failed"),
        "{out_2}"
    );
}

#[test]
fn docs_json_launch_failure_is_launch_failed() {
    let mut harness = Harness::new("docs-launch-failed");
    harness.io_error = true;
    let (code, out, err) = harness.run(&["docs", "--output=json"]);
    assert_eq!(code, 1i32, "{out}{err}");
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(kinds[0], "command_started", "{out}");
    let operation = kinds.iter().position(|kind| *kind == "operation");
    let error = kinds.iter().position(|kind| *kind == "error");
    assert!(
        operation.expect("operation event") < error.expect("error event"),
        "{kinds:?}"
    );
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors.len(), 1, "{out}");
    assert_eq!(
        errors[0]["code"],
        serde_json::json!("launch_failed"),
        "{out}"
    );
    assert_eq!(
        errors[0]["cause"],
        serde_json::json!("tool_unavailable"),
        "{out}"
    );
    assert_eq!(kinds[kinds.len() - 1], "command_finished", "{out}");
    assert_eq!(
        events[events.len() - 1]["exit_code"],
        serde_json::json!(1i32),
        "{out}"
    );
}

#[test]
fn docs_full_disk_is_disk_full_not_bazel_failed() {
    let harness = Harness {
        bazel_code: 36,
        free_disk_bytes: Some(1 << 20i32),
        ..Harness::new("docs-disk-full")
    };
    let (code, out, err) = harness.run(&["docs", "--output=json"]);
    assert_eq!(code, 36i32, "{out}{err}");
    let events = json_events(&out);
    let errors = events_of_kind(&events, "error");
    assert_eq!(errors.len(), 1, "{out}");
    assert_eq!(errors[0]["code"], serde_json::json!("disk_full"), "{out}");
    assert_eq!(errors[0]["cause"], serde_json::json!("host"), "{out}");
    assert_eq!(errors[0]["exit_code"], serde_json::json!(36i32), "{out}");
    assert_eq!(event_codes(&events), ["disk_low", "disk_full"], "{out}");
    let finished = event(&events, "command_finished");
    assert_eq!(finished["exit_code"], serde_json::json!(36i32), "{out}");
}

#[test]
fn docs_bazel_failure_names_unit_and_pin() {
    let mut harness = Harness::new("docs-fail");
    harness.bazel_code = 3i32;
    let (code, out, _) = harness.run(&["docs", "--output=json"]);
    assert_eq!(code, 3i32, "{out}");
    let events = json_events(&out);
    let error = event(&events, "error");
    assert_eq!(error["code"], serde_json::json!("bazel_failed"), "{out}");
    assert_eq!(error["cause"], serde_json::json!("bazel"), "{out}");
    assert_eq!(error["exit_code"], serde_json::json!(3i32), "{out}");
    assert_eq!(error["phase"], serde_json::json!("execute"), "{out}");
    assert_eq!(
        error["message"], "Bazel docs build failed with exit 3 for //... (see stderr diagnostics)",
        "{out}"
    );
}

#[test]
fn docs_serve_needs_exactly_one_site_tree() {
    for rels in [&[][..], &["bazel-bin/a/site", "bazel-bin/b/site"][..]] {
        let mut harness = Harness::new("docs-serve-site-count");
        harness.raw_bep = Some(site_bep(&harness, rels));
        let (code, _, err) = harness.run(&["docs", "--serve", "--output=text"]);
        assert_eq!(code, 1i32, "{err}");
        let message = format!(
            "//... built {} docs sites; serve needs exactly one (pass a single site target)",
            rels.len()
        );
        assert_eq!(
            stderr_diagnostics(&err),
            [("serve_failed", message.as_str())],
            "{err}"
        );
    }
}

#[test]
fn docs_serve_needs_a_rendered_entry_page() {
    let mut harness = Harness::new("docs-serve-no-entry");
    harness.raw_bep = Some(site_bep(&harness, &["bazel-bin/a/site"]));
    let (code, _, err) = harness.run(&["docs", "--serve", "--output=text"]);
    assert_eq!(code, 1i32, "{err}");
    let err_3 = dx_path::posix_str(&err);
    let message = format!(
        "the built site for //... has no index.html entry page at {}",
        dx_path::posix(&harness.workspace.join("bazel-bin/a/site"))
    );
    assert_eq!(
        stderr_diagnostics(&err_3),
        [("serve_failed", message.as_str())],
        "{err_3}"
    );
}

fn serve(harness: &Harness, preview: &FakePreview, words: &[&str]) -> Served {
    let runner = harness.runner();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = execute_docs_with(
        &invocation(words),
        harness.env(&runner, &mut out, &mut err),
        preview,
    );
    Served {
        argvs: harness.build_argv.borrow().clone(),
        code,
        err: String::from_utf8(err).expect("stderr"),
        out: String::from_utf8(out).expect("stdout"),
    }
}

#[test]
fn docs_serve_previews_after_build() {
    let mut harness = Harness::new("docs-serve");
    script_site_tree(&mut harness, "bazel-bin/a/site");
    let preview = FakePreview::default();
    let run = serve(&harness, &preview, &["docs", "--serve", "--port=8080"]);
    assert_eq!(run.code, 0i32, "{}{}", run.out, run.err);
    let bound = preview.bound.borrow();
    assert_eq!(bound.len(), 1, "{bound:?}");
    assert_eq!((bound[0].0.as_str(), bound[0].1), ("127.0.0.1", 8080));
    assert_eq!(
        bound[0].2,
        harness.workspace.join("bazel-bin/a/site"),
        "the preview must serve the tree the site manifest names"
    );
    assert_eq!(
        run.out.lines().collect::<Vec<_>>(),
        [
            "Running docs build for //... (mdBook render)",
            format!(
                "Serving docs at http://127.0.0.1:8080/ ({})",
                bound[0].2.display()
            )
            .as_str(),
        ],
        "{}",
        run.out
    );
    assert_eq!(run.argvs.len(), 1, "only bazel runs: {:?}", run.argvs);
}

#[test]
fn docs_serve_binds_host_and_opens_browser() {
    let mut harness = Harness::new("docs-serve-bind");
    script_site_tree(&mut harness, "bazel-bin/a/site");
    let preview = FakePreview::default();
    let run = serve(
        &harness,
        &preview,
        &[
            "docs",
            "--serve",
            "--port=8080",
            "--host=example.test",
            "--open",
        ],
    );
    assert_eq!(run.code, 0i32, "{}{}", run.out, run.err);
    let bound = preview.bound.borrow();
    assert_eq!((bound[0].0.as_str(), bound[0].1), ("example.test", 8080));
    assert_eq!(
        run.out.lines().collect::<Vec<_>>(),
        [
            "Running docs build for //... (mdBook render)",
            format!(
                "Serving docs at http://example.test:8080/ ({})",
                bound[0].2.display()
            )
            .as_str(),
            "Opening http://example.test:8080/",
        ],
        "{}",
        run.out
    );
    assert_eq!(run.argvs.len(), 2, "{:?}", run.argvs);
    let build = &run.argvs[0];
    for setting in BAZEL_SETTINGS {
        assert!(build.contains(&setting.to_owned()), "{build:?}");
    }
    assert_eq!(
        run.argvs[1].last().map(String::as_str),
        Some("http://example.test:8080/")
    );
    assert!(
        run.argvs.iter().flatten().all(|arg| arg != "python3"),
        "no python3 may run: {:?}",
        run.argvs
    );
}

type Opened = fn() -> io::Result<ChildStatus>;

struct NoBrowser<R> {
    build: R,
    opened: Opened,
}

impl<R: Runner> Runner for NoBrowser<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        if argv.iter().any(|arg| arg == "build") {
            self.build.run(argv, cwd, env)
        } else {
            (self.opened)()
        }
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.build.vars()
    }
}

#[test]
fn docs_serve_goes_on_when_no_browser_opens() {
    let cases: [(Opened, &str); 3] = [
        (
            || Ok(ChildStatus::exited(4)),
            "browser open exited with code 4 for http://127.0.0.1:8080/",
        ),
        (
            || Ok(ChildStatus::new(None, Some(9))),
            "browser open was terminated by a signal for http://127.0.0.1:8080/",
        ),
        (
            || Err(Error::other("no opener")),
            "failed to open browser for http://127.0.0.1:8080/: no opener",
        ),
    ];
    for (opened, warning) in cases {
        let mut harness = Harness::new("docs-serve-no-browser");
        script_site_tree(&mut harness, "bazel-bin/a/site");
        let preview = FakePreview::default();
        let runner = NoBrowser {
            build: harness.runner(),
            opened,
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = execute_docs_with(
            &invocation(&["docs", "--serve", "--port=8080", "--open"]),
            harness.env(&runner, &mut out, &mut err),
            &preview,
        );
        assert_eq!(
            String::from_utf8(err).expect("stderr"),
            format!("dx: warning: {warning} (continuing preview)\n")
        );
        assert_eq!(code, 0i32, "{warning}");
        assert_eq!(preview.bound.borrow().len(), 1, "{warning}");
    }
}

struct AnnouncingPreview(mpsc::Sender<()>);

struct AnnouncingRunning(mpsc::Sender<()>);

impl PreviewServer for AnnouncingPreview {
    fn bind(&self, _: &str, _: u16, _: &Path) -> io::Result<Box<dyn RunningPreview>> {
        Ok(Box::new(AnnouncingRunning(self.0.clone())))
    }
}

impl RunningPreview for AnnouncingRunning {
    fn run(self: Box<Self>) -> io::Result<()> {
        self.0.send(()).map_err(Error::other)
    }
}

struct ForegroundBrowser<R> {
    build: R,
    serving: mpsc::Receiver<()>,
}

impl<R: Runner> Runner for ForegroundBrowser<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        if argv.iter().any(|arg| arg == "build") {
            return self.build.run(argv, cwd, env);
        }
        self.serving
            .recv_timeout(dx_test_wait::time_left())
            .map(|()| ChildStatus::exited(0))
            .map_err(Error::other)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.build.vars()
    }
}

#[test]
fn docs_serve_answers_while_the_browser_opener_is_still_running() {
    let mut harness = Harness::new("docs-serve-foreground-browser");
    script_site_tree(&mut harness, "bazel-bin/a/site");
    let (serving, served) = mpsc::channel();
    let runner = ForegroundBrowser {
        build: harness.runner(),
        serving: served,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = execute_docs_with(
        &invocation(&["docs", "--serve", "--port=8080", "--open"]),
        harness.env(&runner, &mut out, &mut err),
        &AnnouncingPreview(serving),
    );
    assert_eq!(String::from_utf8(err).expect("stderr"), "");
    assert_eq!(code, 0i32);
}

#[test]
fn docs_serve_bind_failure_is_serve_failed() {
    let mut harness = Harness::new("docs-serve-bind-fail");
    script_site_tree(&mut harness, "bazel-bin/a/site");
    let preview = FakePreview {
        bind_error: true,
        ..FakePreview::default()
    };
    let run = serve(
        &harness,
        &preview,
        &["docs", "--serve", "--port=8080", "--open", "--output=json"],
    );
    assert_eq!(run.code, 1i32, "bind failure is operational");
    let message = "failed to bind docs preview at http://127.0.0.1:8080/: address in use (port in use? retry another --port)";
    assert_eq!(
        stderr_diagnostics(&run.err),
        [(ErrorCode::ServeFailed.name(), message)],
        "{}",
        run.err
    );
    let events = json_events(&run.out);
    assert_eq!(
        event_kinds(&events),
        [
            "command_started",
            "operation",
            "operation",
            "error",
            "command_finished"
        ],
        "{}",
        run.out
    );
    assert_eq!(event(&events, "error")["message"], message, "{}", run.out);
    assert_eq!(run.argvs.len(), 1, "no browser opens: {:?}", run.argvs);
}

#[test]
fn docs_serve_run_failure_is_serve_failed() {
    let mut harness = Harness::new("docs-serve-run-fail");
    script_site_tree(&mut harness, "bazel-bin/a/site");
    let preview = FakePreview {
        run_error: true,
        ..FakePreview::default()
    };
    let run = serve(
        &harness,
        &preview,
        &["docs", "--serve", "--port=8080", "--output=json"],
    );
    assert_eq!(run.code, 1i32, "{}{}", run.out, run.err);
    let events = json_events(&run.out);
    let kinds = event_kinds(&events);
    assert_eq!(kinds[0], "command_started");
    assert_eq!(kinds[kinds.len() - 1], "command_finished");
    let error = event(&events, "error");
    assert_eq!(
        error["code"],
        serde_json::json!(ErrorCode::ServeFailed.name())
    );
}

#[test]
fn docs_serve_previews_the_built_site_tree() {
    let mut harness = Harness::new("docs-serve-foreign-tree");
    script_site_tree(&mut harness, "bazel-bin/other/site");
    let preview = FakePreview::default();
    let run = serve(
        &harness,
        &preview,
        &["docs", "//other:site", "--serve", "--output=text"],
    );
    assert_eq!(run.code, 0i32, "{}{}", run.out, run.err);
    let bound = preview.bound.borrow();
    assert_eq!(bound[0].2, harness.workspace.join("bazel-bin/other/site"));
}

#[test]
fn docs_refuses_a_cut_off_event_file() {
    for tail in [Vec::new(), vec![9, 1, 2]] {
        let mut harness = Harness::new("docs-cut-events");
        harness.raw_bep = Some(site_bep(&harness, &["bazel-bin/site"]));
        harness.unterminated_bep = true;
        harness.bep_tail = tail;
        let (code, out, err) = harness.run(&["docs", "--output=text"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(dx_path::posix_str(&err).contains("invalid_bep"), "{err}");
    }
}
