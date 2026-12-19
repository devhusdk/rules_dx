use dx_testing::{env_rlocation, path_text, write_at};
use std::fs;
use std::path::{Path, PathBuf};

struct Launch {
    contents: String,
    tree: String,
}

fn entry(key: &str, target: &Path) -> String {
    let target = path_text(target).replace('\\', "/");
    if key.contains(' ') || target.contains(' ') {
        format!(" {} {target}\n", key.replace(' ', "\\s"))
    } else {
        format!("{key} {target}\n")
    }
}

fn manifest(root: &Path, entries: &[String]) -> PathBuf {
    write_at(root, "tool.manifest", entries.concat())
}

fn launch(root: &Path, manifest: &Path, keys: &[&str]) -> Launch {
    let manifest = path_text(manifest);
    let mut args = vec![manifest.as_str()];
    args.extend(keys);
    let run = dx_testing::run(
        &env_rlocation("DX_JS_RUNFILES_PROBE"),
        &args,
        &[("TEST_TMPDIR", path_text(root).as_str())],
    )
    .expect("probe starts");
    assert!(run.status.success(), "{}", run.combined());
    let (tree, contents) = run.stdout.split_once('\n').expect("runfiles root");
    Launch {
        contents: contents.to_owned(),
        tree: tree.to_owned(),
    }
}

#[test]
fn a_manifest_becomes_a_tree_of_its_files_and_directories() {
    let scratch = dx_test_scratch::tempdir("js-runfiles-");
    let root = scratch.path();
    let tool = write_at(root, "src/tool.mjs", "tool\n");
    let other = write_at(root, "src/other.mjs", "other\n");
    let spaced = write_at(root, "src/a b.mjs", "spaced\n");
    let _inner = write_at(root, "store/100% \u{fc}/inner.mjs", "inner\n");
    let deep = format!(
        "_main/{}",
        ["node_modules/a-long-package-name"; 12].join("/")
    );
    let manifest = manifest(
        root,
        &[
            entry("_main/pkg/tool.mjs", &tool),
            entry("_main/pkg/other.mjs", &other),
            entry("_main/pkg/renamed.mjs", &tool),
            entry("_main/a b.mjs", &spaced),
            entry("_main/linked", &root.join("store/100% \u{fc}")),
            entry(&deep, &root.join("store")),
            "_main/__init__.py \n".to_owned(),
        ],
    );
    let deep_key = format!("{deep}/100% \u{fc}/inner.mjs");
    let run = launch(
        root,
        &manifest,
        &[
            "_main/pkg/tool.mjs",
            "_main/pkg/other.mjs",
            "_main/pkg/renamed.mjs",
            "_main/a b.mjs",
            "_main/linked/inner.mjs",
            &deep_key,
            "_main/__init__.py",
        ],
    );
    assert_eq!(run.contents, "tool\nother\ntool\nspaced\ninner\ninner\n");
    scratch.close().expect("cleanup");
}

#[test]
fn a_relative_target_is_a_path_in_the_tree() {
    let scratch = dx_test_scratch::tempdir("js-runfiles-relative-");
    let root = scratch.path();
    let tool = write_at(root, "src/tool.mjs", "tool\n");
    let _inner = write_at(root, "store/inner.mjs", "inner\n");
    let manifest = manifest(
        root,
        &[
            "_main/node_modules/dep ../.store/app/node_modules/dep\n".to_owned(),
            "_main/.store/app/node_modules/dep ../../dep@1.0.0/node_modules/dep\n".to_owned(),
            entry(
                "_main/.store/dep@1.0.0/node_modules/dep",
                &root.join("store"),
            ),
            entry("_main/.store/tool.mjs", &tool),
            "_main/tool.mjs .store/tool.mjs\n".to_owned(),
            "_main/bin/inner.mjs ../node_modules/dep/inner.mjs\n".to_owned(),
            "_main/bin/first.mjs second.mjs\n".to_owned(),
            "_main/bin/second.mjs ../tool.mjs\n".to_owned(),
            "first.mjs _main/bin/first.mjs\n".to_owned(),
            "second.mjs first.mjs\n".to_owned(),
        ],
    );
    let run = launch(
        root,
        &manifest,
        &[
            "_main/node_modules/dep/inner.mjs",
            "_main/tool.mjs",
            "_main/bin/inner.mjs",
            "_main/bin/first.mjs",
            "_main/bin/second.mjs",
            "second.mjs",
        ],
    );
    assert_eq!(run.contents, "inner\ntool\ninner\ntool\ntool\ntool\n");
    scratch.close().expect("cleanup");
}

#[test]
fn an_unchanged_manifest_reuses_its_tree() {
    let scratch = dx_test_scratch::tempdir("js-runfiles-reuse-");
    let root = scratch.path();
    let tool = write_at(root, "src/tool.mjs", "tool\n");
    let _inner = write_at(root, "store/inner.mjs", "inner\n");
    let manifest = manifest(
        root,
        &[
            entry("_main/tool.mjs", &tool),
            entry("_main/linked", &root.join("store")),
        ],
    );
    let first = launch(root, &manifest, &["_main/tool.mjs"]);
    let _added = write_at(root, "store/added.mjs", "added\n");
    let second = launch(
        root,
        &manifest,
        &["_main/tool.mjs", "_main/linked/added.mjs"],
    );
    assert_eq!(second.tree, first.tree);
    assert_eq!(second.contents, "tool\nadded\n", "a directory stays live");
    scratch.close().expect("cleanup");
}

#[test]
fn a_replaced_target_reaches_the_next_launch() {
    let scratch = dx_test_scratch::tempdir("js-runfiles-replace-");
    let root = scratch.path();
    let tool = write_at(root, "src/tool.mjs", "old\n");
    let manifest = manifest(root, &[entry("_main/tool.mjs", &tool)]);
    let keys = ["_main/tool.mjs"];
    assert_eq!(launch(root, &manifest, &keys).contents, "old\n");
    fs::rename(write_at(root, "src/next.mjs", "new\n"), &tool).expect("replace");
    assert_eq!(launch(root, &manifest, &keys).contents, "new\n");
    fs::write(&tool, "rewritten\n").expect("rewrite");
    assert_eq!(launch(root, &manifest, &keys).contents, "rewritten\n");
    scratch.close().expect("cleanup");
}

#[test]
fn a_missing_target_fails_the_launch() {
    let scratch = dx_test_scratch::tempdir("js-runfiles-missing-");
    let root = scratch.path();
    let manifest = manifest(root, &[entry("_main/tool.mjs", &root.join("gone.mjs"))]);
    let run = dx_testing::run(
        &env_rlocation("DX_JS_RUNFILES_PROBE"),
        &[path_text(&manifest).as_str(), "_main/tool.mjs"],
        &[("TEST_TMPDIR", path_text(root).as_str())],
    )
    .expect("probe starts");
    assert!(!run.status.success(), "{}", run.combined());
    scratch.close().expect("cleanup");
}
