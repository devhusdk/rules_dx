use std::fs;
use std::path::Path;

use dx_shipped_configs::SHIPPED_CONFIGS;
use dx_test_scratch::{TempDir, read_file, tempdir, write};

use crate::render_tests::repo_env;
use crate::tools_gen::{TOOL_CONFIGS, ToolConfig};
use crate::{Detected, GITIGNORE, SyncReport, sync};

const BLOCK: &str = "# dx:begin\n/ruff.toml\n# dx:end\n";
const MODULE: &str = "module(name = \"ws\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";
const OFF: &str = "dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")\ndx.tools(language = \"python\", disabled = True)\n";
const RECORD: &str = ".cache/dx/config/ruff/root.toml";
const RUFF: &str = "ruff.toml";
const MINE: &str = "line-length = 100\n";

fn ruff() -> &'static ToolConfig {
    TOOL_CONFIGS
        .iter()
        .find(|config| config.id == "ruff")
        .expect("ruff")
}

fn stub() -> &'static str {
    ruff().root_text
}

fn workspace(files: &[(&str, &str)]) -> TempDir {
    let dir = tempdir("roots");
    write(dir.path(), "MODULE.bazel", MODULE).expect("module");
    for (path, text) in files {
        write(dir.path(), path, text).expect("file");
    }
    dir
}

fn run(root: &Path, owned: &[&str]) -> SyncReport {
    let mut detect = || {
        Ok(Detected {
            configs: owned.iter().map(|path| (*path).to_owned()).collect(),
            families: ["python".to_owned()].into(),
        })
    };
    sync(root, SHIPPED_CONFIGS, &mut detect).expect("sync")
}

fn listed(root: &Path) -> String {
    let rc = read_file(root, dx_preset::PRESET_FILE);
    repo_env(&rc, "DX_CONFIGS").expect("DX_CONFIGS")
}

fn assert_one_warning(report: &SyncReport, words: &[&str]) {
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    for word in words {
        assert!(
            report.warnings[0].contains(word),
            "no {word}: {:?}",
            report.warnings
        );
    }
}

#[test]
fn dx_makes_the_root_file_once_and_ignores_it() {
    let dir = workspace(&[]);
    let root = dir.path();
    let first = run(root, &[]);
    assert_eq!(first.warnings, Vec::<String>::new());
    assert_eq!(read_file(root, RUFF), stub());
    assert_eq!(read_file(root, RECORD), stub());
    assert_eq!(read_file(root, GITIGNORE), BLOCK);
    assert_eq!(listed(root), "");
    assert_eq!(run(root, &[]), SyncReport::default());

    fs::remove_file(root.join(RUFF)).expect("remove");
    assert_eq!(run(root, &[]).written, [RUFF]);
}

#[test]
fn an_edited_root_file_becomes_the_users() {
    let dir = workspace(&[]);
    let root = dir.path();
    let _first = run(root, &[]);
    write(root, RUFF, MINE).expect("edit");
    let report = run(root, &[]);
    assert_one_warning(&report, &[RUFF, "now yours", "Commit"]);
    assert_eq!(read_file(root, RUFF), MINE);
    assert_eq!(read_file(root, GITIGNORE), "");
    assert!(!root.join(RECORD).exists());
    assert_eq!(listed(root), RUFF);
    assert_eq!(run(root, &[RUFF]), SyncReport::default());
}

#[test]
fn a_new_stub_text_replaces_the_old_one_dx_wrote() {
    let old = "# old\nextend = \".cache/dx/config/ruff/base.toml\"\n";
    let dir = workspace(&[(RUFF, old), (RECORD, old), (GITIGNORE, BLOCK)]);
    let report = run(dir.path(), &[]);
    assert_eq!(report.warnings, Vec::<String>::new());
    assert_eq!(read_file(dir.path(), RUFF), stub());
    assert_eq!(read_file(dir.path(), RECORD), stub());
}

#[test]
fn a_tool_that_goes_takes_only_the_file_dx_made() {
    for (text, stays) in [(stub(), false), (MINE, true)] {
        let dir = workspace(&[]);
        let root = dir.path();
        let _first = run(root, &[]);
        write(root, RUFF, text).expect("edit");
        write(root, "MODULE.bazel", &format!("{MODULE}{OFF}")).expect("tag");
        let _second = run(root, if stays { &[RUFF] } else { &[] });
        assert_eq!(root.join(RUFF).exists(), stays, "{text}");
        assert_eq!(read_file(root, GITIGNORE), "", "{text}");
        assert!(!root.join(RECORD).exists(), "{text}");
        assert_eq!(listed(root), "", "{text}");
    }
}

#[test]
fn a_file_equal_to_the_stub_is_dx_made_even_when_git_tracks_it() {
    let dir = workspace(&[(RUFF, stub())]);
    let report = run(dir.path(), &[RUFF]);
    assert_one_warning(&report, &["git rm --cached ruff.toml"]);
    assert_eq!(read_file(dir.path(), GITIGNORE), BLOCK);
    assert_eq!(listed(dir.path()), "");
}

#[test]
fn a_root_file_dx_check_cannot_use_is_kept_with_a_warning() {
    let hidden = workspace(&[(RUFF, MINE)]);
    let folder = workspace(&[("ruff.toml/keep", "x")]);
    for dir in [&hidden, &folder] {
        let root = dir.path();
        assert_one_warning(&run(root, &[]), &["does not use ruff.toml"]);
        assert!(!root.join(GITIGNORE).exists());
        assert_eq!(listed(root), "");
    }
    assert_eq!(read_file(hidden.path(), RUFF), MINE);
    assert_eq!(read_file(folder.path(), "ruff.toml/keep"), "x");
}

#[test]
fn the_ignore_block_keeps_the_text_around_it() {
    for (before, after) in [
        ("", BLOCK.to_owned()),
        ("a", format!("a\n{BLOCK}")),
        ("a\r\n", format!("a\r\n{}", BLOCK.replace('\n', "\r\n"))),
        (
            "a\n# dx:begin\n/old.json\n# dx:end\nb\n",
            format!("a\n{BLOCK}b\n"),
        ),
        ("# dx:end\na\n", format!("# dx:end\na\n{BLOCK}")),
    ] {
        let dir = workspace(&[(GITIGNORE, before)]);
        let report = run(dir.path(), &[]);
        assert_eq!(report.warnings, Vec::<String>::new(), "{before:?}");
        assert_eq!(read_file(dir.path(), GITIGNORE), after, "{before:?}");
        assert_eq!(run(dir.path(), &[]), SyncReport::default(), "{before:?}");
    }
}

#[test]
fn an_ignore_file_dx_cannot_edit_is_left_as_it_is() {
    for bytes in [b"a\n# dx:begin\n/ruff.toml\n".as_slice(), b"\xff\n"] {
        let dir = workspace(&[]);
        let path = dir.path().join(GITIGNORE);
        fs::write(&path, bytes).expect("write");
        assert_one_warning(&run(dir.path(), &[]), &[GITIGNORE, "left as it is"]);
        assert_eq!(fs::read(&path).expect("read"), bytes);
        assert_eq!(read_file(dir.path(), RUFF), stub());
    }
}

#[test]
fn the_config_list_names_the_files_the_selected_tools_read() {
    let dir = workspace(&[]);
    let report = run(
        dir.path(),
        &[
            ".ruff.toml",
            RUFF,
            "a/ruff.toml",
            "b c/ruff.toml",
            "d/biome.json",
            "stylua.toml",
        ],
    );
    assert_one_warning(&report, &["\"b c/ruff.toml\"", "characters"]);
    assert_eq!(listed(dir.path()), ".ruff.toml,a/ruff.toml");
    assert!(!dir.path().join(RUFF).exists());
}

#[test]
fn a_nested_config_leaves_the_root_file_to_dx() {
    let dir = workspace(&[]);
    let _report = run(dir.path(), &["a/ruff.toml"]);
    assert_eq!(read_file(dir.path(), RUFF), stub());
    assert_eq!(listed(dir.path()), "a/ruff.toml");
}

#[test]
fn a_ruff_table_in_a_manifest_is_named() {
    for (text, warned) in [
        ("[tool.ruff]\n", true),
        ("[tool.ruff.lint]\n", true),
        ("[tool.ruffian]\n", false),
        ("[project]\n", false),
    ] {
        let dir = workspace(&[("a/pyproject.toml", text)]);
        let report = run(dir.path(), &["a/pyproject.toml"]);
        if warned {
            assert_one_warning(&report, &["[tool.ruff] in a/pyproject.toml", RUFF]);
        } else {
            assert_eq!(report.warnings, Vec::<String>::new(), "{text}");
        }
    }
}

#[test]
fn an_eslint_config_dx_check_cannot_read_is_never_shadowed() {
    const ROOT: &str = "eslint.config.mjs";
    let on = format!(
        "{MODULE}dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")\ndx.tools(language = \"javascript\", lint = [\"eslint\"])\n"
    );
    let sync_js = |root: &Path| {
        let mut detect = || {
            Ok(Detected {
                families: ["javascript".to_owned()].into(),
                ..Detected::default()
            })
        };
        sync(root, SHIPPED_CONFIGS, &mut detect).expect("sync")
    };
    for found in ["eslint.config.ts", "eslint.config.mts", ".eslintrc.json"] {
        let dir = workspace(&[]);
        let root = dir.path();
        write(root, "MODULE.bazel", &on).expect("module");
        assert_eq!(sync_js(root).warnings, Vec::<String>::new());
        assert!(root.join(ROOT).is_file());
        write(root, found, "").expect("config");
        assert_one_warning(&sync_js(root), &[found, ROOT]);
        assert!(!root.join(ROOT).exists(), "{found}");
    }
}
