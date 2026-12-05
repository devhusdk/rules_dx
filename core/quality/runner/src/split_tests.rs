use super::{parse, plan};
use alloc::collections::BTreeMap;
use quality_exec::schema::{Capture, Convergence, FILES, Plan, Run, SCRATCH};
use quality_result::decode_validated;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

struct Fixture {
    _dir: dx_test_scratch::TempDir,
    plan: PathBuf,
    request: PathBuf,
    root: PathBuf,
}

fn request(capability: &str, text: &str) -> (dx_test_scratch::TempDir, PathBuf, PathBuf) {
    let dir = dx_test_scratch::scratch("split").unwrap();
    let root = dir.path().to_path_buf();
    let source = root.join("a.toml");
    fs::write(&source, text).unwrap();
    let request = root.join("request.json");
    let doc = json!({
        "schema_version": 1,
        "producer": "//pkg:toml",
        "capability": capability,
        "scratch_parent": root.join("scratch").to_str().unwrap(),
        "stages": [{"tool": "taplo", "classes": ["toml"], "sources": ["a.toml"]}],
        "sources": [{"workspace": "a.toml", "exec": source.to_str().unwrap()}],
        "tools": {"taplo": {"binary": "external/taplo/taplo", "files": [], "env": [], "upstream": []}},
    });
    fs::write(&request, serde_json::to_vec(&doc).unwrap()).unwrap();
    fs::create_dir_all(root.join("scratch")).unwrap();
    (dir, root, request)
}

fn fixture(capability: &str, text: &str) -> Fixture {
    let (dir, root, request) = request(capability, text);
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
    let planned = Plan::from_json(&fs::read(&fixture.plan).unwrap()).unwrap();
    let staged = Path::new(SCRATCH)
        .join("a.toml")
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

fn parsed(
    fixture: &Fixture,
    capture: &Capture,
) -> Result<quality_result::proto::QualityResult, String> {
    let capture_path = fixture.root.join("capture.json");
    fs::write(&capture_path, capture.to_json()).unwrap();
    let out = fixture.root.join("result.pb");
    parse(
        fixture.request.to_str().unwrap(),
        capture_path.to_str().unwrap(),
        out.to_str().unwrap(),
        Some("core"),
    )
    .map_err(|error| error.to_string())?;
    Ok(decode_validated(&fs::read(out).unwrap()).unwrap())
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
    let keyed = Plan {
        sources: BTreeMap::new(),
        ..planned
    }
    .to_json();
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
    let capture = Capture {
        changed: [("a.toml".to_owned(), "a = 1\n".to_owned())].into(),
        convergence: Convergence::Stable,
        rounds: 1,
        runs: vec![
            Run {
                args: staged_args(&fixture),
                code: Some(1),
                optional: false,
                stderr: format!(
                    "ERROR taplo:format_files: the file is not properly formatted path=\"{}\"\n",
                    staged.display()
                )
                .into_bytes(),
                stdout: Vec::new(),
            },
            Run {
                args: staged_args(&fixture),
                code: Some(0),
                optional: false,
                stderr: Vec::new(),
                stdout: Vec::new(),
            },
        ],
    };
    let result = parsed(&fixture, &capture).unwrap();
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(result.initial_diagnostics[0].path, "a.toml");
    assert!(result.terminal_diagnostics.is_empty());
    assert_eq!(result.replacements.len(), 1);
}

#[test]
fn parse_rejects_a_capture_for_other_arguments() {
    let fixture = fixture("lint", "a = 1\n");
    let capture = Capture {
        runs: vec![Run {
            args: vec!["lint".to_owned()],
            code: Some(0),
            ..Run::default()
        }],
        ..Capture::default()
    };
    let error = parsed(&fixture, &capture).unwrap_err();
    assert!(error.contains("where the parser expects"), "{error}");
}

#[test]
fn parse_rejects_an_unparsed_run() {
    let fixture = fixture("lint", "a = 1\n");
    let clean = Run {
        args: staged_args(&fixture),
        code: Some(0),
        ..Run::default()
    };
    let capture = Capture {
        runs: vec![clean.clone(), clean],
        ..Capture::default()
    };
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
