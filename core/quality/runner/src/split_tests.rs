use super::{parse, plan};
use alloc::collections::BTreeMap;
use quality_exec::schema::{Capture, Convergence, FILES, Plan, Run, SCRATCH};
use quality_result::decode_validated;
use quality_result::proto::QualityResult;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

struct Fixture {
    _dir: dx_test_scratch::TempDir,
    plan: PathBuf,
    request: PathBuf,
    root: PathBuf,
}

struct Tool {
    class: &'static str,
    file: &'static str,
    id: &'static str,
}

const TYPOS: Tool = Tool {
    class: "text",
    file: "a.txt",
    id: "typos",
};

const TAPLO: Tool = Tool {
    class: "toml",
    file: "a.toml",
    id: "taplo",
};

fn request(capability: &str, text: &str) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
    tool_request(&TAPLO, capability, text)
}

fn tool_request(
    tool: &Tool,
    capability: &str,
    text: &str,
) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
    let dir = dx_test_scratch::scratch("split").unwrap();
    let root = dir.path().to_path_buf();
    let source = root.join(tool.file);
    fs::write(&source, text).unwrap();
    let request = root.join("request.json");
    let doc = json!({
        "schema_version": 1i32,
        "producer": "//pkg:src",
        "capability": capability,
        "scratch_parent": root.join("scratch").to_str().unwrap(),
        "stages": [{"tool": tool.id, "classes": [tool.class], "sources": [tool.file]}],
        "sources": [{"workspace": tool.file, "exec": source.to_str().unwrap()}],
        "tools": {tool.id: {"binary": format!("external/{0}/{0}", tool.id), "files": [], "env": [], "upstream": []}},
    });
    fs::write(&request, serde_json::to_vec(&doc).unwrap()).unwrap();
    fs::create_dir_all(root.join("scratch")).unwrap();
    (dir, root, request)
}

fn batched_fixture(tool: &Tool, capability: &str, files: &[(&str, &str)]) -> Fixture {
    let (dir, root, request) = tool_request(tool, capability, "");
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
    let mut sources = Vec::new();
    for &(rel, text) in files {
        let source = root.join(rel);
        fs::write(&source, text).unwrap();
        sources.push(json!({"workspace": rel, "exec": source.to_str().unwrap()}));
    }
    doc["sources"] = json!(sources);
    doc["stages"][0]["sources"] = json!(files.iter().map(|pair| pair.0).collect::<Vec<_>>());
    fs::write(&request, serde_json::to_vec(&doc).unwrap()).unwrap();
    let plan_path = root.join("plan.json");
    plan(request.to_str().unwrap(), plan_path.to_str().unwrap()).unwrap();
    Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    }
}

fn batch_args(fixture: &Fixture, rels: &[&str]) -> Vec<String> {
    let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
    let mut args = Vec::new();
    for arg in planned.stages[0].check.argv.iter().skip(1) {
        if arg == FILES {
            args.extend(
                rels.iter()
                    .map(|rel| Path::new(SCRATCH).join(rel).to_str().unwrap().to_owned()),
            );
        } else {
            args.push(arg.clone());
        }
    }
    args
}

fn run(args: Vec<String>, code: i32, stderr: Vec<u8>) -> Run {
    let mut captured = Run::default();
    captured.args = args;
    captured.code = Some(code);
    captured.stderr = stderr;
    captured
}

fn capture(runs: Vec<Run>) -> Capture {
    let mut captured = Capture::default();
    captured.runs = runs;
    captured
}

fn fixture(capability: &str, text: &str) -> Fixture {
    tool_fixture(&TAPLO, capability, text)
}

fn tool_fixture(tool: &Tool, capability: &str, text: &str) -> Fixture {
    let (dir, root, request) = tool_request(tool, capability, text);
    let plan_path = root.join("plan.json");
    plan(request.to_str().unwrap(), plan_path.to_str().unwrap()).unwrap();
    Fixture {
        _dir: dir,
        plan: plan_path,
        request,
        root,
    }
}

fn staged_args(fixture: &Fixture) -> Vec<String> {
    tool_staged_args(fixture, &TAPLO)
}

fn tool_staged_args(fixture: &Fixture, tool: &Tool) -> Vec<String> {
    let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
    let staged = Path::new(SCRATCH)
        .join(tool.file)
        .to_str()
        .unwrap()
        .to_owned();
    planned.stages[0]
        .check
        .argv
        .iter()
        .skip(1)
        .map(|arg| {
            if arg == FILES {
                staged.clone()
            } else {
                arg.clone()
            }
        })
        .collect()
}

fn parsed(fixture: &Fixture, capture: &Capture) -> Result<QualityResult, String> {
    let utf8 = |path: &Path| path.to_str().map(str::to_owned).ok_or("path is not UTF-8");
    let capture_path = fixture.root.join("capture.json");
    fs::write(&capture_path, capture.to_json()).map_err(|error| error.to_string())?;
    let out = fixture.root.join("result.pb");
    parse(
        &utf8(&fixture.request)?,
        &utf8(&capture_path)?,
        &utf8(&out)?,
        Some("core"),
    )
    .map_err(|error| error.to_string())?;
    let bytes = fs::read(out).map_err(|error| error.to_string())?;
    decode_validated(&bytes).map_err(|error| error.to_string())
}

#[test]
fn plan_holds_no_workspace_scratch_or_version() {
    let fixture = fixture("format", "a=1\n");
    let text = fs::read_to_string(&fixture.plan).unwrap();
    let planned = Plan::from_json(text.as_bytes()).unwrap();
    let root = fixture.root.to_str().unwrap();
    let mut commands = vec![&planned.stages[0].check];
    commands.extend(planned.stages[0].fix.as_ref().map(|fix| &fix.command));
    for command in commands {
        for arg in command
            .argv
            .iter()
            .chain(command.env.iter().map(|pair| &pair.1))
        {
            assert!(!arg.contains(root), "{arg} holds the test root");
            assert!(!Path::new(arg).is_absolute(), "{arg} is absolute");
        }
    }
    assert!(planned.stages[0].check.argv.contains(&FILES.to_owned()));
    let mut keyless = planned;
    keyless.sources = BTreeMap::new();
    let keyed = keyless.to_json();
    assert!(!keyed.contains("scratch\""), "{keyed}");
    assert!(
        !keyed.contains(
            &serde_json::to_string(root)
                .unwrap()
                .trim_matches('"')
                .to_owned()
        ),
        "{keyed}"
    );
    assert!(!text.contains(env!("CARGO_PKG_VERSION")), "{text}");
}

#[test]
fn parse_reports_the_captured_check() {
    let fixture = fixture("format", "a=1\n");
    let staged = Path::new(SCRATCH).join("a.toml");
    let stderr = format!(
        "ERROR taplo:format_files: the file is not properly formatted path=\"{}\"\n",
        staged.display()
    );
    let mut capture = capture(vec![
        run(staged_args(&fixture), 1i32, stderr.into_bytes()),
        run(staged_args(&fixture), 0i32, Vec::new()),
    ]);
    capture.changed = [("a.toml".to_owned(), "a = 1\n".to_owned())].into();
    capture.convergence = Convergence::Stable;
    capture.rounds = 1;
    let result = parsed(&fixture, &capture).unwrap();
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(result.initial_diagnostics[0].path, "a.toml");
    assert_eq!(result.terminal_diagnostics, Vec::new());
    assert_eq!(result.replacements.len(), 1);
}

#[test]
fn jsonnet_and_typst_tools_plan_and_parse_a_clean_check() {
    let cases = [
        (
            Tool {
                class: "jsonnet",
                file: "a.jsonnet",
                id: "jsonnetfmt",
            },
            "format",
        ),
        (
            Tool {
                class: "jsonnet",
                file: "a.jsonnet",
                id: "jsonnet_lint",
            },
            "lint",
        ),
        (
            Tool {
                class: "typst",
                file: "a.typ",
                id: "typstyle",
            },
            "format",
        ),
    ];
    for (tool, capability) in cases {
        let fixture = tool_fixture(&tool, capability, "{}\n");
        let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
        assert_eq!(planned.stages.len(), 1, "{}", tool.id);
        assert_eq!(planned.stages[0].tool, tool.id);
        let mut clean = capture(vec![run(
            tool_staged_args(&fixture, &tool),
            0i32,
            Vec::new(),
        )]);
        clean.convergence = Convergence::Stable;
        clean.rounds = 1;
        let result = parsed(&fixture, &clean).unwrap();
        assert_eq!(result.initial_diagnostics, Vec::new(), "{}", tool.id);
        assert_eq!(result.replacements, Vec::new(), "{}", tool.id);
    }
}

#[test]
fn parse_rejects_a_capture_for_other_arguments() {
    let fixture = fixture("lint", "a = 1\n");
    let capture = capture(vec![run(vec!["lint".to_owned()], 0i32, Vec::new())]);
    let error = parsed(&fixture, &capture).unwrap_err();
    assert!(error.contains("where the parser expects"), "{error}");
}

#[test]
fn parse_rejects_an_unparsed_run() {
    let fixture = fixture("lint", "a = 1\n");
    let clean = run(staged_args(&fixture), 0i32, Vec::new());
    let capture = capture(vec![clean.clone(), clean]);
    let error = parsed(&fixture, &capture).unwrap_err();
    assert!(error.contains("was never parsed"), "{error}");
}

#[test]
fn plan_refuses_a_typecheck_shard() {
    let (_dir, root, request) = request("typecheck", "a = 1\n");
    let output = root.join("plan.json");
    let error = plan(request.to_str().unwrap(), output.to_str().unwrap()).unwrap_err();
    assert!(
        error.to_string().contains("taplo has no split plan"),
        "{error}"
    );
    assert!(!output.exists());
}

#[test]
fn split_flags_name_what_is_missing() {
    assert_eq!(
        super::plan_args(&["--request".to_owned()]),
        Err("--request needs a value".to_owned())
    );
    assert_eq!(
        super::parse_args(&["--request".to_owned(), "r".to_owned()]),
        Err("missing --capture".to_owned())
    );
    assert_eq!(
        super::plan_args(&["--bogus".to_owned()]),
        Err("unknown argument --bogus".to_owned())
    );
}

#[test]
fn batched_tools_plan_a_check_budget() {
    let budget = u64::try_from(quality_adapter::commands::ARGV_BATCH_BUDGET).unwrap();
    for (id, class, file, capability) in [
        ("buildifier", "starlark", "BUILD.bazel", "format"),
        ("buildifier", "starlark", "BUILD.bazel", "lint"),
        ("keep_sorted", "text", "a.txt", "lint"),
        ("typos", "text", "a.txt", "lint"),
    ] {
        let tool = Tool { class, file, id };
        let fixture = tool_fixture(&tool, capability, "x = 1\n");
        let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
        assert_eq!(planned.stages[0].check_budget, Some(budget), "{id}");
        assert!(planned.stages[0].check.argv.contains(&FILES.to_owned()), "{id}");
    }
    let single = fixture("format", "a = 1\n");
    let planned = Plan::from_json(&fs::read(&single.plan).unwrap()).unwrap();
    assert_eq!(planned.stages[0].check_budget, None);
}

#[test]
fn parse_replays_the_batches_exec_ran() {
    let fixture = batched_fixture(&TYPOS, "lint", &[("a.txt", "the\n"), ("b.txt", "teh\n")]);
    let staged = Path::new(SCRATCH).join("b.txt");
    let typo = json!({
        "type": "typo",
        "path": staged.to_str().unwrap(),
        "line_num": 1i32,
        "byte_offset": 0i32,
        "typo": "teh",
        "corrections": ["the"],
    });
    let mut second = run(batch_args(&fixture, &["b.txt"]), 2i32, Vec::new());
    second.stdout = format!("{typo}\n").into_bytes();
    let mut split = capture(vec![
        run(batch_args(&fixture, &["a.txt"]), 0i32, Vec::new()),
        second,
    ]);
    split.convergence = Convergence::Stable;
    split.rounds = 1;
    let result = parsed(&fixture, &split).unwrap();
    let paths: Vec<&str> = result
        .initial_diagnostics
        .iter()
        .map(|found| found.path.as_str())
        .collect();
    assert_eq!(paths, vec!["b.txt"]);
    let mut whole = capture(vec![run(
        batch_args(&fixture, &["a.txt", "b.txt"]),
        0i32,
        Vec::new(),
    )]);
    whole.convergence = Convergence::Stable;
    whole.rounds = 1;
    assert_eq!(parsed(&fixture, &whole).unwrap().initial_diagnostics, Vec::new());
}

#[test]
fn parse_rejects_a_batch_that_checks_none_of_the_files() {
    let fixture = batched_fixture(&TYPOS, "lint", &[("a.txt", "the\n"), ("b.txt", "the\n")]);
    let mut stray = capture(vec![run(batch_args(&fixture, &["c.txt"]), 0i32, Vec::new())]);
    stray.convergence = Convergence::Stable;
    stray.rounds = 1;
    let error = parsed(&fixture, &stray).unwrap_err();
    assert!(error.contains("checks none of the next files"), "{error}");
}
