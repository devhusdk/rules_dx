use crate::test_env;
use crate::test_env::TestEnv;
use crate::update_outdated::tests::DirFetch;
use crate::update_pr::Rules;
use crate::update_pr::export;
use crate::update_pr::pull_request::publish;
use crate::update_pr::run;
use crate::update_pr::tests::fixtures::Fixture;
use crate::update_pr::tests::fixtures::ForgeCall;
use crate::update_pr::tests::fixtures::editing;
use crate::update_pr::tests::fixtures::fixture;
use crate::update_pr::tests::fixtures::plans;
use crate::update_pr::tests::fixtures::rules;
use crate::update_pr::tests::fixtures::scope;
use crate::update_pr::tests::fixtures::set_plans;
use dx_adopt::dependency_sets::Ecosystem;
use dx_error::DxError;
use dx_plan::args;
use dx_update::policy::Level;
use dx_update::pr::Scope;
use dx_update::pr::body;
use std::fs;
use std::path::Path;

const STALE: &str = r#"[{"number":3,"headRefName":"dx-update/npm"}]"#;

fn exporting(dir: &Path, max_prs: usize) -> Rules<'static> {
    Rules {
        export: Some(dir.to_owned()),
        max_prs,
        ..rules()
    }
}

fn record(dir: &Path, branch: &str) -> serde_json::Value {
    let text = fs::read_to_string(dir.join(branch).join("update.json")).expect("record");
    serde_json::from_str(&text).expect("json")
}

fn remote_branches(fx: &Fixture) -> String {
    dx_test_git::git_ok(
        &fx.origin,
        &fx.origin,
        &["for-each-ref", "--format=%(refname:short)"],
    )
}

#[test]
fn an_export_holds_the_whole_update_and_leaves_github_alone() {
    let fx = fixture(STALE);
    let out = dx_test_scratch::tempdir("dx-exec-update-test-export-");
    let work = fx.work.clone();
    let mut edit = editing(work.clone(), None);
    let mut step = |words: &[String]| -> Result<(), DxError> {
        edit(words)?;
        fs::write(work.join("tool.bin"), [0u8, 159, 146, 150, 10, 0])
            .map_err(|error| DxError::from_io(error.to_string(), &error))
    };
    let got = publish(
        &fx.work,
        &fx.tools,
        &plans(),
        &scope(),
        &exporting(out.path(), 5),
        &[Ecosystem::Cargo.lockfile().to_owned()],
        &mut step,
    )
    .expect("publish");
    let failed = got
        .iter()
        .filter_map(|outcome| outcome.result.as_ref().err());
    assert_eq!(failed.count(), 0);
    let group = &plans()[0];
    assert_eq!(
        record(out.path(), "dx-update/cargo"),
        serde_json::json!({
            "body": body(group, &[(Ecosystem::Cargo.lockfile().to_owned(), 1, 0)]),
            "merge": false,
            "title": group.title,
        })
    );
    let closed = record(out.path(), "dx-update/npm");
    assert!(closed["close"].is_string(), "{closed}");
    assert_eq!(
        fx.calls(),
        [ForgeCall::ListOpen {
            base: "main".to_owned()
        }]
    );
    assert_eq!(remote_branches(&fx), "main");
    let git = |args: &[&str]| dx_test_git::git_ok(&fx.work, &fx.work, args);
    let patch = out.path().join("dx-update/cargo/changes.patch");
    let _applied = git(&["apply", "--index", patch.to_str().expect("utf8")]);
    assert_eq!(
        git(&["write-tree"]),
        git(&["rev-parse", "dx-update/cargo^{tree}"])
    );
}

#[test]
fn an_export_says_whether_the_level_allows_the_merge() {
    for (automerge, merge) in [(None, false), (Some(Level::Major), true)] {
        let fx = fixture("[]");
        let out = dx_test_scratch::tempdir("dx-exec-update-test-export-");
        let rules = Rules {
            automerge,
            ..exporting(out.path(), 5)
        };
        let got = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules,
            &[],
            &mut editing(fx.work.clone(), None),
        )
        .expect("publish");
        assert_eq!(got.len(), 1);
        assert_eq!(record(out.path(), "dx-update/cargo")["merge"], merge);
    }
}

#[test]
fn an_exported_group_counts_toward_the_cap() {
    let fx = fixture("[]");
    let out = dx_test_scratch::tempdir("dx-exec-update-test-export-");
    let mut second = plans();
    "dx-update/other".clone_into(&mut second[0].branch);
    let got = publish(
        &fx.work,
        &fx.tools,
        &[plans(), second].concat(),
        &scope(),
        &exporting(out.path(), 1),
        &[],
        &mut editing(fx.work.clone(), None),
    )
    .expect("publish");
    assert_eq!(got[1].result, Ok("skipped: --max-prs=1 reached".into()));
    assert!(!out.path().join("dx-update/other").exists());
}

fn commit_at(work: &Path, parent: &str, seconds: u32, title: &str) -> String {
    let git = |args: &[&str]| dx_test_git::git_ok(work, work, args).trim().to_owned();
    let tree = git(&["rev-parse", "HEAD^{tree}"]);
    let who = format!("dx <dx@example.com> {seconds} +0000");
    let object = work.join(".git/dated-commit");
    fs::write(
        &object,
        format!("tree {tree}\nparent {parent}\nauthor {who}\ncommitter {who}\n\n{title}\n"),
    )
    .expect("write");
    git(&[
        "hash-object",
        "-t",
        "commit",
        "-w",
        object.to_str().expect("utf8"),
    ])
}

#[test]
fn a_cut_run_leaves_whole_updates_of_the_groups_that_waited_longest() {
    let sets = ["fresh", "merged", "never", "open"];
    for (day, order) in [
        (0, ["fresh", "never", "open", "merged"]),
        (1, ["merged", "never", "open", "fresh"]),
        (2, ["never", "open", "merged", "fresh"]),
    ] {
        let fx = fixture(STALE);
        let git = |args: &[&str]| dx_test_git::git_ok(&fx.work, &fx.work, args);
        let first = git(&["rev-parse", "HEAD"]).trim().to_owned();
        for (set, seconds) in [("open", 1_000_000), ("fresh", 3_000_000)] {
            let commit = commit_at(&fx.work, &first, seconds, "Update");
            let _set = git(&[
                "update-ref",
                &format!("refs/remotes/origin/dx-update/{set}"),
                &commit,
            ]);
        }
        let merged = commit_at(
            &fx.work,
            &first,
            2_000_000,
            "Update merged dependencies (#7)",
        );
        let _moved = git(&["reset", "--hard", &merged]);
        let out = dx_test_scratch::tempdir("dx-exec-update-test-export-");
        let folder = |set: &str| out.path().join("dx-update").join(set);
        let mut started: Vec<String> = Vec::new();
        let mut step = |words: &[String]| -> Result<(), DxError> {
            if words != ["check"] {
                if let Some((set, _)) = words[1].split_once(':') {
                    started.push(set.to_owned());
                    fs::write(fx.work.join(set), "new\n").expect("write");
                }
                return Ok(());
            }
            let (running, done) = started.split_last().expect("a group");
            assert!(!folder(running).exists(), "{running}");
            assert!(record(out.path(), "dx-update/npm")["close"].is_string());
            for set in done {
                assert!(record(out.path(), &format!("dx-update/{set}"))["title"].is_string());
                let patch = folder(set).join("changes.patch");
                let stat = git(&["apply", "--numstat", patch.to_str().expect("utf8")]);
                assert_eq!(stat.trim(), format!("1\t0\t{set}"));
            }
            Ok(())
        };
        let rules = Rules {
            day,
            ..exporting(out.path(), 5)
        };
        let scope = Scope::new(sets.into_iter().chain(["npm"]).map(str::to_owned).collect());
        let outcomes = publish(
            &fx.work,
            &fx.tools,
            &set_plans(&sets),
            &scope,
            &rules,
            &[],
            &mut step,
        )
        .expect("publish");
        assert!(outcomes.iter().all(|outcome| outcome.result.is_ok()));
        assert_eq!(started, order, "day {day}");
    }
}

#[test]
fn an_export_cut_while_the_patch_is_written_leaves_no_record() {
    let out = dx_test_scratch::tempdir("dx-exec-update-test-export-");
    let cut = |args: &[&str]| -> Result<String, DxError> {
        let file = args
            .iter()
            .find_map(|arg| arg.strip_prefix("--output="))
            .expect("an output file");
        fs::write(file, "diff --git").expect("write");
        Err(DxError::failure("killed"))
    };
    let branch = "dx-update/cargo";
    let record = serde_json::json!({ "title": "Update" });
    let result = export::update(out.path(), &cut, (branch, "HEAD"), &record);
    assert_eq!(result, Err(DxError::failure("killed")));
    let folder = out.path().join(branch);
    assert!(folder.join("changes.patch").exists());
    assert!(!folder.join("update.json").exists());
}

#[test]
fn a_failed_check_exports_nothing() {
    let fx = fixture("[]");
    let out = dx_test_scratch::tempdir("dx-exec-update-test-export-");
    let got = publish(
        &fx.work,
        &fx.tools,
        &plans(),
        &scope(),
        &exporting(out.path(), 5),
        &[],
        &mut editing(fx.work.clone(), Some("check")),
    )
    .expect("publish");
    let error = got[0].result.as_ref().expect_err("a failed check");
    assert_eq!(
        error.message(),
        "the check fails without the updates: check failed"
    );
    assert!(!out.path().join("dx-update").exists());
}

#[test]
fn an_export_directory_outside_the_workspace_is_required() {
    let harness = TestEnv::new("update-pr-export");
    let inside = harness.workspace.join("out");
    for dir in ["out", inside.to_str().expect("utf8")] {
        let fx = fixture("[]");
        let words = ["update", "--pr", &format!("--export={dir}")].map(str::to_owned);
        let invocation = args::parse(&words).expect("parse");
        let runner = TestEnv::runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(
            &invocation,
            harness.env(&runner, &mut out, &mut err),
            &DirFetch(harness.temp.join("registry")),
            &fx.tools,
            &test_env::dispatch,
        );
        let err = String::from_utf8_lossy(&err);
        assert_eq!(code, 2i32, "{err}");
        assert!(err.contains(&format!("--export={dir}")), "{err}");
        assert!(fx.calls().is_empty(), "{:?}", fx.calls());
    }
}
