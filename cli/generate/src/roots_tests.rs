use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use dx_shipped_configs::SHIPPED_CONFIGS;
use dx_test_scratch::{TempDir, read_file, tempdir, write};

use crate::render_tests::repo_env;
use crate::tools_gen::{TOOL_CONFIGS, ToolConfig};
use crate::{Detected, GITIGNORE, SyncError, SyncReport, sync};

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
fn a_config_in_a_folder_is_listed_while_its_tool_runs() {
    for (language, base) in [
        ("api_spec", "redocly.yaml"),
        ("bicep", "bicepconfig.json"),
        ("cc", ".clang-format"),
        ("cc", ".clang-tidy"),
        ("cc", "_clang-format"),
        ("cloudformation", ".cfnlintrc"),
        ("csharp", ".csharpierrc"),
        ("css", ".prettierrc"),
        ("css", ".stylelintrc.json"),
        ("dockerfile", ".hadolint.yaml"),
        ("fsharp", "fsharplint.json"),
        ("gherkin", ".gplintrc"),
        ("lua", "selene.toml"),
        ("lua", "stylua.toml"),
        ("markdown", "lychee.toml"),
        ("php", "phpcs.xml"),
        ("qml", ".qmllint.ini"),
        ("rust", "rustfmt.toml"),
        ("shell", ".shellcheckrc"),
        ("sql", ".sqlfluff"),
        ("terraform", ".tflint.json"),
        ("toml", "taplo.toml"),
        ("yaml", ".yamlfmt"),
        ("yaml", ".yamlfmt.yaml"),
        ("yaml", ".yamlfmt.yml"),
        ("yaml", ".yamllint"),
        ("yaml", ".yamllint.yaml"),
        ("yaml", ".yamllint.yml"),
        ("yaml", "yamlfmt.yaml"),
        ("yaml", "yamlfmt.yml"),
    ] {
        let nested = format!("a/{base}");
        let owned = [base, nested.as_str()];
        for (running, want) in [
            ("python", BTreeSet::new()),
            (language, BTreeSet::from(owned)),
        ] {
            let dir = workspace(&owned.map(|path| (path, "")));
            let _report = run_for(dir.path(), running, &owned);
            let rc = listed(dir.path());
            let found: BTreeSet<&str> = rc.split(',').filter(|path| !path.is_empty()).collect();
            assert_eq!(found, want, "{base} while {running} runs");
        }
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
    sync_with(root, language, owned, &[]).expect("sync")
}

fn sync_with(
    root: &Path,
    language: &str,
    owned: &[&str],
    flags: &[&str],
) -> Result<SyncReport, SyncError> {
    let set = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let mut detect = || {
        Ok(Detected {
            configs: set(owned),
            families: [language.to_owned()].into(),
            flags: Ok(set(flags)),
        })
    };
    sync(root, SHIPPED_CONFIGS, &mut detect)
}

#[test]
fn a_config_dx_does_not_read_is_named_with_the_way_to_bind_it() {
    for (language, capability, tool, file, text, words) in [
        (
            "csharp",
            "lint",
            "roslyn",
            ".globalconfig",
            "",
            &[
                "read .globalconfig for roslyn; wrap it in a dx_tool_config",
                "--@rules_dx//config:config_roslyn in .bazelrc",
            ][..],
        ),
        (
            "css",
            "format",
            "prettier",
            "prettier.config.ts",
            "",
            &["read prettier.config.ts for prettier; move its rules to a file that ends in"],
        ),
        (
            "css",
            "lint",
            "stylelint",
            ".stylelintrc.yml",
            "",
            &["read .stylelintrc.yml; move its rules to .stylelintrc.json"],
        ),
        (
            "python",
            "typecheck",
            "ty",
            "pyproject.toml",
            "[tool.ty.rules]\n",
            &["read [tool.ty] in pyproject.toml; move its rules to ty.toml"],
        ),
        (
            "fortran",
            "lint",
            "fortitude",
            "pyproject.toml",
            "[tool.fortitude.check]\n",
            &["read [tool.fortitude] in pyproject.toml; move its rules to .fortitude.toml"],
        ),
        (
            "python",
            "lint",
            "pydoclint",
            "pyproject.toml",
            "[tool.pydoclint]\n",
            &[
                "read [tool.pydoclint] in pyproject.toml for pydoclint; move it to a file that ends in .toml",
                "config:config_pydoclint in .bazelrc",
            ],
        ),
    ] {
        let dir = workspace(&[(file, text)]);
        let root = dir.path();
        write(root, "MODULE.bazel", &tagged(language, capability, tool)).expect("module");
        let own = if file == "pyproject.toml" {
            &[file][..]
        } else {
            &[]
        };
        for _again in ["first", "second"] {
            assert_one_warning(&run_for(root, language, own), words);
        }
        for flag in [format!("config_{tool}"), "workspace".to_owned()] {
            let flag = format!("@rules_dx//config:{flag}");
            let bound = sync_with(root, language, own, &[&flag]).expect("sync");
            assert_eq!(bound.warnings, Vec::<String>::new(), "{flag}");
        }
        let other = "@rules_dx//config:config_other";
        assert_one_warning(
            &sync_with(root, language, own, &[other]).expect("sync"),
            words,
        );
        write(root, "MODULE.bazel", MODULE).expect("no tag");
        let unselected = run_for(root, "toml", own);
        assert_eq!(unselected.warnings, Vec::<String>::new(), "{file}");
    }
}

#[test]
fn a_config_in_a_folder_that_dx_does_not_read_is_named() {
    for (capability, tool, file, own, other) in [
        (
            "format",
            "prettier",
            "web/.prettierrc.js",
            "web/.prettierrc",
            "web/prettier.config.ts",
        ),
        (
            "lint",
            "stylelint",
            "web/app/.stylelintrc.yaml",
            "web/app/.stylelintrc.json",
            "web/app/stylelint.config.mjs",
        ),
    ] {
        let dir = workspace(&[]);
        let root = dir.path();
        write(root, "MODULE.bazel", &tagged("css", capability, tool)).expect("module");
        let moved = format!("read {file}; move its rules to {own}");
        assert_one_warning(&run_for(root, "css", &[file]), &[&moved]);
        assert_eq!(listed(root), "", "{file}");
        let both = run_for(root, "css", &[file, other]).warnings;
        assert_eq!(both.len(), 2, "{both:?}");
        assert_one_warning(&run_for(root, "css", &[file, "other/README.md"]), &[&moved]);
        let read = run_for(root, "css", &[file, own]);
        assert_eq!(read.warnings, Vec::<String>::new(), "{own}");
        let flag = format!("@rules_dx//config:config_{tool}");
        let bound = sync_with(root, "css", &[file], &[&flag]).expect("sync");
        assert_eq!(bound.warnings, Vec::<String>::new(), "{flag}");
        write(root, "MODULE.bazel", MODULE).expect("no tag");
        let unselected = run_for(root, "toml", &[file]);
        assert_eq!(unselected.warnings, Vec::<String>::new(), "{file}");
    }
}

#[test]
fn a_ty_table_is_not_named_beside_a_ty_toml() {
    let files = ["pyproject.toml", "ty.toml"];
    let dir = workspace(&[(files[0], "[tool.ty.rules]\n"), (files[1], "")]);
    write(
        dir.path(),
        "MODULE.bazel",
        &tagged("python", "typecheck", "ty"),
    )
    .expect("module");
    let report = run_for(dir.path(), "python", &files);
    assert_eq!(report.warnings, Vec::<String>::new());
    assert_eq!(listed(dir.path()), "ty.toml");
}

#[test]
fn a_file_two_tools_read_is_listed_once_while_either_runs() {
    for (format, lint, want) in [
        ("\"swift_format\"", "\"swift_lint\"", ".swift-format"),
        ("\"swift_format\"", "", ".swift-format"),
        ("", "\"swift_lint\"", ".swift-format"),
        ("", "", ""),
    ] {
        let dir = workspace(&[(".swift-format", "{}")]);
        let root = dir.path();
        let module = format!(
            "{MODULE}dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")\ndx.tools(language = \"swift\", format = [{format}], lint = [{lint}])\n"
        );
        write(root, "MODULE.bazel", &module).expect("module");
        let report = run_for(root, "swift", &[".swift-format"]);
        assert_eq!(report.warnings, Vec::<String>::new(), "{format} {lint}");
        assert_eq!(listed(root), want, "{format} {lint}");
    }
}

#[test]
fn a_renamed_rules_dx_is_the_repo_of_the_flag() {
    let dir = workspace(&[(".globalconfig", "")]);
    let root = dir.path();
    let module = tagged("csharp", "lint", "roslyn")
        .replace(
            "version = \"1.0.0\"",
            "version = \"1.0.0\", repo_name = \"my_dx\"",
        )
        .replace("@rules_dx//", "@my_dx//");
    write(root, "MODULE.bazel", &module).expect("module");
    let flag = "@my_dx//config:config_roslyn";
    assert_one_warning(&run_for(root, "csharp", &[]), &[flag]);
    let bound = sync_with(root, "csharp", &[], &[flag]).expect("sync");
    assert_eq!(bound.warnings, Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn a_config_path_that_cannot_be_read_is_an_error_and_a_folder_is_no_config() {
    let name = ".globalconfig";
    let dir = workspace(&[(".globalconfig/notes.txt", "")]);
    let root = dir.path();
    write(root, "MODULE.bazel", &tagged("csharp", "lint", "roslyn")).expect("module");
    assert_eq!(run_for(root, "csharp", &[]).warnings, Vec::<String>::new());
    fs::remove_dir_all(root.join(name)).expect("folder");
    std::os::unix::fs::symlink(name, root.join(name)).expect("loop");
    let error = sync_with(root, "csharp", &[], &[]).expect_err("a link to itself");
    assert!(error.to_string().contains(name), "{error}");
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
        (
            "cc",
            "lint",
            "clang_tidy",
            &[".clang-tidy"][..],
            ["app/clang-tidy", "clang-tidy"],
        ),
        (
            "cc",
            "format",
            "clang_format",
            &[".clang-format", "_clang-format"][..],
            ["app/clang-format", "clang-format"],
        ),
        (
            "toml",
            "format",
            "taplo",
            &[".taplo.toml", "taplo.toml"][..],
            ["app/_taplo.toml", "_taplo.toml"],
        ),
        (
            "python",
            "lint",
            "typos",
            &["typos.toml", "_typos.toml", ".typos.toml"][..],
            ["app/typo.toml", "typo.toml"],
        ),
        (
            "yaml",
            "format",
            "yamlfmt",
            &[
                ".yamlfmt",
                "yamlfmt.yml",
                "yamlfmt.yaml",
                ".yamlfmt.yaml",
                ".yamlfmt.yml",
            ][..],
            ["app/_yamlfmt.yaml", "_yamlfmt.yaml"],
        ),
        (
            "yaml",
            "lint",
            "yamllint",
            &[".yamllint", ".yamllint.yaml", ".yamllint.yml"][..],
            ["app/yamllint.yaml", "yamllint.yaml"],
        ),
        (
            "scala",
            "lint",
            "scalafix",
            &[".scalafix.conf"][..],
            ["app/scalafix.conf", "scalafix.conf"],
        ),
        (
            "fortran",
            "lint",
            "fortitude",
            &[".fortitude.toml", "fortitude.toml"][..],
            ["app/fpm.toml", "fpm.toml"],
        ),
        (
            "terraform",
            "lint",
            "tflint",
            &[".tflint.hcl", ".tflint.json"][..],
            ["app/tflint.hcl", "tflint.hcl"],
        ),
        (
            "lua",
            "typecheck",
            "luals",
            &[".luarc.json", ".luarc.jsonc"][..],
            ["app/.luarc.json", "luarc.json"],
        ),
        (
            "kotlin",
            "lint",
            "detekt",
            &["config/detekt/detekt.yml", "detekt.yml"][..],
            ["app/detekt.yml", "app/config/detekt/detekt.yml"],
        ),
        (
            "core",
            "lint",
            "actionlint",
            &[".github/actionlint.yaml", ".github/actionlint.yml"][..],
            ["app/.github/actionlint.yaml", "actionlint.yaml"],
        ),
        (
            "ansible",
            "lint",
            "ansible_lint",
            &[
                ".ansible-lint",
                ".ansible-lint.yml",
                ".ansible-lint.yaml",
                ".config/ansible-lint.yml",
                ".config/ansible-lint.yaml",
            ][..],
            ["app/.ansible-lint", ".config/ansible-lint-ignore.txt"],
        ),
        (
            "api_spec",
            "lint",
            "redocly",
            &["redocly.yaml"][..],
            ["app/.redocly.yaml", ".redocly.lint-ignore.yaml"],
        ),
        (
            "cloudformation",
            "lint",
            "cfn_lint",
            &[".cfnlintrc", ".cfnlintrc.yaml", ".cfnlintrc.yml"][..],
            ["app/cfnlintrc", "cfnlintrc.yaml"],
        ),
        (
            "csharp",
            "format",
            "csharpier",
            &[
                ".csharpierrc",
                ".csharpierrc.json",
                ".csharpierrc.yaml",
                ".csharpierrc.yml",
            ][..],
            ["app/csharpierrc", "csharpierrc.json"],
        ),
        (
            "css",
            "format",
            "prettier",
            &[
                ".prettierrc",
                ".prettierrc.json",
                ".prettierrc.yml",
                ".prettierrc.yaml",
                ".prettierrc.json5",
                ".prettierrc.toml",
            ][..],
            ["app/prettierrc", "prettierrc.json"],
        ),
        (
            "dockerfile",
            "lint",
            "hadolint",
            &[".hadolint.yaml", ".hadolint.yml"][..],
            ["app/hadolint.yaml", "hadolint.yaml"],
        ),
        (
            "elixir",
            "lint",
            "credo",
            &[".credo.exs", "config/.credo.exs"][..],
            ["app/.credo.exs", "credo.exs"],
        ),
        (
            "erlang",
            "lint",
            "elvis",
            &["elvis.config"][..],
            ["app/elvis.config", "elvis.cfg"],
        ),
        (
            "fsharp",
            "lint",
            "fsharplint",
            &["fsharplint.json"][..],
            ["app/.fsharplint.json", ".fsharplint.json"],
        ),
        (
            "julia",
            "lint",
            "julialint",
            &["JuliaLint.toml"][..],
            ["app/JuliaLint.toml", ".JuliaLint.toml"],
        ),
        (
            "qml",
            "format",
            "qmlformat",
            &[".qmlformat.ini"][..],
            ["app/qmlformat.ini", "qmlformat.ini"],
        ),
        (
            "qml",
            "lint",
            "qmllint",
            &[".qmllint.ini"][..],
            ["app/qmllint.ini", "qmllint.ini"],
        ),
        (
            "gherkin",
            "lint",
            "gplint",
            &[".gplintrc"][..],
            ["app/gplintrc", "gplintrc.json"],
        ),
        (
            "latex",
            "format",
            "latexindent",
            &[
                "localSettings.yaml",
                "latexindent.yaml",
                ".localSettings.yaml",
                ".latexindent.yaml",
            ][..],
            ["app/localSettings.yaml", "localSettings.yml"],
        ),
        (
            "lua",
            "format",
            "stylua",
            &["stylua.toml", ".stylua.toml"][..],
            ["app/style.toml", "style.toml"],
        ),
        (
            "lua",
            "lint",
            "selene",
            &["selene.toml"][..],
            ["app/.selene.toml", ".selene.toml"],
        ),
        (
            "perl",
            "lint",
            "perlcritic",
            &[".perlcriticrc"][..],
            ["app/perlcriticrc", "perlcriticrc"],
        ),
        (
            "php",
            "lint",
            "phpcs",
            &[
                ".phpcs.xml",
                "phpcs.xml",
                ".phpcs.xml.dist",
                "phpcs.xml.dist",
            ][..],
            ["app/ruleset.xml", "ruleset.xml"],
        ),
        (
            "swift",
            "format",
            "swift_format",
            &[".swift-format"][..],
            ["app/swift-format.json", "swift-format.json"],
        ),
        (
            "swift",
            "lint",
            "swift_lint",
            &[".swift-format"][..],
            ["app/swift-format.json", "swift-format.json"],
        ),
        (
            "swift",
            "lint",
            "swiftlint",
            &[".swiftlint.yml"][..],
            ["app/.swiftlint.yml", "swiftlint.yml"],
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

#[cfg(unix)]
#[test]
fn a_symlinked_ignore_file_stays_a_link() {
    let dir = workspace(&[("real/ignore", "a\n")]);
    let path = dir.path().join(GITIGNORE);
    std::os::unix::fs::symlink("real/ignore", &path).expect("link");
    let report = run(dir.path(), &[]);
    assert_eq!(report.warnings, Vec::<String>::new());
    assert!(fs::symlink_metadata(&path).expect("stat").is_symlink());
    assert_eq!(read_file(dir.path(), "real/ignore"), format!("a\n{BLOCK}"));
}
