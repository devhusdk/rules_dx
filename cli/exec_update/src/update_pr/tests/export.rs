use crate::test_env;
use crate::test_env::TestEnv;
use crate::update_outdated::tests::DirFetch;
use crate::update_pr::Rules;
use crate::update_pr::pull_request::publish;
use crate::update_pr::run;
use crate::update_pr::tests::fixtures::Fixture;
use crate::update_pr::tests::fixtures::ForgeCall;
use crate::update_pr::tests::fixtures::editing;
use crate::update_pr::tests::fixtures::fixture;
use crate::update_pr::tests::fixtures::plans;
use crate::update_pr::tests::fixtures::rules;
use crate::update_pr::tests::fixtures::scope;
use dx_adopt::dependency_sets::Ecosystem;
use dx_error::DxError;
use dx_plan::args;
use dx_update::policy::Level;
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
        "cargo:serde 1.0.0 -> 2.0.0 failed the check: check failed"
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
