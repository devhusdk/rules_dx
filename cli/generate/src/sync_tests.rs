use std::thread;

use dx_shipped_configs::SHIPPED_CONFIGS;
use dx_test_scratch::{TempDir, read_file, tempdir, write};

use super::*;
use crate::render_tests::repo_env;

const MODULE: &str = "module(name = \"ws\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\ndx = use_extension(\"@dx//core:extensions.bzl\", \"dx\")\n";
const RUFF_BASE: &str = ".cache/dx/config/ruff/base.toml";

fn sync_with(root: &Path, families: &[&str], count: &mut usize) -> Result<SyncReport, SyncError> {
    let mut detect = || {
        *count += 1;
        let names: BTreeSet<String> = families.iter().map(|family| (*family).to_owned()).collect();
        Ok(names.into())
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
    write(dir.path(), "MODULE.bazel", MODULE).unwrap();
    dir
}

fn add_tag(dir: &TempDir, tag: &str) {
    write(dir.path(), "MODULE.bazel", &format!("{MODULE}{tag}\n")).unwrap();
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
fn removing_a_tool_deletes_its_base() {
    let dir = synced();
    add_tag(&dir, "dx.tools(language = \"python\", disabled = True)");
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
fn the_eslint_packages_stay_as_long_as_eslint_is_on() {
    let on = "dx.tools(language = \"javascript\", lint = [\"eslint\"])";
    let dir = workspace();
    let root = dir.path();
    add_tag(&dir, on);
    let sync = || sync_with(root, &["javascript"], &mut 0).expect("sync");
    let _first = sync();
    let store = root.join("store");
    write(&store, "kept.txt", "x").unwrap();
    let packages = root.join(".cache/dx/config/eslint/node_modules");
    let kind = dx_atomic_fs::PointerKind::Directory;
    dx_atomic_fs::replace_pointer(&store, &packages, kind).expect("link");
    assert_eq!(sync(), SyncReport::default());
    assert!(packages.is_dir());
    add_tag(&dir, "");
    let _last = sync();
    assert!(!root.join(".cache/dx/config/eslint").exists());
    assert!(store.join("kept.txt").is_file());
}

#[test]
fn editing_a_tag_rerenders() {
    let dir = synced();
    add_tag(&dir, "dx.tools(language = \"lua\")");
    let mut count = 0;
    let report = run(dir.path(), &mut count);
    assert_eq!(count, 1);
    assert!(
        report
            .written
            .iter()
            .any(|path| path == dx_preset::PRESET_FILE),
        "{report:?}"
    );
    let rc = read_file(dir.path(), dx_preset::PRESET_FILE);
    assert_eq!(repo_env(&rc, "DX_FAMILIES").as_deref(), Some("lua,python"));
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
fn a_stale_pins_file_and_strays_go() {
    let dir = synced();
    write(dir.path(), ".dx/BUILD.bazel", "").unwrap();
    write(dir.path(), ".dx/pins", "dx = \"1.0.0\"\n").unwrap();
    write(dir.path(), ".cache/dx/setups/keep", "x").unwrap();
    write(dir.path(), ".dx/stray/old.txt", "x").unwrap();
    write(dir.path(), ".dx/config/local", "x").unwrap();
    write(dir.path(), "notes.txt", "x").unwrap();
    let report = run(dir.path(), &mut 0);
    assert_eq!(
        report.deleted,
        vec![
            ".dx/BUILD.bazel".to_owned(),
            ".dx/config/local".to_owned(),
            ".dx/pins".to_owned(),
            ".dx/stray/old.txt".to_owned()
        ]
    );
    assert!(!dir.path().join(".dx/pins").exists());
    assert!(dir.path().join(".cache/dx/setups/keep").exists());
    assert!(!dir.path().join(".dx/stray").exists());
    assert!(dir.path().join("notes.txt").exists());
}

#[test]
fn files_in_dx_local_are_refused_not_deleted() {
    let dir = synced();
    let crash = dir.path().join(".dx/local/fuzz/crash");
    write(dir.path(), ".dx/local/fuzz/crash", "x").unwrap();
    write(dir.path(), ".dx/a-stray", "x").unwrap();
    fs::remove_file(dir.path().join(RUFF_BASE)).expect("remove");
    let refused = try_run(dir.path(), &mut 0).unwrap_err();
    assert!(
        matches!(refused, SyncError::NotDxState { ref path } if *path == dir.path().join(".dx/local")),
        "{refused}"
    );
    assert!(crash.exists());
    assert!(dir.path().join(".dx/a-stray").exists());
    assert!(!dir.path().join(RUFF_BASE).exists());
}

#[test]
fn an_empty_dx_local_is_removed() {
    let dir = synced();
    let local = dir.path().join(".dx/local");
    fs::create_dir_all(&local).expect("local");
    let report = run(dir.path(), &mut 0);
    assert_eq!(report.deleted, Vec::<String>::new());
    assert!(!local.exists());
}

#[test]
fn a_failed_sync_still_reports_what_it_removed() {
    let dir = synced();
    let root = dir.path();
    write(root, ".dx/stray", "x").unwrap();
    let bases = root.join(bases_dir());
    fs::remove_dir_all(&bases).expect("bases");
    write(root, &bases_dir(), "in the way").unwrap();
    let mut report = SyncReport::default();
    let error = sync_files(
        root,
        SHIPPED_CONFIGS,
        &mut || Ok(Detected::default()),
        &mut report,
    )
    .expect_err("a file in the way of the bases");
    assert!(
        matches!(&error, SyncError::Io { path, .. } if *path == bases),
        "{error:?}"
    );
    assert_eq!(report.deleted, ["ruff.toml", ".dx/stray"]);
    assert!(!root.join(".dx/stray").exists());
}

#[test]
fn a_failed_batch_reports_only_the_files_it_wrote() {
    let dir = workspace();
    let snapshot = Snapshot::take(dir.path()).expect("snapshot");
    let files = ["first", "parent", "parent/child"]
        .map(|path| (path.to_owned(), b"new\n".to_vec()))
        .into();
    let mut report = SyncReport::default();
    let error = write_files(dir.path(), &snapshot, &files, &mut report)
        .expect_err("parent becomes a directory");
    let parent = dir.path().join("parent");
    assert!(
        matches!(&error, SyncError::Io { path, .. } if *path == parent),
        "{error:?}"
    );
    assert_eq!(report.written, ["first"]);
    assert_eq!(read_file(dir.path(), "first"), "new\n");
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
    let mut detect = || Ok(BTreeSet::from(["python".to_owned()]).into());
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
            format!("{MODULE}dx.tools(language = \"lua\")\n"),
        ),
        ("clippy.toml", "msrv = \"1.85\"\n".to_owned()),
    ]
    .into_iter()
    .map(|(path, text)| (path.to_owned(), text))
    .collect();
    let mut detect = || Ok(BTreeSet::from(["python".to_owned(), "rust".to_owned()]).into());
    let before =
        plan_with(&root, &planned, SHIPPED_CONFIGS, &mut detect).expect("plan before writing");
    for (path, text) in &planned {
        write(&root, path, text).expect("write");
    }
    let mut detect_written = || {
        Ok(Detected {
            configs: ["clippy.toml".to_owned()].into(),
            ..detect()?
        })
    };
    let after = plan(&root, SHIPPED_CONFIGS, &mut detect_written).expect("plan after writing");
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    assert!(before == after, "the planned contents differ");
    assert!(before.contains_key(RUFF_BASE));
}
