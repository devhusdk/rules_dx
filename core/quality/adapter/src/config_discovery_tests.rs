//! Every tool with config metadata reads only the config dx binds. A tool that is added without a
//! row here fails `every_configured_tool_has_a_row`.

use super::*;
use std::collections::BTreeSet;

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

use How::{Arg, NoAutoConfig, Staged};

fn table() -> Vec<(&'static str, How)> {
    let mut rows = table_head();
    rows.extend(table_tail());
    rows
}

fn table_head() -> Vec<(&'static str, How)> {
    vec![
        ("ansible_lint", Staged),
        ("bicep", Staged),
        ("biome", Staged),
        ("buf", Staged),
        ("buildifier", Staged),
        ("cfn_lint", Arg(|b, f, c| cfn_lint_check(b, &[f], c))),
        ("checkmake", Arg(|b, f, c| checkmake_check(b, &[f], c))),
        (
            "clang_format",
            Arg(|b, f, c| clang_format_check(b, &[f], Some(c))),
        ),
        ("clang_tidy", Staged),
        ("clippy", Staged),
        ("cmakelint", Arg(|b, f, c| cmakelint_check(b, &[f], c))),
        ("credo", Arg(|b, f, c| credo_check(b, &[f], c))),
        (
            "csharpier",
            Arg(|b, f, c| csharpier_check(b, &[f], Some(c))),
        ),
        ("dart", Staged),
        ("deadnix", Staged),
        (
            "detekt",
            Arg(|b, f, c| detekt_check(b, &[f], c, Path::new("/scratch/report"))),
        ),
        ("djlint", Arg(|b, f, c| djlint_check(b, &[f], Some(c)))),
        ("dscanner", Arg(|b, f, c| dscanner_check(b, &[f], c))),
        ("elvis", Arg(|b, f, c| elvis_check(b, &[f], c))),
        ("errcheck", Staged),
        ("eslint", Staged),
        (
            "fortitude",
            Arg(|b, f, c| fortitude_check(b, &[f], Some(c))),
        ),
        ("fsharplint", Staged),
        ("gersemi", Arg(|b, f, c| gersemi_check(b, &[f], c))),
        ("govet", Staged),
        ("gplint", Staged),
        ("graphql_eslint", Staged),
        ("hadolint", Arg(|b, f, c| hadolint_check(b, &[f], c))),
        ("hlint", Arg(|b, f, c| hlint_check(b, &[f], c))),
        (
            "julialint",
            Arg(|b, f, c| julialint_check(b, Path::new("/s"), Path::new("/r"), c, &[f])),
        ),
        ("kubeconform", Staged),
        (
            "latexindent",
            Arg(|b, f, c| latexindent_check(b, f, Path::new("/scratch/cruft"), Some(c))),
        ),
        ("luals", Staged),
        (
            "lychee",
            Arg(|b, f, c| lychee_check(b, &[f], Path::new("/scratch"), false, Some(c))),
        ),
        ("markdown_check", Staged),
    ]
}

fn table_tail() -> Vec<(&'static str, How)> {
    vec![
        ("docstrfmt", Arg(|b, f, c| docstrfmt_check(b, &[f], c))),
        ("mbake", Arg(|b, f, c| mbake_check(b, &[f], c))),
        (
            "mix_format",
            Arg(|b, f, c| mix_format_check(b, &[f], Some(c))),
        ),
        ("perlcritic", Arg(|b, f, c| perlcritic_check(b, &[f], c))),
        ("perltidy", Arg(|b, f, c| perltidy_check(b, f, Some(c)))),
        ("phpcs", Staged),
        ("phpstan", Staged),
        ("pmd", Arg(|b, f, c| pmd_check(b, &[f], c))),
        (
            "prettier",
            NoAutoConfig(prettier_flags, "--no-editorconfig"),
        ),
        ("psscriptanalyzer", Staged),
        (
            "pydoclint",
            Arg(|b, f, c| pydoclint_check(b, &[f], Some(c))),
        ),
        (
            "qmlformat",
            Arg(|b, f, c| qmlformat_check(b, &[f], Some(c))),
        ),
        ("qmllint", Staged),
        ("redocly", Staged),
        ("regal", Arg(|b, f, c| regal_lint(b, &[f], c))),
        ("remark", Staged),
        ("roslyn", Staged),
        ("rubocop", Arg(|b, f, c| rubocop_check(b, &[f], Some(c)))),
        ("rustfmt", Arg(|b, f, c| rustfmt(b, &[f], c, "2021", true))),
        ("scalafix", Staged),
        ("scalafmt", Arg(|b, f, c| scalafmt_check(b, &[f], Some(c)))),
        ("selene", Arg(|b, f, c| selene_check(b, &[f], Some(c)))),
        (
            "shellcheck",
            Arg(|b, f, c| shellcheck_check(b, &[f], Some(c))),
        ),
        ("shfmt", Staged),
        ("spotbugs", Staged),
        (
            "sqlfluff",
            Arg(|b, f, c| sqlfluff_check(b, &[f], c, "ansi")),
        ),
        ("staticcheck", Staged),
        ("stylelint", Staged),
        (
            "stylua",
            NoAutoConfig(|b, f| stylua_check(b, &[f], None), "--no-editorconfig"),
        ),
        (
            "swift_format",
            Arg(|b, f, c| swift_format_check(b, f, Some(c))),
        ),
        ("swift_lint", Arg(|b, f, c| swift_lint(b, &[f], Some(c)))),
        (
            "taplo",
            NoAutoConfig(
                |b, f| taplo_lint(b, &[f], None, Path::new("/s")),
                "--no-auto-config",
            ),
        ),
        ("tflint", Arg(|b, f, c| tflint_check(b, "src", &[f], c))),
        ("tombi", Staged),
        ("trivy_config", Staged),
        ("tsc", Staged),
        ("ty", Arg(|b, f, c| ty_check(b, &[f], &[], Some(c)))),
        ("typos", Arg(|b, f, c| typos_check(b, &[f], Some(c)))),
        ("vale", Staged),
        (
            "yamlfmt",
            Arg(|b, f, c| yamlfmt_check(b, &[f], Some(c), false)),
        ),
        ("yamllint", Arg(|b, f, c| yamllint_check(b, &[f], Some(c)))),
        ("zanuda", Staged),
        ("zizmor", Staged),
        (
            "ruff",
            Arg(|b, f, c| ruff_check(b, &[f], Some(c), None, "")),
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
    let rows: BTreeSet<String> = table().iter().map(|(id, _)| (*id).to_owned()).collect();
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
