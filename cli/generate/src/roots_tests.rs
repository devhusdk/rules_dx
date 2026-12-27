use std::fs;
use std::path::Path;

use dx_shipped_configs::SHIPPED_CONFIGS;
use dx_test_scratch::{TempDir, read_file, tempdir, write};

use crate::render_tests::repo_env;
use crate::tools_gen::{TOOL_CONFIGS, ToolConfig};
use crate::{Detected, GITIGNORE, SyncReport, sync};

const BLOCK: &str = "# dx:begin\n/ruff.toml\n# dx:end\n";
const MODULE: &str = "module(name = \"ws\")\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";
const OFF: &str = "dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")\ndx.tools(language = \"python\", lint = [], format = [], typecheck = [])\n";
const RECORD: &str = ".cache/dx/config/ruff/root.toml";
const RUFF: &str = "ruff.toml";
const VALE: &str = ".vale.ini";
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
    run_for(root, "python", owned)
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
fn a_nested_clippy_config_is_listed_while_clippy_runs() {
    let owned = ["a/.clippy.toml", "a/b/clippy.toml", "clippy.toml"];
    for (language, want) in [("python", String::new()), ("rust", owned.join(","))] {
        let dir = workspace(&owned.map(|path| (path, "")));
        let _report = run_for(dir.path(), language, &owned);
        assert_eq!(listed(dir.path()), want, "{language}");
    }
}

#[test]
fn every_go_mod_is_listed_while_a_go_linter_runs() {
    let owned = ["a/b/go.mod", "go.mod"];
    for (language, want) in [("python", String::new()), ("go", owned.join(","))] {
        let dir = workspace(&owned.map(|path| (path, "")));
        let _report = run_for(dir.path(), language, &owned);
        assert_eq!(listed(dir.path()), want, "{language}");
    }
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

fn tagged(language: &str, capability: &str, tool: &str) -> String {
    format!(
        "{MODULE}dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")\ndx.tools(language = \"{language}\", {capability} = [\"{tool}\"])\n"
    )
}

fn run_for(root: &Path, language: &str, owned: &[&str]) -> SyncReport {
    let mut detect = || {
        Ok(Detected {
            configs: owned.iter().map(|path| (*path).to_owned()).collect(),
            families: [language.to_owned()].into(),
        })
    };
    sync(root, SHIPPED_CONFIGS, &mut detect).expect("sync")
}

#[test]
fn a_config_dx_check_cannot_read_is_never_shadowed() {
    for (language, tool, made, found) in [
        (
            "javascript",
            "eslint",
            "eslint.config.mjs",
            &["eslint.config.ts", "eslint.config.mts", ".eslintrc.json"][..],
        ),
        ("markdown", "vale", VALE, &[".vale", "_vale"]),
    ] {
        for name in found {
            let dir = workspace(&[]);
            let root = dir.path();
            write(root, "MODULE.bazel", &tagged(language, "lint", tool)).expect("module");
            assert_eq!(run_for(root, language, &[]).warnings, Vec::<String>::new());
            assert!(root.join(made).is_file());
            write(root, name, "").expect("config");
            assert_one_warning(&run_for(root, language, &[]), &[name, made]);
            assert!(!root.join(made).exists(), "{name}");
        }
    }
}

#[test]
fn the_first_config_in_the_order_of_the_tool_is_the_root_file() {
    for (language, capability, tool, names, never) in [
        (
            "ruby",
            "lint",
            "rubocop",
            &[
                ".rubocop.yml",
                ".config/.rubocop.yml",
                ".config/rubocop/config.yml",
            ][..],
            ["app/.rubocop.yml", "app/config.yml"],
        ),
        (
            "php",
            "typecheck",
            "phpstan",
            &[
                ".phpstan.neon",
                "phpstan.neon",
                ".phpstan.neon.dist",
                "phpstan.neon.dist",
                ".phpstan.dist.neon",
                "phpstan.dist.neon",
            ][..],
            ["app/phpstan.neon", "phpstan-baseline.neon"],
        ),
    ] {
        for (at, name) in names.iter().enumerate() {
            let dir = workspace(&[]);
            let root = dir.path();
            write(root, "MODULE.bazel", &tagged(language, capability, tool)).expect("module");
            let mut owned = names[at..].to_vec();
            owned.extend(never);
            for own in &owned {
                write(root, own, "").expect("config");
            }
            let report = run_for(root, language, &owned);
            assert_eq!(report.warnings, Vec::<String>::new(), "{name}");
            assert_eq!(listed(root), *name);
        }
    }
}

#[test]
fn a_vale_config_of_the_user_is_the_only_one() {
    for name in ["vale.ini", VALE, "_vale.ini", ".config/vale.ini"] {
        let dir = workspace(&[(name, "MinAlertLevel = error\n")]);
        let root = dir.path();
        write(root, "MODULE.bazel", &tagged("markdown", "lint", "vale")).expect("module");
        let report = run_for(root, "markdown", &[name, "docs/.vale.ini"]);
        assert_eq!(report.warnings, Vec::<String>::new(), "{name}");
        assert_eq!(read_file(root, name), "MinAlertLevel = error\n");
        assert_eq!(root.join(VALE).exists(), name == VALE, "{name}");
        assert_eq!(listed(root), name);
    }
}

#[test]
fn a_folder_of_vale_styles_does_not_stop_the_root_file() {
    let dir = workspace(&[(".vale/styles/Own/Rule.yml", "extends: existence\n")]);
    let root = dir.path();
    write(root, "MODULE.bazel", &tagged("markdown", "lint", "vale")).expect("module");
    let report = run_for(root, "markdown", &[]);
    assert_eq!(report.warnings, Vec::<String>::new());
    let text = read_file(root, VALE);
    let styles = text
        .lines()
        .find_map(|line| line.strip_prefix("StylesPath = "))
        .expect("StylesPath");
    for file in [".vale-config/base.ini", "Dx/Markers.yml"] {
        assert!(root.join(styles).join(file).is_file(), "{file}");
    }
}
