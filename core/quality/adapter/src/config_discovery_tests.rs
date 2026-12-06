//! Every tool with config metadata reads only the config dx binds. A tool that is added without a
//! row here fails `every_configured_tool_has_a_row`.

use super::*;
use std::collections::BTreeSet;

use How::{Arg, NoAutoConfig, Staged};

const CFG: &str = "/scratch/bound/cfg";
const BIN: &str = "/scratch/bin/tool";
const FILE: &str = "/scratch/src/file";

enum How {
    /// The bound config path is on the command line.
    Arg(fn(&Path, &Path, &Path) -> Invocation),
    /// The invocation carries a flag that turns config discovery off.
    NoAutoConfig(fn(&Path, &Path) -> Invocation, &'static str),
    /// The runner stages the bound config alone in the scratch tree, or passes it through a
    /// launcher the adapter cannot build here; the runner tests cover it.
    Staged,
}

fn table() -> Vec<(&'static str, How)> {
    let mut rows = table_head();
    rows.extend(table_tail());
    rows.extend(table_last());
    rows
}

fn table_head() -> Vec<(&'static str, How)> {
    vec![
        ("ansible_lint", Staged),
        ("bicep", Staged),
        ("biome", Staged),
        ("buf", Staged),
        ("buildifier", Staged),
        (
            "cfn_lint",
            Arg(|binary, file, config| cfn_lint_check(binary, &[file], config)),
        ),
        (
            "checkmake",
            Arg(|binary, file, config| checkmake_check(binary, &[file], config)),
        ),
        (
            "clang_format",
            Arg(|binary, file, config| clang_format_check(binary, &[file], Some(config))),
        ),
        ("clang_tidy", Staged),
        ("clippy", Staged),
        (
            "cmakelint",
            Arg(|binary, file, config| cmakelint_check(binary, &[file], config)),
        ),
        (
            "credo",
            Arg(|binary, file, config| credo_check(binary, &[file], config)),
        ),
        (
            "csharpier",
            Arg(|binary, file, config| csharpier_check(binary, &[file], Some(config))),
        ),
        ("dart", Staged),
        ("deadnix", Staged),
        (
            "detekt",
            Arg(|binary, file, config| {
                detekt_check(
                    binary,
                    &[file],
                    config,
                    Path::new("/scratch/report"),
                    &[],
                    None,
                )
                .expect("detekt")
            }),
        ),
        (
            "djlint",
            Arg(|binary, file, config| djlint_check(binary, &[file], Some(config))),
        ),
        (
            "dscanner",
            Arg(|binary, file, config| dscanner_check(binary, &[file], config)),
        ),
        (
            "elvis",
            Arg(|binary, file, config| elvis_check(binary, &[file], config)),
        ),
        ("errcheck", Staged),
        ("eslint", Staged),
        (
            "fortitude",
            Arg(|binary, file, config| fortitude_check(binary, &[file], Some(config))),
        ),
        ("fsharplint", Staged),
        (
            "gersemi",
            Arg(|binary, file, config| gersemi_check(binary, &[file], config)),
        ),
        ("govet", Staged),
        ("gplint", Staged),
        ("graphql_eslint", Staged),
        (
            "hadolint",
            Arg(|binary, file, config| hadolint_check(binary, &[file], config)),
        ),
        (
            "hlint",
            Arg(|binary, file, config| hlint_check(binary, &[file], config)),
        ),
        (
            "julialint",
            Arg(|binary, file, config| {
                julialint_check(binary, Path::new("/s"), Path::new("/r"), config, &[file])
            }),
        ),
        ("kubeconform", Staged),
        (
            "latexindent",
            Arg(|binary, file, config| {
                latexindent_check(binary, file, Path::new("/scratch/cruft"), Some(config))
            }),
        ),
        ("luals", Staged),
        (
            "lychee",
            Arg(|binary, file, config| {
                lychee_check(binary, &[file], Path::new("/scratch"), false, Some(config))
            }),
        ),
        ("markdown_check", Staged),
    ]
}

fn table_tail() -> Vec<(&'static str, How)> {
    vec![
        (
            "docstrfmt",
            Arg(|binary, file, config| docstrfmt_check(binary, &[file], config)),
        ),
        (
            "mbake",
            Arg(|binary, file, config| mbake_check(binary, &[file], config)),
        ),
        (
            "mix_format",
            Arg(|binary, file, config| mix_format_check(binary, &[file], Some(config))),
        ),
        (
            "perlcritic",
            Arg(|binary, file, config| perlcritic_check(binary, &[file], config)),
        ),
        (
            "perltidy",
            Arg(|binary, file, config| perltidy_check(binary, file, Some(config))),
        ),
        ("phpcs", Staged),
        ("phpstan", Staged),
        (
            "pmd",
            Arg(|binary, file, config| pmd_check(binary, &[file], config)),
        ),
        (
            "prettier",
            NoAutoConfig(prettier_flags, "--no-editorconfig"),
        ),
        ("psscriptanalyzer", Staged),
        (
            "pydoclint",
            Arg(|binary, file, config| pydoclint_check(binary, &[file], Some(config))),
        ),
        (
            "qmlformat",
            Arg(|binary, file, config| qmlformat_check(binary, &[file], Some(config))),
        ),
        ("qmllint", Staged),
        ("redocly", Staged),
        (
            "regal",
            Arg(|binary, file, config| regal_lint(binary, &[file], config)),
        ),
        ("remark", Staged),
        ("roslyn", Staged),
        (
            "rubocop",
            Arg(|binary, file, config| rubocop_check(binary, &[file], Some(config))),
        ),
        (
            "rustfmt",
            Arg(|binary, file, config| rustfmt(binary, &[file], config, "2021", true)),
        ),
        ("scalafix", Staged),
        (
            "scalafmt",
            Arg(|binary, file, config| scalafmt_check(binary, &[file], Some(config))),
        ),
        (
            "selene",
            Arg(|binary, file, config| selene_check(binary, &[file], Some(config))),
        ),
        (
            "shellcheck",
            Arg(|binary, file, config| shellcheck_check(binary, &[file], Some(config))),
        ),
    ]
}

fn table_last() -> Vec<(&'static str, How)> {
    vec![
        ("shfmt", Staged),
        ("spotbugs", Staged),
        (
            "sqlfluff",
            Arg(|binary, file, config| sqlfluff_check(binary, &[file], config, "ansi")),
        ),
        ("staticcheck", Staged),
        ("stylelint", Staged),
        (
            "stylua",
            NoAutoConfig(
                |binary, file| stylua_check(binary, &[file], None),
                "--no-editorconfig",
            ),
        ),
        (
            "swift_format",
            Arg(|binary, file, config| swift_format_check(binary, file, Some(config))),
        ),
        (
            "swift_lint",
            Arg(|binary, file, config| swift_lint(binary, &[file], Some(config))),
        ),
        (
            "taplo",
            NoAutoConfig(
                |binary, file| taplo_lint(binary, &[file], None, Path::new("/s")),
                "--no-auto-config",
            ),
        ),
        (
            "tflint",
            Arg(|binary, file, config| tflint_check(binary, "src", &[file], config)),
        ),
        ("tombi", Staged),
        ("trivy_config", Staged),
        ("tsc", Staged),
        (
            "ty",
            Arg(|binary, file, config| ty_check(binary, &[file], &[], Some(config))),
        ),
        (
            "typos",
            Arg(|binary, file, config| typos_check(binary, &[file], Some(config))),
        ),
        ("vale", Staged),
        (
            "yamlfmt",
            Arg(|binary, file, config| yamlfmt_check(binary, &[file], Some(config), false)),
        ),
        (
            "yamllint",
            Arg(|binary, file, config| yamllint_check(binary, &[file], Some(config))),
        ),
        ("zanuda", Staged),
        ("zizmor", Staged),
        (
            "ruff",
            Arg(|binary, file, config| ruff_check(binary, &[file], Some(config), None, "")),
        ),
    ]
}

fn prettier_flags(_binary: &Path, _file: &Path) -> Invocation {
    Invocation {
        argv: prettier_args(None, PRETTIER_CHECK_TAIL),
        cwd_rel: String::new(),
    }
}

fn configured_tools() -> BTreeSet<String> {
    let path = std::env::var("DX_TOOL_CONFIGS").expect("DX_TOOL_CONFIGS must name tool_configs.rs");
    std::fs::read_to_string(dx_testing::resolve_runfiles(&path))
        .expect("read tool_configs.rs")
        .lines()
        .filter_map(|line| line.trim().strip_prefix("id: \""))
        .map(|id| id.trim_end_matches("\",").to_owned())
        .collect()
}

#[test]
fn every_configured_tool_has_a_row() {
    let rows: BTreeSet<String> = table().iter().map(|pair| (pair.0).to_owned()).collect();
    let configured = configured_tools();
    let missing: Vec<_> = configured.difference(&rows).collect();
    let stale: Vec<_> = rows.difference(&configured).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "add a hermetic config row for {missing:?}; remove rows for {stale:?}"
    );
}

#[test]
fn tools_read_only_their_bound_config() {
    let (bin, file, cfg) = (Path::new(BIN), Path::new(FILE), Path::new(CFG));
    for (id, how) in table() {
        match how {
            Arg(build) => {
                let argv = argv_of(&build(bin, file, cfg));
                assert!(
                    argv.iter().any(|arg| arg.contains(CFG)),
                    "{id} must pass the bound config: {argv:?}"
                );
            }
            NoAutoConfig(build, flag) => {
                let argv = argv_of(&build(bin, file));
                assert!(
                    argv.iter().any(|arg| arg == flag),
                    "{id} needs {flag}: {argv:?}"
                );
            }
            Staged => {}
        }
    }
}

fn argv_of(invocation: &Invocation) -> Vec<String> {
    invocation
        .argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}
