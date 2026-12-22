use std::thread;

use dx_shipped_configs::SHIPPED_CONFIGS;
use dx_test_scratch::{TempDir, read_file, tempdir, write};

use super::*;
use crate::render_tests::policy_in;

const DX_TOML: &str = "";
const RUFF_BASE: &str = ".cache/dx/config/ruff/base.toml";

fn sync_with(root: &Path, families: &[&str], count: &mut usize) -> Result<SyncReport, SyncError> {
    let mut detect = || {
        *count += 1;
        Ok(families.iter().map(|family| (*family).to_owned()).collect())
    };
    sync(root, SHIPPED_CONFIGS, &mut detect)
}

fn try_run(root: &Path, count: &mut usize) -> Result<SyncReport, SyncError> {
    sync_with(root, &["python"], count)
}

fn run(root: &Path, count: &mut usize) -> SyncReport {
    try_run(root, count).expect("sync")
}

fn workspace() -> TempDir {
    let dir = tempdir("sync");
    write(dir.path(), "dx.toml", DX_TOML).unwrap();
    write(dir.path(), "MODULE.bazel", "module(name = \"ws\")\n").unwrap();
    dir
}

fn synced() -> TempDir {
    let dir = workspace();
    let report = run(dir.path(), &mut 0);
    assert!(
        report.written.iter().any(|path| path == RUFF_BASE),
        "{report:?}"
    );
    dir
}

#[test]
fn a_second_run_renders_again_and_writes_nothing() {
    let dir = synced();
    let mut count = 0;
    let report = run(dir.path(), &mut count);
    assert_eq!(count, 1);
    assert_eq!(report, SyncReport::default());
}

#[test]
fn editing_the_content_of_a_referenced_file_rerenders() {
    let dir = synced();
    write(dir.path(), "ruff.toml", "extend = \"configs/base.toml\"\n").unwrap();
    write(dir.path(), "configs/base.toml", "line-length = 100\n").unwrap();
    let _unused14 = run(dir.path(), &mut 0);

    write(dir.path(), "configs/base.toml", "line-length = 120\n").unwrap();
    let mut count = 0;
    let _unused15 = run(dir.path(), &mut count);
    assert_eq!(count, 1);
    assert!(read_file(dir.path(), ".dx/BUILD.bazel").contains("\"//:configs/base.toml\""));
}

#[test]
fn a_missing_reference_fails_every_run_until_it_exists() {
    let dir = synced();
    write(dir.path(), "ruff.toml", "extend = \"configs/base.toml\"\n").unwrap();
    for _ in 0..2 {
        let error = try_run(dir.path(), &mut 0).expect_err("missing target");
        assert!(matches!(error, SyncError::Generate(_)), "{error:?}");
    }

    write(dir.path(), "configs/base.toml", "line-length = 100\n").unwrap();
    let _unused12 = run(dir.path(), &mut 0);
    assert!(read_file(dir.path(), ".dx/BUILD.bazel").contains("\"//:configs/base.toml\""));
}

#[test]
fn removing_a_tool_deletes_its_base() {
    let dir = synced();
    write(
        dir.path(),
        "dx.toml",
        "[families.python]\ndisabled = true\n",
    )
    .unwrap();
    let mut count = 0;
    let report = run(dir.path(), &mut count);
    assert_eq!(count, 1);
    assert!(
        report.deleted.iter().any(|path| path == RUFF_BASE),
        "{report:?}"
    );
    assert!(!dir.path().join(RUFF_BASE).exists());
    assert!(!dir.path().join(".cache/dx/config/ruff").exists());
}

#[test]
fn editing_dx_toml_rerenders() {
    let dir = synced();
    write(dir.path(), "dx.toml", "[families.python]\ntypecheck = []\n").unwrap();
    let mut count = 0;
    let report = run(dir.path(), &mut count);
    assert_eq!(count, 1);
    assert!(
        report.written.iter().any(|path| path == ".dx/BUILD.bazel"),
        "{report:?}"
    );
    assert!(!runs_typecheck(dir.path()));
}

fn runs_typecheck(root: &Path) -> bool {
    policy_in(&read_file(root, ".dx/BUILD.bazel")).families["python"].contains_key("typecheck")
}

#[test]
fn a_root_ruff_toml_rerenders() {
    let dir = synced();
    assert!(!read_file(dir.path(), ".dx/BUILD.bazel").contains("tool = \"ruff\""));
    write(dir.path(), "ruff.toml", "line-length = 100\n").unwrap();
    let mut count = 0;
    let _unused1 = run(dir.path(), &mut count);
    assert_eq!(count, 1);
    assert!(read_file(dir.path(), ".dx/BUILD.bazel").contains("tool = \"ruff\""));
    assert!(read_file(dir.path(), "BUILD.bazel").contains("ruff.toml"));
}

#[test]
fn an_override_copy_rebinds_hlint() {
    let haskell =
        |root: &Path, count: &mut usize| sync_with(root, &["haskell"], count).expect("sync");
    let dir = workspace();
    write(
        dir.path(),
        "dx.toml",
        "[families.haskell]\nlint = [\"hlint\"]\n",
    )
    .unwrap();
    let _unused2 = haskell(dir.path(), &mut 0);
    assert!(!read_file(dir.path(), ".dx/BUILD.bazel").contains("tool = \"hlint\""));
    write(
        dir.path(),
        ".hlint.yaml",
        "# dx: override of base abc\n- warn: {name: x}\n",
    )
    .unwrap();
    let mut count = 0;
    let _unused3 = haskell(dir.path(), &mut count);
    assert_eq!(count, 1);
    let build = read_file(dir.path(), ".dx/BUILD.bazel");
    assert!(build.contains("tool = \"hlint\""), "{build}");
    assert!(build.contains("src = \"//:.hlint.yaml\""), "{build}");
}

#[test]
fn a_deleted_output_is_restored() {
    let dir = synced();
    let base = read_file(dir.path(), RUFF_BASE);
    fs::remove_file(dir.path().join(RUFF_BASE)).expect("remove");
    let report = run(dir.path(), &mut 0);
    assert_eq!(report.written, vec![RUFF_BASE.to_owned()]);
    assert_eq!(read_file(dir.path(), RUFF_BASE), base);
}

#[test]
fn local_survives_and_a_stale_pins_file_and_strays_go() {
    let dir = synced();
    write(dir.path(), ".dx/pins", "dx = \"1.0.0\"\n").unwrap();
    write(dir.path(), ".cache/dx/setups/keep", "x").unwrap();
    write(dir.path(), ".dx/local/fuzz/crash", "x").unwrap();
    write(dir.path(), ".dx/stray/old.txt", "x").unwrap();
    write(dir.path(), ".dx/config/local", "x").unwrap();
    write(dir.path(), "notes.txt", "x").unwrap();
    let report = run(dir.path(), &mut 0);
    assert_eq!(
        report.deleted,
        vec![
            ".dx/config/local".to_owned(),
            ".dx/pins".to_owned(),
            ".dx/stray/old.txt".to_owned()
        ]
    );
    assert!(!dir.path().join(".dx/pins").exists());
    assert!(dir.path().join(".cache/dx/setups/keep").exists());
    assert!(dir.path().join(".dx/local/fuzz/crash").exists());
    assert!(!dir.path().join(".dx/stray").exists());
    assert!(dir.path().join("notes.txt").exists());
}

#[test]
fn a_referenced_dx_file_dx_does_not_render_is_kept_with_a_warning() {
    let dir = synced();
    let root = dir.path();
    write(
        root,
        ".dx/config/eslint/extra.mjs",
        "import \"./frameworks.mjs\";\n",
    )
    .unwrap();
    write(root, ".dx/config/eslint/frameworks.mjs", "x").unwrap();
    write(root, ".dx/config/eslint/standard.mjs", "x").unwrap();
    write(
        root,
        "eslint.config.mjs",
        "export { default } from \"./.dx/config/eslint/extra.mjs\";\n",
    )
    .unwrap();
    write(
        root,
        "tsconfig.json",
        "{ \"extends\": \"./.dx/config/tsconfig/base.json\" }\n",
    )
    .unwrap();
    let report = run(root, &mut 0);
    assert_eq!(
        report.warnings,
        [
            "dx: warning: eslint.config.mjs references .dx/config/eslint/extra.mjs, which dx does not render; kept it",
            "dx: warning: tsconfig.json references .dx/config/tsconfig/base.json, which does not exist",
        ]
    );
    assert_eq!(report.deleted, Vec::<String>::new());
    for rel in ["extra.mjs", "frameworks.mjs", "standard.mjs"] {
        assert!(root.join(".dx/config/eslint").join(rel).is_file(), "{rel}");
    }
    let again = run(root, &mut 0);
    assert_eq!(again.warnings, report.warnings);
    assert_eq!(again.deleted, Vec::<String>::new());

    write(root, "eslint.config.mjs", "export default [];\n").unwrap();
    let rerun = run(root, &mut 0);
    assert_eq!(rerun.deleted.len(), 3, "{rerun:?}");
}

#[test]
fn a_kept_base_a_root_ruff_toml_extends_is_bound_from_the_first_run() {
    let dir = workspace();
    let root = dir.path();
    write(root, ".dx/config/ruff/base.toml", "line-length = 100\n").unwrap();
    write(
        root,
        "ruff.toml",
        "extend = \".dx/config/ruff/base.toml\"\n",
    )
    .unwrap();
    let report = run(root, &mut 0);
    assert_eq!(report.deleted, Vec::<String>::new());
    assert_eq!(
        report.warnings,
        [
            "dx: warning: ruff.toml references .dx/config/ruff/base.toml, which dx does not render; kept it"
        ]
    );
    let build = read_file(root, DX_BUILD);
    assert!(build.contains("\"//.dx:config/ruff/base.toml\""), "{build}");
    assert_eq!(run(root, &mut 0).written, Vec::<String>::new());
}

#[test]
fn reference_files_cover_the_targets_and_the_build_files_above_them() {
    let dir = tempdir("references");
    let root = dir.path();
    for rel in [
        "configs/BUILD.bazel",
        "configs/base.toml",
        "configs/other.toml",
        "styles/a.yml",
        "styles/old.bak",
        "styles/sub/b.yml",
        "unrelated/c.txt",
    ] {
        write(root, rel, "x").unwrap();
    }
    write(root, ".gitignore", "*.bak\n").unwrap();
    let targets = BTreeSet::from(["configs/base.toml".to_owned(), "styles".to_owned()]);
    let expected: BTreeSet<String> = [
        "configs/BUILD.bazel",
        "configs/base.toml",
        "styles/a.yml",
        "styles/sub/b.yml",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(reference_files(root, &targets), expected);
}

#[test]
fn a_new_file_under_the_vale_styles_rerenders() {
    let markdown =
        |root: &Path, count: &mut usize| sync_with(root, &["markdown"], count).expect("sync");
    let dir = workspace();
    write(
        dir.path(),
        "dx.toml",
        "[families.markdown]\nlint = [\"vale\"]\n",
    )
    .unwrap();
    write(dir.path(), ".vale.ini", "StylesPath = styles\n").unwrap();
    write(dir.path(), "styles/a.yml", "x").unwrap();
    let _unused4 = markdown(dir.path(), &mut 0);
    assert!(read_file(dir.path(), ".dx/BUILD.bazel").contains("\"//:styles/a.yml\""));

    write(dir.path(), "styles/b.yml", "x").unwrap();
    let _unused6 = markdown(dir.path(), &mut 0);
    assert!(read_file(dir.path(), ".dx/BUILD.bazel").contains("\"//:styles/b.yml\""));
}

#[test]
fn a_build_file_above_a_ruff_extend_target_rerenders() {
    let dir = synced();
    write(dir.path(), "ruff.toml", "extend = \"configs/base.toml\"\n").unwrap();
    write(dir.path(), "configs/base.toml", "line-length = 100\n").unwrap();
    let _unused7 = run(dir.path(), &mut 0);
    assert!(read_file(dir.path(), ".dx/BUILD.bazel").contains("\"//:configs/base.toml\""));

    write(dir.path(), "configs/BUILD.bazel", "").unwrap();
    let mut count = 0;
    let _unused8 = run(dir.path(), &mut count);
    assert_eq!(count, 1);
    let build = read_file(dir.path(), ".dx/BUILD.bazel");
    assert!(build.contains("\"//configs:base.toml\""), "{build}");
    assert!(!read_file(dir.path(), "BUILD.bazel").contains("configs/base.toml"));
}

#[test]
fn removing_a_user_export_rerenders() {
    let dir = synced();
    write(dir.path(), "ruff.toml", "line-length = 100\n").unwrap();
    write(
        dir.path(),
        "BUILD.bazel",
        "exports_files([\"ruff.toml\"])\n",
    )
    .unwrap();
    let report = run(dir.path(), &mut 0);
    assert!(
        !report.written.iter().any(|path| path == "BUILD.bazel"),
        "{report:?}"
    );

    write(dir.path(), "BUILD.bazel", "").unwrap();
    let mut count = 0;
    let _unused9 = run(dir.path(), &mut count);
    assert_eq!(count, 1);
    assert!(read_file(dir.path(), "BUILD.bazel").contains("ruff.toml"));
}

#[test]
fn concurrent_full_syncs_both_succeed() {
    let dir = workspace();
    thread::scope(|scope| {
        let runs: Vec<_> = std::iter::repeat_with(|| scope.spawn(|| try_run(dir.path(), &mut 0)))
            .take(2)
            .collect();
        for handle in runs {
            let _unused13 = handle.join().expect("thread").expect("sync");
        }
    });
    assert!(dir.path().join(RUFF_BASE).exists());
}

#[test]
fn plan_writes_nothing() {
    let dir = workspace();
    let mut detect = || Ok(BTreeSet::from(["python".to_owned()]));
    let files = plan(dir.path(), SHIPPED_CONFIGS, &mut detect).expect("plan");
    assert!(files.contains_key(RUFF_BASE), "{:?}", files.keys());
    assert!(!dir.path().join(".dx").exists());
}

#[test]
fn planning_over_unwritten_files_matches_planning_after_writing_them() {
    let scratch = tempdir("sync-plan-with");
    let root = scratch.path().join("fresh");
    let planned: BTreeMap<String, String> = [
        (
            "MODULE.bazel",
            "module(name = \"ws\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n",
        ),
        ("BUILD.bazel", "filegroup(name = \"mine\")\n"),
        ("ruff.toml", "line-length = 100\n"),
        ("dx.toml", DX_TOML),
    ]
    .into_iter()
    .map(|(path, text)| (path.to_owned(), text.to_owned()))
    .collect();
    let mut detect = || Ok(BTreeSet::from(["python".to_owned()]));
    let before =
        plan_with(&root, &planned, SHIPPED_CONFIGS, &mut detect).expect("plan before writing");
    for (path, text) in &planned {
        write(&root, path, text).expect("write");
    }
    let after = plan(&root, SHIPPED_CONFIGS, &mut detect).expect("plan after writing");
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    assert!(before == after, "the planned contents differ");
    assert!(before.contains_key("BUILD.bazel") && before.contains_key(RUFF_BASE));
}
