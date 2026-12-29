use super::harness::assert_unchanged;
use super::harness::read;
use crate::test_support::Harness;
use crate::test_support::event_kinds;
use crate::test_support::json_events;
use alloc::collections::BTreeMap;
use core::cell::RefCell;
use dx_plan::args;
use std::io;
use std::path::Path;
use std::path::PathBuf;

const GO_MOD: &str = "module example.com/m\n\ngo 1.22\n\nrequire github.com/google/go-cmp v0.6.0\n";
const GO_SUM: &str = "github.com/google/go-cmp v0.6.0 h1:abc=\n";
const GO_FILES: [(&str, &str); 4] = [
    (
        "MODULE.bazel",
        "bazel_dep(name = \"rules_go\", version = \"0.50.1\")\ngo_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//third_party/go:go.mod\")\n",
    ),
    ("third_party/go/go.mod", GO_MOD),
    ("third_party/go/go.sum", GO_SUM),
    ("tools/go.mod", GO_MOD),
];
const GO_UPDATE: [&str; 5] = [
    "update",
    "go:github.com/google/go-cmp",
    "v0.7.0",
    "--apply",
    "--verbose",
];
type Launch = (Vec<String>, PathBuf, Vec<(String, String)>);
struct GoRunner {
    code: Option<i32>,
    launches: RefCell<Vec<Launch>>,
    scratch: RefCell<Option<PathBuf>>,
    writes: Vec<(&'static str, String)>,
}
impl GoRunner {
    fn new(code: Option<i32>, writes: &[(&'static str, &str)]) -> Self {
        Self {
            code,
            launches: RefCell::default(),
            scratch: RefCell::default(),
            writes: writes
                .iter()
                .map(|entry| (entry.0, entry.1.to_owned()))
                .collect(),
        }
    }
}
impl dx_process::Runner for GoRunner {
    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        self.launches.borrow_mut().push((
            argv.to_vec(),
            cwd.to_path_buf(),
            env.iter()
                .map(|pair| (pair.0.to_owned(), pair.1.to_owned()))
                .collect(),
        ));
        let at = argv.iter().position(|arg| arg == "-C").expect("-C");
        let out = PathBuf::from(&argv[at + 1]);
        for entry in &self.writes {
            dx_atomic_fs::write_dx_file(&out.join(entry.0), entry.1.as_bytes())?;
        }
        *self.scratch.borrow_mut() = out.parent().map(Path::to_path_buf);
        Ok(dx_process::ChildStatus::new(self.code, None))
    }
}

fn go_harness(name: &str) -> Harness {
    let harness = Harness::new(name);
    for (rel, text) in GO_FILES {
        harness.write_source(rel, text);
    }
    harness
}

fn run_go(harness: &Harness, runner: &GoRunner, words: &[&str]) -> (i32, String, String) {
    let words_2: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    let invocation = args::parse(&words_2).expect("parse");
    harness.execute_with(&invocation, runner)
}

#[test]
fn consumer_go_set_widens_require_and_refreshes_go_sum_in_a_scratch_dir() {
    let harness = go_harness("update-consumer-go");
    let runner = GoRunner::new(
        Some(0i32),
        &[
            ("go.sum", "new sums\n"),
            ("go.mod", &GO_MOD.replace("v0.6.0", "v0.7.0")),
        ],
    );
    let (code, out, err) = run_go(&harness, &runner, &GO_UPDATE);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains(
            "refreshed go via `dx update --apply go` automatically (third_party/go/go.sum regenerated)"
        ),
        "{out}"
    );
    assert_eq!(
        read(&harness, "third_party/go/go.mod"),
        GO_MOD.replace("v0.6.0", "v0.7.0")
    );
    assert_eq!(read(&harness, "third_party/go/go.sum"), "new sums\n");
    assert_unchanged(&harness, &[("tools/go.mod", GO_MOD), GO_FILES[0]]);
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    let launch = &launches[0];
    let argv = &launch.0;
    let cwd = &launch.1;
    let env = &launch.2;
    let at = argv.iter().position(|arg| arg == "-C").expect("-C");
    assert!(
        argv[..at]
            .iter()
            .any(|arg| arg == "@rules_dx//go/private/tools:go"),
        "{argv:?}"
    );
    assert_eq!(argv[at + 2..], ["mod", "download", "all"], "{argv:?}");
    let out_dir = PathBuf::from(&argv[at + 1]);
    assert!(out_dir.ends_with("out"));
    assert!(!out_dir.starts_with(&harness.workspace));
    assert_eq!(cwd, &harness.workspace);
    let env_2: BTreeMap<&str, &str> = env
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_str()))
        .collect();
    assert_eq!(env_2["GOENV"], "off");
    assert_eq!(env_2["GOWORK"], "off");
    assert_eq!(env_2["GOTOOLCHAIN"], "local");
    let scratch = out_dir.parent().expect("scratch");
    for key in ["GOMODCACHE", "GOPATH", "GOCACHE"] {
        assert!(Path::new(env_2[key]).starts_with(scratch), "{key}");
    }
    assert!(!scratch.exists(), "scratch must be removed");
}

#[test]
fn consumer_go_set_names_no_lock_when_none_changed() {
    let harness = go_harness("update-consumer-go-same-sum");
    let widened = GO_MOD.replace("v0.6.0", "v0.7.0");
    let sum = read(&harness, "third_party/go/go.sum");
    let runner = GoRunner::new(Some(0i32), &[("go.sum", &sum), ("go.mod", &widened)]);
    let (code, out, err) = run_go(&harness, &runner, &GO_UPDATE);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(out.contains("automatically\n"), "{out}");
}

#[test]
fn consumer_go_set_json_reports_the_refresh() {
    let harness = go_harness("update-consumer-go-json");
    let runner = GoRunner::new(
        Some(0i32),
        &[
            ("go.sum", "new sums\n"),
            ("go.mod", &GO_MOD.replace("v0.6.0", "v0.7.0")),
        ],
    );
    let (code, out, err) = run_go(
        &harness,
        &runner,
        &[
            "update",
            "go:github.com/google/go-cmp",
            "v0.7.0",
            "--apply",
            "--output=json",
        ],
    );
    assert_eq!(code, 0i32, "{out}{err}");
    let events = json_events(&out);
    let kinds = event_kinds(&events);
    assert_eq!(
        kinds,
        ["command_started", "notice", "notice", "command_finished"],
        "{out}"
    );
    assert_eq!(read(&harness, "third_party/go/go.sum"), "new sums\n");
}

#[test]
fn consumer_go_set_refusals_write_nothing_and_launch_nothing() {
    let harness = go_harness("update-consumer-go-refuse");
    let runner = GoRunner::new(Some(0i32), &[("go.sum", "new sums\n")]);
    let words = [
        "update",
        "go:github.com/google/go-cmp",
        "v0.7.0",
        "--apply",
        "--offline",
    ];
    let (code, out, err) = run_go(&harness, &runner, &words);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        format!("{out}{err}").contains("offline_required"),
        "{out}{err}"
    );
    assert_unchanged(&harness, &GO_FILES);
    assert!(runner.launches.borrow().is_empty());
}

#[test]
fn consumer_go_set_failed_refresh_keeps_the_widen_and_go_sum() {
    for (name, code, writes, want) in [
        (
            "exit",
            Some(1i32),
            vec![("go.sum", "new sums\n")],
            "go exited 1",
        ),
        (
            "mod",
            Some(0i32),
            vec![("go.sum", "new sums\n"), ("go.mod", "module changed\n")],
            "go changed go.mod",
        ),
    ] {
        let harness = go_harness(&format!("update-consumer-go-fail-{name}"));
        let runner = GoRunner::new(code, &writes);
        let (status, out, err) = run_go(&harness, &runner, &GO_UPDATE);
        assert_eq!(status, 1i32, "{name}: {out}{err}");
        assert!(err.contains(want), "{name}: {err}");
        assert!(
            err.contains(
                "widen kept in third_party/go/go.mod; run `dx update --apply go` to lock it"
            ) && err.contains("run `go mod tidy` in third_party/go first"),
            "{name}: {err}"
        );
        assert!(!format!("{out}{err}").contains("and refreshed"), "{name}");
        assert_eq!(
            read(&harness, "third_party/go/go.mod"),
            GO_MOD.replace("v0.6.0", "v0.7.0")
        );
        assert_unchanged(
            &harness,
            &[("third_party/go/go.sum", GO_SUM), ("tools/go.mod", GO_MOD)],
        );
        let scratch = runner.scratch.borrow().clone().expect("launched");
        assert!(!scratch.exists(), "{name}: scratch must be removed");
    }
}

#[test]
fn consumer_go_set_json_reports_a_failed_refresh() {
    let harness = go_harness("update-consumer-go-json-fail");
    let runner = GoRunner::new(Some(1i32), &[]);
    let (code, out, _) = run_go(
        &harness,
        &runner,
        &[
            "update",
            "go:github.com/google/go-cmp",
            "v0.7.0",
            "--apply",
            "--output=json",
        ],
    );
    assert_eq!(code, 1i32, "{out}");
    assert_eq!(
        event_kinds(&json_events(&out)),
        ["command_started", "notice", "error", "command_finished"],
        "{out}"
    );
    assert_unchanged(&harness, &[("third_party/go/go.sum", GO_SUM)]);
}
