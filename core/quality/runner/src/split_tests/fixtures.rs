use super::tools::TAPLO;
use quality_exec::quoted_parent_dirs;
use quality_exec::schema::{Capture, FILE_DIRS, FILES, Plan, Run, SCRATCH};
use quality_result::decode_validated;
use quality_result::proto::QualityResult;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) struct Fixture {
    pub(super) _dir: dx_test_scratch::TempDir,
    pub(super) plan: PathBuf,
    pub(super) request: PathBuf,
    pub(super) root: PathBuf,
}

pub(super) struct Tool {
    pub(super) class: &'static str,
    pub(super) file: &'static str,
    pub(super) id: &'static str,
}

pub(super) struct FixRoute {
    pub(super) accept: &'static [i32],
    pub(super) capability: &'static str,
    pub(super) class: &'static str,
    pub(super) file: &'static str,
    pub(super) id: &'static str,
    pub(super) quiet_stderr: bool,
}

pub(super) struct Upstream {
    pub(super) capability: &'static str,
    pub(super) class: &'static str,
    pub(super) file: &'static str,
    pub(super) id: &'static str,
    pub(super) log: &'static str,
    pub(super) source: &'static str,
    pub(super) tool_files: &'static [(&'static str, &'static str)],
}

pub(super) fn tool_request(
    tool: &Tool,
    capability: &str,
    text: &str,
) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
    let dir = dx_test_scratch::tempdir("split");
    let root = dir.path().to_path_buf();
    let source = root.join(tool.file);
    fs::create_dir_all(source.parent().unwrap()).unwrap();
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

pub(super) fn batched_fixture(tool: &Tool, capability: &str, files: &[(&str, &str)]) -> Fixture {
    let (dir, root, request) = tool_request(tool, capability, "");
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
    let mut sources = Vec::new();
    for &(rel, text) in files {
        let source = root.join(rel);
        fs::create_dir_all(source.parent().unwrap()).unwrap();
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

pub(super) fn batch_args(fixture: &Fixture, rels: &[&str]) -> Vec<String> {
    let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
    let files: Vec<PathBuf> = rels
        .iter()
        .map(|rel| PathBuf::from(scratch_path(SCRATCH, rel)))
        .collect();
    let dirs = quoted_parent_dirs(files.iter().map(PathBuf::as_path)).unwrap_or_default();
    let mut args = Vec::new();
    for arg in check_argv(&planned).iter().skip(1) {
        if arg == FILES {
            args.extend(files.iter().map(|file| file.to_str().unwrap().to_owned()));
        } else {
            args.push(arg.replace(FILE_DIRS, &dirs));
        }
    }
    args
}

pub(super) fn scratch_path(root: &str, rel: &str) -> String {
    Path::new(rel)
        .components()
        .fold(PathBuf::from(root), |path, part| path.join(part))
        .to_str()
        .unwrap()
        .to_owned()
}

pub(super) fn joined(rel: &str) -> String {
    Path::new(SCRATCH).join(rel).to_str().unwrap().to_owned()
}

pub(super) fn check_argv(planned: &Plan) -> Vec<String> {
    planned.stages[0]
        .checks
        .first()
        .map(|step| step.command.argv.clone())
        .unwrap_or_default()
}

pub(super) fn edited(request: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(request).unwrap()).unwrap();
    edit(&mut doc);
    fs::write(request, serde_json::to_vec(&doc).unwrap()).unwrap();
}

pub(super) fn planned_from(root: &Path, request: &Path) -> (PathBuf, Plan) {
    let plan_path = root.join("plan.json");
    plan(request.to_str().unwrap(), plan_path.to_str().unwrap()).unwrap();
    let planned = Plan::from_json(&fs::read(&plan_path).unwrap()).unwrap();
    (plan_path, planned)
}

pub(super) fn run(args: Vec<String>, code: i32, stderr: Vec<u8>) -> Run {
    Run {
        args,
        code: Some(code),
        stderr,
        ..Run::default()
    }
}

pub(super) fn step_run(planned: &Plan, step: usize, code: i32) -> Run {
    let stage = &planned.stages[0];
    let check = &stage.checks[step];
    Run {
        batch: check.files.clone().unwrap_or_else(|| stage.files.clone()),
        step: u64::try_from(step).unwrap(),
        ..run(check.command.argv[1..].to_vec(), code, Vec::new())
    }
}

pub(super) fn capture(runs: Vec<Run>) -> Capture {
    Capture {
        runs,
        ..Capture::default()
    }
}

pub(super) fn fixture(capability: &str, text: &str) -> Fixture {
    tool_fixture(&TAPLO, capability, text)
}

pub(super) fn tool_fixture(tool: &Tool, capability: &str, text: &str) -> Fixture {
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

pub(super) fn staged_args(fixture: &Fixture) -> Vec<String> {
    tool_staged_args(fixture, &TAPLO)
}

pub(super) fn staged_run(fixture: &Fixture, code: i32, stderr: Vec<u8>) -> Run {
    Run {
        batch: vec![TAPLO.file.to_owned()],
        ..run(staged_args(fixture), code, stderr)
    }
}

pub(super) fn tool_staged_args(fixture: &Fixture, tool: &Tool) -> Vec<String> {
    let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
    let file = scratch_path(SCRATCH, tool.file);
    check_argv(&planned)
        .iter()
        .skip(1)
        .map(|arg| {
            if arg == FILES {
                file.clone()
            } else {
                arg.clone()
            }
        })
        .collect()
}

pub(super) fn parsed(fixture: &Fixture, capture: &Capture) -> Result<QualityResult, String> {
    let utf8 = |path: &Path| path.to_str().map(str::to_owned).ok_or("path is not UTF-8");
    let capture_path = fixture.root.join("capture.json");
    fs::write(&capture_path, capture.to_json()).map_err(|error| error.to_string())?;
    let out = fixture.root.join("result.pb");
    parse(
        &utf8(&fixture.request)?,
        &parse_plan_of(&utf8(&fixture.plan)?),
        &utf8(&capture_path)?,
        &utf8(&out)?,
        Some("core"),
    )?;
    let bytes = fs::read(out).map_err(|error| error.to_string())?;
    decode_validated(&bytes).map_err(|error| error.to_string())
}

pub(super) fn request_flags(request: &str) -> Vec<String> {
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(request).unwrap()).unwrap();
    let lists = doc
        .as_object_mut()
        .and_then(|fields| fields.remove("lists"))
        .unwrap_or_else(|| json!({}));
    let mut flags = vec![format!("--json={doc}")];
    for (name, text) in lists.as_object().unwrap() {
        flags.push(format!("--list={name}"));
        flags.extend(
            text.as_str()
                .unwrap()
                .lines()
                .map(|line| format!("--line={line}")),
        );
    }
    flags
}

pub(super) fn parse_plan_of(plan: &str) -> String {
    Path::new(plan)
        .with_extension("parse.json")
        .to_str()
        .unwrap()
        .to_owned()
}

pub(super) fn plan(request: &str, output: &str) -> Result<(), String> {
    let mut args = vec![
        "--output".to_owned(),
        output.to_owned(),
        "--parse-plan".to_owned(),
        parse_plan_of(output),
    ];
    args.extend(request_flags(request));
    crate::split::plan_args(&args)
}

pub(super) fn parse(
    request: &str,
    parse_plan: &str,
    capture: &str,
    output: &str,
    shard: Option<&str>,
) -> Result<(), String> {
    let mut args = vec![
        "--output".to_owned(),
        output.to_owned(),
        "--capture".to_owned(),
        capture.to_owned(),
        "--parse-plan".to_owned(),
        parse_plan.to_owned(),
    ];
    if let Some(name) = shard {
        args.extend(["--shard".to_owned(), name.to_owned()]);
    }
    args.extend(request_flags(request));
    crate::split::parse_args(&args)
}
