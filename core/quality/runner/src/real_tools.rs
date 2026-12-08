#![expect(
    clippy::unnecessary_wraps,
    reason = "fakes implement the spawn function-pointer signature"
)]

#[path = "real/tests/common.rs"]
mod common;
#[path = "real/tests/js.rs"]
mod js;
#[path = "real/tests/keep_sorted.rs"]
mod keep_sorted;
#[path = "real/tests/python.rs"]
mod python;
#[path = "real/tests/replay.rs"]
mod replay;
#[path = "real/tests/shell.rs"]
mod shell;
#[path = "real/tests/tombi.rs"]
mod tombi;
#[path = "real/tests/tool_env.rs"]
mod tool_env;

use super::real_core::*;
use super::real_fixtures::*;
use super::*;
use crate::{full_selection, run_convergence, synthetic::per_path};
use core::cell::RefCell;
use core::fmt::Write as _;
use quality_adapter::parsers::buildifier::parse_buildifier;
use quality_commands::exec::{MirrorContents, MirrorFile};
use quality_parsers_markup::eslint::parse_eslint;
use quality_parsers_scripting::ruff::parse_ruff;
use quality_result::MAX_COMPLETED_ROUNDS;
use quality_result::encode_validated;
use quality_result::proto::Convergence;

use common::*;

fn fake_check(ok: bool, message: &str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(message))
    }
}

const HADOLINT_DIRTY: &str = concat!(
    "FROM ubuntu:24.04@sha256:",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
    "RUN curl -sSL https://example.com/a.tgz | tar xz\n",
);
const HADOLINT_UNPINNED: &str =
    "FROM ubuntu:24.04\nRUN curl -sSL https://example.com/a.tgz | tar xz\n";

const CHECKMAKE_DIRTY: &str = "all:\n\t@true\n";

const GERSEMI_DIRTY: &str = "BAD\n";

const ELVIS_DIRTY: &str = "-module(a).\nf() -> io:format(\"x\").\n";

const REDOCLY_ROOT: &str = "openapi: 3.1.0\ninfo:\n  title: Pets\n  version: '1'\npaths: {}\n";

static RUSTFMT_SESSION_LOG: SpawnLog = std::sync::Mutex::new(Vec::new());

const DEADNIX_DIRTY: &str = "let\n  a = 1;\nin\n2\n";

const KUBECONFORM_CONFIG_REL: &str = "k8s/schemas.kubeconform.json";
const KUBECONFORM_MANIFEST: &str = "apiVersion: v1\nkind: Pod\nmetadata:\n  name: a\n---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\nspec:\n  replicas: \"2\"\n";

static KUBECONFORM_SPAWNS: SpawnCount = SpawnCount::new();

const CFN_TEMPLATE: &str = "AWSTemplateFormatVersion: \"2010-09-09\"\nResources:\n  Bucket:\n    Type: AWS::S3::Bucket\n    Properties:\n      Bogus: x\n";
const CFN_CLEAN: &str =
    "AWSTemplateFormatVersion: \"2010-09-09\"\nResources:\n  Bucket:\n    Type: AWS::S3::Bucket\n";

static CFN_LINT_SPAWNS: SpawnCount = SpawnCount::new();

const BICEP_CLEAN: &str = "param name string\noutput value string = name\n";
const BICEP_DIRTY: &str = "param  name  string\noutput value string = name\n";
const BICEP_UNUSED: &str = "param unused string\n";
const BICEP_REGISTRY: &str = "module m 'br:mcr.microsoft.com/bicep/avm/res/foo:1.0' = {}\n";

const CMAKELINT_DIRTY: &str = "cmake_minimum_required(VERSION 3.20)\nSET(A b)\n";
const CMAKELINT_CLEAN: &str = "cmake_minimum_required(VERSION 3.20)\n";

static CMAKELINT_SPAWNS: SpawnCount = SpawnCount::new();

const SQL_DIRTY: &str = "select a,b from t\n";
const SQL_CLEAN: &str = "select a from t\n";

static SQLFLUFF_SPAWNS: SpawnCount = SpawnCount::new();

const SQLFLUFF_CONFIG: &str = "[sqlfluff]\ntemplater = raw\n";

thread_local! {
    static SQLFLUFF_FORMAT_ARGV: RefCell<Vec<Vec<String>>> = const { RefCell::new(Vec::new()) };
}

thread_local! {
    static SQLFLUFF_DIALECT_RUNS: RefCell<Vec<(String, Vec<String>)>> =
        const { RefCell::new(Vec::new()) };
}

thread_local! {
    static SQLFLUFF_NESTED_ARGV: RefCell<Vec<Vec<String>>> = const { RefCell::new(Vec::new()) };
}

const TYPST_DIRTY: &str = "#let   x = 1\n";
const TYPST_CLEAN: &str = "#let x = 1\n";
const TYPST_ERRONEOUS: &str = "#let x = (erroneous\n";

const NIXFMT_CLEAN: &str = "{ a = 1; }\n";

const TOPIARY_CLEAN: &str = "let x = 1\n";

static TFLINT_SPAWNS: SpawnCount = SpawnCount::new();

const LATEX_DIRTY: &str = "\\begin{itemize}\n\\item one\n\\end{itemize}\n";
const LATEX_CLEAN: &str = "\\begin{itemize}\n\t\\item one\n\\end{itemize}\n";

const CHKTEX_DIRTY: &str = "See \\ref{a}.\n";
const CHKTEX_WARNING: &str = ":1:5:5:Warning:2:Non-breaking space (`~') should have been used.\n";

const DIALYZER_SRC: &str = "-module(a).\n\nf() -> ok.\ng() ->\n    foo:bar(1), ok.\n";

const ANSIBLE_CLEAN_SARIF: &str =
    r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"ansible-lint"}},"results":[]}]}"#;

thread_local! {
    static TERRAFORM_CALLS: RefCell<Vec<Vec<String>>> =
        const { RefCell::new(Vec::new()) };
}

type SpawnLog = std::sync::Mutex<Vec<(bool, PathBuf, usize)>>;

#[test]
fn escaping_paths_fail_the_action() {
    let backend = backend_for("rustfmt", rustfmt_tool(), roundtrip_rustfmt);
    let err = backend
        .diagnose("rustfmt", "format", &single("../evil.rs", "x\n"))
        .expect_err("escape fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    let fix_err = backend
        .apply_fix("rustfmt", "../evil.rs", "x\n", "format")
        .expect_err("escape fails");
    assert!(matches!(fix_err, RunnerError::ToolExecution { .. }));
}

#[test]
fn escaping_tool_files_fail_the_action() {
    let tool = RealTool {
        tool_files: vec![("../evil".to_owned(), b"".to_vec())],
        edition: Some("2021".to_owned()),
        ..plain_tool()
    };
    let backend = backend_for("rustfmt", tool, roundtrip_rustfmt);
    let err = backend
        .diagnose("rustfmt", "format", &single("src/main.rs", "x\n"))
        .expect_err("escape fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("materialize"));
}

#[test]
fn unusable_scratch_parent_fails_the_action() {
    let backend = RealBackend {
        tools: BTreeMap::from([("rustfmt".to_owned(), rustfmt_tool())]),
        scratch_parent: PathBuf::from("/nonexistent-dx-scratch-parent"),
        scratch_roots: RefCell::default(),
        replay: None,
        spawn: roundtrip_rustfmt,
        argv_limit: commands::windows_argv_limit,
        shard: String::new(),
        unsafe_fixes: false,
        last_stderr: RefCell::default(),
    };
    let err = backend
        .diagnose("rustfmt", "format", &single("src/main.rs", "x\n"))
        .expect_err("scratch fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("scratch"));
    let fix_err = backend
        .apply_fix("rustfmt", "src/main.rs", "x\n", "format")
        .expect_err("scratch fails");
    assert!(matches!(fix_err, RunnerError::ToolExecution { .. }));
}

#[test]
fn escaping_configs_fail_the_action() {
    let tool = RealTool {
        config_rel: Some("../evil.toml".to_owned()),
        ..plain_tool()
    };
    let backend = backend_for("taplo", tool, taplo_either);
    let err = backend
        .diagnose("taplo", "lint", &single("a.toml", "a = 1\n"))
        .expect_err("escape fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("scratch config"));
    let hinted_tool = RealTool {
        config_rel: Some("../evil.toml".to_owned()),
        edition: Some("2021".to_owned()),
        ..plain_tool()
    };
    let hinted_backend = backend_for("rustfmt", hinted_tool, rustfmt_hinted);
    let hinted_err = hinted_backend
        .diagnose("rustfmt", "format", &single("src/main.rs", "x\n"))
        .expect_err("escape fails");
    assert!(matches!(hinted_err, RunnerError::ToolExecution { .. }));
}

#[test]
fn unexpected_rustfmt_fix_failure_surfaces_status_and_stderr() {
    let backend = backend_for("rustfmt", rustfmt_tool(), failing_fix);
    let err = backend
        .apply_fix("rustfmt", "src/main.rs", "x  \n", "format")
        .expect_err("rustfmt failure surfaces");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(
        err.to_string()
            .ends_with("rustfmt failed with exit 1: syntax error"),
        "{err}"
    );
}

#[test]
fn fix_without_output_file_fails_the_action() {
    let backend = backend_for("rustfmt", rustfmt_tool(), deleting_fix);
    let err = backend
        .apply_fix("rustfmt", "src/main.rs", "x\n", "format")
        .expect_err("re-read fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("re-read"));
}

#[test]
fn non_utf8_fix_fails_the_action() {
    let backend = backend_for("rustfmt", rustfmt_tool(), binary_fix);
    let err = backend
        .apply_fix("rustfmt", "src/main.rs", "x\n", "format")
        .expect_err("encoding fails");
    assert!(matches!(err, RunnerError::ToolOutput { .. }));
}

fn rubocop_crash(
    _argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: b"1 error occurred:\nAn error occurred while Style/Foo cop was inspecting a.rb.\n"
            .to_vec(),
    })
}

#[test]
fn rubocop_fix_fails_on_a_cop_crash_despite_exit_one() {
    let backend = backend_for("rubocop", plain_tool(), rubocop_crash);
    let err = backend
        .apply_fix("rubocop", "a.rb", "x = 1\n", "format")
        .expect_err("crash fails the fix");
    assert!(matches!(err, RunnerError::ToolExecution { .. }), "{err}");
    assert!(err.to_string().contains("cop crashed"), "{err}");
}

fn buildifier_fix_ok(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    std::fs::write(last_file(argv), "fixed\n")?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn taplo_fix_ok(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    std::fs::write(last_file(argv), "a = 1\n")?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn check_ok_fix_missing(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    if argv.iter().any(|arg| arg == "--check") {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "fix binary gone"))
}

fn check_ok_fix_poisons(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let file = last_file(argv);
    if argv.iter().any(|arg| arg == "--check") {
        let bytes = std::fs::read(&file)?;
        if bytes == b"POISON\n" {
            return Err(io::Error::other("poisoned terminal"));
        }
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    std::fs::write(&file, b"POISON\n")?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
fn buildifier_fix_rewrites_the_file() {
    let backend = backend_for("buildifier", plain_tool(), buildifier_fix_ok);
    let fixed = backend
        .apply_fix("buildifier", "a.bzl", "x = 1\n", "format")
        .expect("fixed");
    assert_eq!(fixed, "fixed\n");
}

#[test]
fn taplo_fix_rewrites_the_file() {
    let backend = backend_for("taplo", plain_tool(), taplo_fix_ok);
    let fixed = backend
        .apply_fix("taplo", "a.toml", "a=1\n", "lint")
        .expect("fixed");
    assert_eq!(fixed, "a = 1\n");
}

fn gplint_tool() -> RealTool {
    bound_tool("cfg/gplint.json", br#"{"no-unnamed-features": "error"}"#)
}

#[test]
fn gplint_reports_findings_with_the_bound_config_and_never_fixes() {
    let backend = backend_for("gplint", gplint_tool(), roundtrip_gplint);
    let findings = backend
        .diagnose(
            "gplint",
            "lint",
            &single(
                "features/a.feature",
                "Feature:\n  Scenario: s\n    Given x\n",
            ),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "gplint");
    assert_eq!(findings[0].rule_id, "no-unnamed-features");
    assert_eq!(findings[0].path, "features/a.feature");
    assert_eq!(
        backend
            .diagnose(
                "gplint",
                "lint",
                &single("features/a.feature", "Feature: a\n  Scenario: s\n")
            )
            .expect("diagnosed"),
        []
    );
    let dirty = "Feature:\n  Scenario: s\n    Given x\n";
    assert_eq!(
        backend
            .apply_fix("gplint", "features/a.feature", dirty, "lint")
            .expect("check-only"),
        dirty
    );
}

#[test]
fn gplint_consumer_config_replaces_the_defaults() {
    let tool = RealTool {
        config_rel: Some("cfg/gplint.json".to_owned()),
        tool_files: vec![("cfg/gplint.json".to_owned(), b"{}".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("gplint", tool, roundtrip_gplint);
    assert_eq!(
        backend
            .diagnose(
                "gplint",
                "lint",
                &single("features/a.feature", "Feature:\n  Scenario: s\n")
            )
            .expect("diagnosed"),
        []
    );
}

fn selene_mirrors(tool: &RealTool, staged: &[MirrorFile]) -> Vec<String> {
    RealBackend::mirror_tool_files("selene", tool, staged, Path::new("/s"))
        .iter()
        .map(|mirror| mirror.mirror_rel.to_string_lossy().into_owned())
        .collect()
}

fn staged_file(rel: &str) -> MirrorFile {
    MirrorFile {
        mirror_rel: PathBuf::from(rel),
        contents: MirrorContents::Bytes(Vec::new()),
    }
}

fn shfmt_editorconfig_bytes(tool: &RealTool) -> Vec<u8> {
    root_editorconfig_bytes("shfmt", tool, &[])
}

fn root_editorconfig_bytes(tool_id: &str, tool: &RealTool, staged: &[MirrorFile]) -> Vec<u8> {
    let mirrors = RealBackend::mirror_tool_files(tool_id, tool, staged, Path::new("/s"));
    let found: Vec<_> = mirrors
        .iter()
        .filter(|mirror| mirror.mirror_rel == Path::new(".editorconfig"))
        .collect();
    assert_eq!(found.len(), 1, "one .editorconfig");
    match found[0].contents {
        MirrorContents::Bytes(ref bytes) => bytes.clone(),
        MirrorContents::Link(_) => panic!("bytes"),
    }
}

#[test]
fn fantomas_gets_a_root_editorconfig_with_lf_newlines() {
    assert_eq!(
        root_editorconfig_bytes("fantomas", &plain_tool(), &[]),
        b"root = true\n\n[*.{fs,fsi,fsx}]\nend_of_line = lf\n"
    );
    let mirrors = RealBackend::mirror_tool_files(
        "fantomas",
        &plain_tool(),
        &[staged_file(".editorconfig")],
        Path::new("/s"),
    );
    assert!(
        mirrors
            .iter()
            .all(|mirror| mirror.mirror_rel != Path::new(".editorconfig"))
    );
}

#[test]
fn shfmt_gets_the_bound_config_as_its_only_root_editorconfig() {
    let bound = RealTool {
        config_rel: Some("core/quality/configs/shfmt/config.editorconfig".to_owned()),
        tool_files: vec![(
            "core/quality/configs/shfmt/config.editorconfig".to_owned(),
            b"[*]\nindent_style = tab\n".to_vec(),
        )],
        ..plain_tool()
    };
    assert_eq!(
        shfmt_editorconfig_bytes(&bound),
        b"root = true\n[*]\nindent_style = tab\n"
    );
    let user = RealTool {
        config_rel: Some(".editorconfig".to_owned()),
        tool_files: vec![(
            ".editorconfig".to_owned(),
            b"[*]\nindent_size = 2\n".to_vec(),
        )],
        ..plain_tool()
    };
    assert_eq!(
        shfmt_editorconfig_bytes(&user),
        b"root = true\n[*]\nindent_size = 2\n"
    );
    assert_eq!(shfmt_editorconfig_bytes(&plain_tool()), b"root = true\n");
}

fn shipped_std() -> (String, Vec<u8>) {
    (staging::SELENE_STD_STAGED.to_owned(), b"std".to_vec())
}

#[test]
fn selene_user_config_gets_the_std_at_the_root() {
    let tool = RealTool {
        config_rel: Some("cfg/selene.toml".to_owned()),
        tool_files: vec![
            (
                "cfg/selene.toml".to_owned(),
                b"std = \"lua53+lua54\"".to_vec(),
            ),
            shipped_std(),
        ],
        ..plain_tool()
    };
    assert_eq!(selene_mirrors(&tool, &[]), ["cfg/selene.toml", "lua54.yml"]);
}

#[test]
fn selene_user_shipped_std_is_not_shadowed() {
    for shipped in ["lua54.yaml", "cfg/lua54.yml", "lua54.toml"] {
        let tool = RealTool {
            config_rel: Some("cfg/selene.toml".to_owned()),
            tool_files: vec![
                ("cfg/selene.toml".to_owned(), Vec::new()),
                (shipped.to_owned(), Vec::new()),
                shipped_std(),
            ],
            ..plain_tool()
        };
        assert_eq!(
            selene_mirrors(&tool, &[]),
            ["cfg/selene.toml", shipped],
            "{shipped}"
        );
        let bare = RealTool {
            config_rel: Some("cfg/selene.toml".to_owned()),
            tool_files: vec![shipped_std()],
            ..plain_tool()
        };
        assert!(
            selene_mirrors(&bare, &[staged_file(shipped)]).is_empty(),
            "{shipped}"
        );
    }
}

#[test]
fn tools_without_a_bound_config_never_get_a_runner_default() {
    for &tool_id in staging::BASE_TOOLS {
        let backend = backend_for(tool_id, plain_tool(), missing_spawn);
        let empty = BTreeMap::new();
        let staged = backend
            .stage_scratch(tool_id, &plain_tool(), &empty, &empty, &empty)
            .expect("scratch");
        let err = backend
            .config_abs(tool_id, &plain_tool(), &staged.scratch)
            .expect_err("no config");
        assert!(
            err.to_string().contains("no bound config"),
            "{tool_id}: {err}"
        );
    }
}

#[test]
fn selene_embedded_std_is_the_merged_file() {
    let std = core::str::from_utf8(include_bytes!("../../../../lua/private/quality/lua54.yml"))
        .expect("utf8");
    assert!(!std.lines().any(|line| line.starts_with("base:")));
    assert!(std.contains("lua54"));
}

#[test]
fn pmd_shipped_config_covers_unused_code() {
    let text = core::str::from_utf8(include_bytes!("../../configs/pmd/config.xml")).expect("utf8");
    for rule in [
        "UnusedPrivateMethod",
        "UnusedPrivateField",
        "UnusedLocalVariable",
        "UnusedFormalParameter",
        "UnusedAssignment",
    ] {
        assert!(
            text.contains(&format!("bestpractices.xml/{rule}\"")),
            "{rule}"
        );
    }
}

#[test]
fn gplint_crashes_are_never_clean() {
    let backend = backend_for("gplint", gplint_tool(), roundtrip_gplint);
    let err = backend
        .diagnose("gplint", "lint", &single("features/a.feature", "BROKEN\n"))
        .expect_err("empty stdout fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }), "{err}");
    assert!(err.to_string().contains("Error running gplint"), "{err}");
}

#[test]
fn fix_failure_aborts_real_convergence() {
    let backend = backend_for("rustfmt", rustfmt_tool(), check_ok_fix_missing);
    let stages = vec![stage("rustfmt", &["rust"], &["src/main.rs"])];
    let files = vec![file("src/main.rs", "x  \n")];
    let err = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect_err("fix fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("spawn"));
}

#[test]
fn check_spawn_failure_aborts_initial_diagnose() {
    let backend = backend_for("rustfmt", rustfmt_tool(), missing_spawn);
    let stages = vec![stage("rustfmt", &["rust"], &["src/main.rs"])];
    let files = vec![file("src/main.rs", "x\n")];
    let err = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect_err("check spawn fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("spawn"));
}

#[test]
fn terminal_check_failure_aborts_the_pipeline() {
    let backend = backend_for("rustfmt", rustfmt_tool(), check_ok_fix_poisons);
    let stages = vec![stage("rustfmt", &["rust"], &["src/main.rs"])];
    let files = vec![file("src/main.rs", "x\n")];
    let err = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect_err("terminal check fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("spawn"));
}

#[test]
fn reanchor_reports_unstaged_file_without_panicking() {
    let pairs = vec![("a.py".to_owned(), PathBuf::from("/scratch/a.py"))];
    let err = reanchor("ty", &pairs, "b.py").expect_err("unknown path fails");
    assert!(matches!(err, RunnerError::UnplaceableFinding { .. }));
}

/// The fixtures that report a path inside JSON must escape it, because a Windows path holds
/// backslashes and a bare one either fails the parse or decodes as an escape such as `\b`.
#[test]
fn json_reporting_fixtures_escape_a_path_that_names_a_backslash() {
    let dir = tempfile::Builder::new()
        .prefix("dx-backslash-")
        .tempdir_in(std::env::temp_dir())
        .expect("claim backslash fixture");
    let file = dir.path().join("a\\b.py");
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).expect("claim backslash fixture parent");
    }
    std::fs::write(&file, "import os\nlet unusedVar = 1;\n").expect("write backslash fixture");
    let absolute = file.to_string_lossy().into_owned();
    let ambient: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let env = exec::hermetic_env(dir.path(), &[], &ambient);
    let path = file.as_os_str().to_owned();
    let buildifier_argv = [OsString::from("buildifier"), path.clone()];
    let eslint_argv = [
        OsString::from("eslint"),
        OsString::from("-f"),
        OsString::from("json"),
        OsString::from("-c"),
        path.clone(),
        path.clone(),
    ];
    let ruff_argv = [OsString::from("ruff"), path];

    let eslint = roundtrip_eslint(&eslint_argv, dir.path(), &env).expect("eslint fixture runs");
    let buildifier =
        buildifier_plain(&buildifier_argv, dir.path(), &env).expect("buildifier fixture runs");
    let ruff = ruff_behavior(&ruff_argv).expect("ruff fixture runs");

    let reports = [
        (
            "eslint",
            parse_eslint(&eslint.stdout, Some(1), &[absolute.as_str()]),
            absolute.as_str(),
        ),
        (
            "buildifier",
            parse_buildifier(&buildifier.stdout, &[], &[absolute.as_str()]),
            absolute.as_str(),
        ),
        (
            "ruff",
            parse_ruff(&ruff.stdout, Some(1), &[absolute.as_str()], &[]),
            absolute.as_str(),
        ),
    ];
    for (tool, parsed, want) in reports {
        let findings =
            parsed.unwrap_or_else(|err| panic!("{tool} fixture wrote unparseable JSON: {err}"));
        assert_eq!(findings[0].file, want, "{tool} lost the path");
    }
}

#[test]
#[cfg(unix)]
fn qmllint_settings_replace_read_only_copies_and_links() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().expect("scratch");
    let config = dir.path().join("qmllint.ini");
    std::fs::write(&config, b"[General]\n").expect("config");
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o444)).expect("chmod");
    let source = dir.path().join("app").join("Main.qml");
    std::fs::create_dir_all(source.parent().expect("parent")).expect("mkdir");
    let sources = vec![("app/Main.qml".to_owned(), source)];
    let target = dir.path().join("app").join(".qmllint.ini");
    for _ in 0..2 {
        staging::place_qmllint_settings("qmllint", &config, &sources).expect("place");
        let mode = std::fs::metadata(&target)
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o644);
    }
    let outside = dir.path().join("outside.ini");
    std::fs::write(&outside, b"keep\n").expect("outside");
    std::fs::remove_file(&target).expect("remove");
    std::os::unix::fs::symlink(&outside, &target).expect("plant link");
    staging::place_qmllint_settings("qmllint", &config, &sources).expect("place over link");
    assert_eq!(std::fs::read(&outside).expect("outside"), b"keep\n");
    assert!(
        !std::fs::symlink_metadata(&target)
            .expect("target")
            .file_type()
            .is_symlink()
    );
    assert_eq!(std::fs::read(&target).expect("target"), b"[General]\n");
}

#[test]
fn qml_import_roots_come_from_declared_module_uris() {
    let dir = tempfile::tempdir().expect("scratch");
    let write = |rel: &str, text: &str| {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, text).expect("write");
        (rel.to_owned(), path)
    };
    let context = vec![
        write("mods/Foo/qmldir", "module Foo\nBar 1.0 Bar.qml\n"),
        write("mods/Foo/Bar.qml", "import QtQuick\nItem {}\n"),
        write("libs/Acme/Ui/qmldir", "# comment\nmodule Acme.Ui\n"),
        write("plain/qmldir", "Thing 1.0 Thing.qml\n"),
    ];
    let roots = staging::qml_import_roots("qmllint", &context).expect("roots");
    assert_eq!(
        roots,
        vec![dir.path().join("mods"), dir.path().join("libs")]
    );
    let unmatched = vec![
        write("app/qmldir", "module App\n"),
        write("elsewhere/qmldir", "module Foo.Bar\n"),
    ];
    let skipped = staging::qml_import_roots("qmllint", &unmatched).expect("roots");
    assert!(skipped.is_empty(), "{skipped:?}");
}

fn buf_broken_import(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let root = PathBuf::from(
        argv.last()
            .ok_or_else(|| io::Error::other("buf got no root"))?,
    );
    let item = root.join("item").join("v1").join("item.proto");
    let record = format!(
        "{{\"path\":{},\"start_line\":5,\"start_column\":19,\"type\":\"COMPILE\",\"message\":\"syntax error: unexpected '{{'\"}}\n",
        serde_json::to_string(&item.display().to_string())?
    );
    Ok(ChildOutput {
        code: Some(100),
        stdout: record.into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn buf_lint_names_a_broken_import() {
    const ORDER: &str =
        "syntax = \"proto3\";\n\npackage order.v1;\n\nimport \"item/v1/item.proto\";\n";
    const BROKEN: &str = "syntax = \"proto3\";\n\npackage item.v1;\n\nmessage Item {\n";
    let backend = backend_for("buf", plain_tool(), buf_broken_import);
    let resolve = single("item/v1/item.proto", BROKEN);
    let err = backend
        .diagnose_with_resolve(
            "buf",
            "lint",
            &single("order/v1/order.proto", ORDER),
            &BTreeMap::new(),
            &resolve,
        )
        .expect_err("broken import fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }), "{err}");
    let text = err.to_string();
    assert!(!text.contains("invalid tool output"), "{text}");
    assert!(text.contains("item/v1/item.proto:5:19"), "{text}");
    assert!(!text.contains("unchecked file"), "{text}");
}

#[test]
fn buf_refuses_bsr_deps_before_spawning() {
    const PROTO: &str = "syntax = \"proto3\";\n\npackage a.v1;\n";
    for capability in ["format", "lint", "typecheck"] {
        let tool = bound_tool(
            "buf.yaml",
            b"version: v2\ndeps:\n  - buf.build/googleapis/googleapis\n",
        );
        let backend = backend_for("buf", tool, |_, _, _| {
            Err(io::Error::other("buf must not be spawned"))
        });
        let err = backend
            .diagnose("buf", capability, &single("a/v1/a.proto", PROTO))
            .expect_err("deps are refused");
        assert!(err.to_string().contains("proto_library deps"), "{err}");
    }
}

fn buf_format_in_scratch_cache(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let cache = env
        .iter()
        .find(|entry| {
            let key = &entry.0;
            key == "BUF_CACHE_DIR"
        })
        .map(|entry| {
            let value = &entry.1;
            PathBuf::from(value)
        })
        .ok_or_else(|| io::Error::other("BUF_CACHE_DIR is not set"))?;
    fake_check(cache.is_dir(), &cache.display().to_string())?;
    fake_check(
        cache.ends_with("dx-buf/cache"),
        &cache.display().to_string(),
    )?;
    let file = argv
        .iter()
        .position(|arg| arg == "--path")
        .and_then(|at| argv.get(at + 1))
        .ok_or_else(|| io::Error::other("buf format got no --path"))?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: std::fs::read(file)?,
        stderr: Vec::new(),
    })
}

#[test]
fn buf_runs_with_a_scratch_cache_dir() {
    let backend = backend_for("buf", plain_tool(), buf_format_in_scratch_cache);
    let findings = backend
        .diagnose(
            "buf",
            "format",
            &single("a/v1/a.proto", "syntax = \"proto3\";\n"),
        )
        .expect("formatted file passes");
    assert!(findings.is_empty(), "{findings:?}");
}

fn buf_breaking_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let clean = ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let Some(at) = argv.iter().position(|arg| arg == "--against") else {
        return Ok(clean);
    };
    fake_check(Path::new(&argv[at + 1]).is_absolute(), &format!("{argv:?}"))?;
    let base = std::fs::read_to_string(&argv[at + 1])?;
    let head_path = PathBuf::from(
        argv.last()
            .ok_or_else(|| io::Error::other("buf got no root"))?,
    )
    .join("hello")
    .join("v1")
    .join("hello.proto");
    let head = std::fs::read_to_string(&head_path)?;
    if !base.contains("string name = 2;") || head.contains("name") {
        return Ok(clean);
    }
    let record = format!(
        "{{\"path\":{},\"start_line\":5,\"start_column\":1,\"type\":\"FIELD_NO_DELETE\",\"message\":\"Previously present field \\\"2\\\" with name \\\"name\\\" was deleted.\"}}\n",
        serde_json::to_string(&head_path.display().to_string())?
    );
    Ok(ChildOutput {
        code: Some(100),
        stdout: record.into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn buf_breaking_runs_only_with_a_base_image_and_honours_reserved() {
    const BASE: &str =
        "syntax = \"proto3\";\n\npackage hello.v1;\n\nmessage Hello {\n  string name = 2;\n}\n";
    const REMOVED: &str = "syntax = \"proto3\";\n\npackage hello.v1;\n\nmessage Hello {\n}\n";
    const RESERVED: &str = "syntax = \"proto3\";\n\npackage hello.v1;\n\nmessage Hello {\n  reserved 2;\n  reserved \"name\";\n}\n";
    let image = tempfile::tempdir().expect("scratch");
    let image = image.path().join("base.binpb");
    std::fs::write(&image, BASE).expect("write base image");
    let run = |head: &str, base: Option<&Path>| {
        let mut tool = plain_tool();
        if let Some(base) = base {
            tool.extra_env = vec![(
                "DX_BUF_BREAKING_AGAINST".to_owned(),
                base.to_string_lossy().into_owned(),
            )];
        }
        backend_for("buf", tool, buf_breaking_fake)
            .diagnose("buf", "lint", &single("hello/v1/hello.proto", head))
            .expect("diagnosed")
    };
    let found = run(REMOVED, Some(&image));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].rule_id, "FIELD_NO_DELETE");
    assert_eq!(run(RESERVED, Some(&image)), []);
    assert_eq!(run(REMOVED, None), []);
}

fn hadolint_config_arg(argv: &[OsString]) -> PathBuf {
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .expect("hadolint always gets --config");
    PathBuf::from(&argv[at + 1])
}

fn hadolint_report(argv: &[OsString], env: &[(OsString, OsString)]) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    for key in ["XDG_CONFIG_HOME", "HADOLINT_IGNORE"] {
        fake_check(
            env.iter()
                .all(|entry| !entry.0.to_string_lossy().eq_ignore_ascii_case(key)),
            &format!("{key} never reaches hadolint"),
        )?;
    }
    let file = last_file(argv);
    fake_check(
        argv[argv.len() - 2] == OsString::from("--"),
        "hadolint argv must separate the file with --",
    )?;
    let dirty = std::fs::read_to_string(&file)?.contains("| tar");
    let stdout = if dirty {
        serde_json::json!([{
            "code": "DL4006",
            "column": 1,
            "file": file,
            "level": "warning",
            "line": 2,
            "message": "Set the SHELL option -o pipefail before RUN with a pipe in it.",
        }])
        .to_string()
    } else {
        "[]".to_owned()
    };
    Ok(ChildOutput {
        code: Some(i32::from(dirty)),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}

fn hadolint_defaults(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let config = hadolint_config_arg(argv);
    fake_check(
        config.ends_with("cfg/.hadolint.yaml"),
        &format!("hadolint reads the bound config, got {config:?}"),
    )?;
    let staged = std::fs::read(&config)?;
    fake_check(staged.is_empty(), "default hadolint config is not empty")?;
    hadolint_report(argv, env)
}

fn hadolint_bound(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let config = hadolint_config_arg(argv);
    fake_check(
        config.ends_with("cfg/.hadolint.yaml"),
        &format!("{config:?}"),
    )?;
    let staged = std::fs::read(&config)?;
    fake_check(
        staged == b"ignored:\n  - DL3008\n",
        "bound hadolint config was not staged",
    )?;
    hadolint_report(argv, env)
}

#[test]
fn hadolint_check_runs_with_the_bound_config_and_is_check_only() {
    let backend = backend_for(
        "hadolint",
        bound_tool("cfg/.hadolint.yaml", b""),
        hadolint_defaults,
    );
    let findings = backend
        .diagnose(
            "hadolint",
            "lint",
            &single("img/Dockerfile", HADOLINT_DIRTY),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "hadolint");
    assert_eq!(findings[0].rule_id, "DL4006");
    assert_eq!(findings[0].path, "img/Dockerfile");
    assert_eq!(
        backend
            .diagnose(
                "hadolint",
                "lint",
                &single(
                    "img/Dockerfile",
                    HADOLINT_DIRTY.lines().next().expect("FROM line")
                )
            )
            .expect("diagnosed"),
        []
    );
    assert_eq!(
        backend
            .apply_fix("hadolint", "img/Dockerfile", HADOLINT_DIRTY, "lint")
            .expect("check-only"),
        HADOLINT_DIRTY
    );
}

#[test]
fn hadolint_bound_config_reaches_the_tool() {
    let tool = RealTool {
        config_rel: Some("cfg/.hadolint.yaml".to_owned()),
        tool_files: vec![(
            "cfg/.hadolint.yaml".to_owned(),
            b"ignored:\n  - DL3008\n".to_vec(),
        )],
        ..plain_tool()
    };
    let backend = backend_for("hadolint", tool, hadolint_bound);
    let findings = backend
        .diagnose("hadolint", "lint", &single("Dockerfile", HADOLINT_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "DL4006");
}

#[test]
fn hadolint_runs_the_dockerfile_guard() {
    let tool = RealTool {
        config_rel: Some("cfg/.hadolint.yaml".to_owned()),
        tool_files: vec![(
            "cfg/.hadolint.yaml".to_owned(),
            b"ignored:\n  - DL3008\n".to_vec(),
        )],
        ..plain_tool()
    };
    let findings = backend_for("hadolint", tool, hadolint_bound)
        .diagnose("hadolint", "lint", &single("Dockerfile", HADOLINT_UNPINNED))
        .expect("diagnosed");
    let rules: Vec<&str> = findings.iter().map(|item| item.rule_id.as_str()).collect();
    assert_eq!(rules, ["DL4006", "guard/unpinned_image"], "{findings:?}");
    let guard = &findings[1];
    assert_eq!(guard.path, "Dockerfile");
    assert_eq!(
        guard.severity,
        quality_result::proto::Severity::Error as i32
    );
}

fn checkmake_config_arg(argv: &[OsString]) -> PathBuf {
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .expect("checkmake always gets --config");
    PathBuf::from(&argv[at + 1])
}

fn checkmake_report(
    argv: &[OsString],
    env: &[(OsString, OsString)],
    confirm_config: bool,
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    for key in ["HOME", "XDG_CONFIG_HOME"] {
        fake_check(
            env.iter()
                .all(|entry| !entry.0.to_string_lossy().eq_ignore_ascii_case(key)),
            &format!("{key} never reaches checkmake"),
        )?;
    }
    fake_check(
        &argv[1..4] == ["--debug", "--output", "json"],
        "checkmake must request json output",
    )?;
    let file = last_file(argv);
    fake_check(
        argv[argv.len() - 2] == OsString::from("--"),
        "checkmake argv must separate the file with --",
    )?;
    let dirty = std::fs::read_to_string(&file)?.contains("all:");
    let stdout = if dirty {
        serde_json::json!([{
            "rule": "minphony",
            "violation": "Required target \"all\" must be declared PHONY.",
            "file_name": file,
            "line_number": 1,
        }])
        .to_string()
    } else {
        String::new()
    };
    let stderr = if confirm_config {
        format!(
            "2026/10/28 00:00:00 Using configuration file: {:?}\n",
            checkmake_config_arg(argv)
        )
    } else {
        "2026/10/28 00:00:00 Unable to parse config file \"checkmake.ini\", running with defaults\n"
            .to_owned()
    };
    Ok(ChildOutput {
        code: Some(i32::from(dirty)),
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
    })
}

fn checkmake_defaults(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let config = checkmake_config_arg(argv);
    fake_check(
        config.ends_with("cfg/checkmake.ini"),
        &format!("checkmake reads the bound config, got {config:?}"),
    )?;
    fake_check(
        std::fs::read(&config)?.is_empty(),
        "default checkmake config is not empty",
    )?;
    checkmake_report(argv, env, true)
}

fn checkmake_bound(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let config = checkmake_config_arg(argv);
    fake_check(
        config.ends_with("cfg/checkmake.ini"),
        &format!("{config:?}"),
    )?;
    fake_check(
        std::fs::read(&config)? == b"[default]\n",
        "bound checkmake config was not staged",
    )?;
    checkmake_report(argv, env, true)
}

fn checkmake_ignores_config(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    checkmake_report(argv, env, false)
}

#[test]
fn checkmake_check_runs_with_the_bound_config_and_is_check_only() {
    let backend = backend_for(
        "checkmake",
        bound_tool("cfg/checkmake.ini", b""),
        checkmake_defaults,
    );
    let findings = backend
        .diagnose("checkmake", "lint", &single("Makefile", CHECKMAKE_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "checkmake");
    assert_eq!(findings[0].rule_id, "minphony");
    assert_eq!(findings[0].path, "Makefile");
    assert_eq!(
        backend
            .diagnose("checkmake", "lint", &single("Makefile", "X = 1\n"))
            .expect("diagnosed"),
        []
    );
    assert_eq!(
        backend
            .apply_fix("checkmake", "Makefile", CHECKMAKE_DIRTY, "lint")
            .expect("check-only"),
        CHECKMAKE_DIRTY
    );
}

#[test]
fn checkmake_bound_config_reaches_the_tool() {
    let tool = RealTool {
        config_rel: Some("cfg/checkmake.ini".to_owned()),
        tool_files: vec![("cfg/checkmake.ini".to_owned(), b"[default]\n".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("checkmake", tool, checkmake_bound);
    let findings = backend
        .diagnose("checkmake", "lint", &single("Makefile", CHECKMAKE_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
}

#[test]
fn checkmake_config_fallback_is_an_error_not_a_clean_run() {
    let backend = backend_for("checkmake", plain_tool(), checkmake_ignores_config);
    let _unused_1 = backend
        .diagnose("checkmake", "lint", &single("Makefile", "X = 1\n"))
        .unwrap_err();
}

fn gersemi_config_arg(argv: &[OsString]) -> PathBuf {
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .expect("gersemi always gets --config");
    PathBuf::from(&argv[at + 1])
}

/// Stands in for gersemi: a file holding `BAD` is unformatted, `-i` rewrites it to `GOOD`.
fn gersemi_run(
    argv: &[OsString],
    env: &[(OsString, OsString)],
    config_tail: &str,
    config_bytes: &[u8],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    for key in ["HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
        fake_check(
            env.iter()
                .all(|entry| !entry.0.to_string_lossy().eq_ignore_ascii_case(key)),
            &format!("{key} never reaches gersemi"),
        )?;
    }
    let config = gersemi_config_arg(argv);
    fake_check(config.ends_with(config_tail), &format!("{config:?}"))?;
    fake_check(
        std::fs::read(&config)? == config_bytes,
        "gersemi config was not staged",
    )?;
    let flags: Vec<String> = argv[1..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    for flag in ["--no-cache", "--no-color", "-w", "1", "--"] {
        fake_check(
            flags.iter().any(|arg| arg == flag),
            &format!("{flag} is always set"),
        )?;
    }
    fake_check(
        argv[argv.len() - 2] == OsString::from("--"),
        "gersemi argv must separate the file with --",
    )?;
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file)?;
    let dirty = text.contains("BAD");
    if flags.iter().any(|arg| arg == "-i") {
        fake_check(
            !flags.iter().any(|arg| arg == "--check"),
            "gersemi -i must not run --check",
        )?;
        std::fs::write(&file, text.replace("BAD", "GOOD"))?;
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    fake_check(
        flags.iter().any(|arg| arg == "--check"),
        "gersemi check must pass --check",
    )?;
    fake_check(
        flags.iter().any(|arg| arg == "--diff"),
        "gersemi check must pass --diff",
    )?;
    if !dirty {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(1),
        stdout: format!("--- {file}\n+++ {file}\n@@ -1 +1 @@\n-BAD\n+GOOD\n").into_bytes(),
        stderr: format!("{file} would be reformatted\n").into_bytes(),
    })
}

fn gersemi_defaults(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    gersemi_run(argv, env, "cfg/.gersemirc", b"")
}

fn gersemi_bound(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    gersemi_run(argv, env, "cfg/.gersemirc", b"indent: 2\n")
}

#[test]
fn gersemi_check_runs_with_the_bound_config_and_check_never_writes() {
    let backend = backend_for(
        "gersemi",
        bound_tool("cfg/.gersemirc", b""),
        gersemi_defaults,
    );
    let findings = backend
        .diagnose(
            "gersemi",
            "format",
            &single("CMakeLists.txt", GERSEMI_DIRTY),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "gersemi");
    assert_eq!(findings[0].path, "CMakeLists.txt");
    assert_eq!(
        backend
            .diagnose("gersemi", "format", &single("CMakeLists.txt", "GOOD\n"))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn gersemi_fix_rewrites_and_a_recheck_is_clean() {
    let backend = backend_for(
        "gersemi",
        bound_tool("cfg/.gersemirc", b""),
        gersemi_defaults,
    );
    let fixed = backend
        .apply_fix("gersemi", "CMakeLists.txt", GERSEMI_DIRTY, "format")
        .expect("fixed");
    assert_eq!(fixed, "GOOD\n");
    assert_eq!(
        backend
            .diagnose("gersemi", "format", &single("CMakeLists.txt", &fixed))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn gersemi_bound_config_reaches_the_tool_on_check_and_fix() {
    let tool = RealTool {
        config_rel: Some("cfg/.gersemirc".to_owned()),
        tool_files: vec![("cfg/.gersemirc".to_owned(), b"indent: 2\n".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("gersemi", tool, gersemi_bound);
    let findings = backend
        .diagnose(
            "gersemi",
            "format",
            &single("CMakeLists.txt", GERSEMI_DIRTY),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(
        backend
            .apply_fix("gersemi", "CMakeLists.txt", GERSEMI_DIRTY, "format")
            .expect("fixed"),
        "GOOD\n"
    );
}

fn gersemi_exit_one_without_a_diff(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: b"[Errno 2] No such file or directory: '/x/.gersemirc'\n".to_vec(),
    })
}

#[test]
fn gersemi_failing_without_a_diff_is_an_error_not_a_clean_run() {
    let backend = backend_for("gersemi", plain_tool(), gersemi_exit_one_without_a_diff);
    let _unused_2 = backend
        .diagnose("gersemi", "format", &single("CMakeLists.txt", "GOOD\n"))
        .unwrap_err();
}

/// Stands in for mbake: a file holding `BAD` is unformatted, a fix run rewrites it to `GOOD`.
fn mbake_run(
    argv: &[OsString],
    env: &[(OsString, OsString)],
    config_tail: &str,
    config_bytes: &[u8],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    for key in ["HOME", "XDG_CONFIG_HOME"] {
        fake_check(
            env.iter()
                .all(|entry| !entry.0.to_string_lossy().eq_ignore_ascii_case(key)),
            &format!("{key} never reaches mbake"),
        )?;
    }
    fake_check(
        env.iter().any(|entry| {
            let key = &entry.0;
            let value = &entry.1;
            key == "NO_COLOR" && value == "1"
        }),
        "mbake must run with NO_COLOR=1",
    )?;
    fake_check(
        env.iter().any(|entry| {
            let key = &entry.0;
            let value = &entry.1;
            key == "TERM" && value == "dumb"
        }),
        "mbake must run with TERM=dumb",
    )?;
    fake_check(
        env.iter().any(|entry| {
            let key = &entry.0;
            let value = &entry.1;
            key == "COLUMNS" && value == "100000"
        }),
        "mbake must run with COLUMNS=100000",
    )?;
    fake_check(argv[1] == OsString::from("format"), "mbake must run format")?;
    let flags: Vec<String> = argv[1..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    for banned in ["--validate", "--diff", "update"] {
        fake_check(
            !flags.iter().any(|arg| arg == banned),
            &format!("{banned} is never passed"),
        )?;
    }
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .ok_or_else(|| io::Error::other("mbake always gets --config"))?;
    let config = PathBuf::from(&argv[at + 1]);
    fake_check(config.ends_with(config_tail), &format!("{config:?}"))?;
    fake_check(
        std::fs::read(&config)? == config_bytes,
        "mbake config was not staged",
    )?;
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file)?;
    if !flags.iter().any(|arg| arg == "--check") {
        std::fs::write(&file, text.replace("BAD", "GOOD"))?;
        return Ok(ChildOutput {
            code: Some(0),
            stdout: format!("Formatted: {file}\n").into_bytes(),
            stderr: Vec::new(),
        });
    }
    if !text.contains("BAD") {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: b"\nSummary: Processed 1 files\n".to_vec(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(1),
        stdout: format!("Would reformat: {file}\n\nSummary: Processed 1 files\n").into_bytes(),
        stderr: Vec::new(),
    })
}

fn mbake_defaults(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    mbake_run(
        argv,
        env,
        "cfg/.bake.toml",
        b"[formatter]\nensure_final_newline = true\n",
    )
}

fn mbake_config_error(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: b"Error: Configuration file not found at /x/.bake.toml.\n".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn mbake_check_never_writes_fix_rewrites_and_a_recheck_is_clean() {
    let backend = backend_for(
        "mbake",
        bound_tool(
            "cfg/.bake.toml",
            b"[formatter]\nensure_final_newline = true\n",
        ),
        mbake_defaults,
    );
    let findings = backend
        .diagnose("mbake", "format", &single("Makefile", "BAD\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "mbake");
    assert_eq!(
        backend
            .diagnose("mbake", "format", &single("Makefile", "GOOD\n"))
            .expect("diagnosed"),
        []
    );
    let fixed = backend
        .apply_fix("mbake", "Makefile", "BAD\n", "format")
        .expect("fixed");
    assert_eq!(fixed, "GOOD\n");
}

#[test]
fn mbake_failing_without_a_file_is_an_error_not_a_clean_run() {
    let backend = backend_for("mbake", plain_tool(), mbake_config_error);
    let _unused_3 = backend
        .diagnose("mbake", "format", &single("Makefile", "GOOD\n"))
        .unwrap_err();
}

fn elvis_report(argv: &[OsString], cwd: &Path, config_tail: &str) -> io::Result<ChildOutput> {
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .ok_or_else(|| io::Error::other("elvis always gets --config"))?;
    let config = PathBuf::from(&argv[at + 1]);
    fake_check(config.ends_with(config_tail), &format!("{config:?}"))?;
    fake_check(
        config.is_file(),
        &format!("the elvis config is staged: {config:?}"),
    )?;
    fake_check(
        argv[at + 2..at + 5]
            == [
                OsString::from("--output-format"),
                OsString::from("parsable"),
                OsString::from("rock"),
            ],
        "elvis must request parsable output",
    )?;
    let file = PathBuf::from(&argv[argv.len() - 1]);
    fake_check(
        file.is_relative(),
        &format!("elvis globs match cwd-relative paths: {file:?}"),
    )?;
    let text = std::fs::read_to_string(cwd.join(&file))?;
    if !text.contains("io:format") {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(1),
        stdout: format!(
            "{}:2:no_debug_call:At line 2, column 6, an unexpected debug call to 'io:format/1' was found.\n",
            file.display()
        )
        .into_bytes(),
        stderr: b"Elvis: linting failed\n".to_vec(),
    })
}

fn elvis_defaults(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .ok_or_else(|| io::Error::other("elvis defaults got no --config"))?;
    let staged = std::fs::read_to_string(&argv[at + 1])?;
    fake_check(staged.contains("\"**/*.erl\""), &staged)?;
    elvis_report(argv, cwd, "cfg/elvis.config")
}

fn elvis_bound(
    argv: &[OsString],
    cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    elvis_report(argv, cwd, "cfg/elvis.config")
}

#[test]
fn elvis_check_runs_with_the_bound_config_and_is_check_only() {
    let backend = backend_for(
        "elvis",
        bound_tool(
            "cfg/elvis.config",
            b"[{config, [#{files => [\"**/*.erl\"], ruleset => erl_files}]}].\n",
        ),
        elvis_defaults,
    );
    let findings = backend
        .diagnose("elvis", "lint", &single("lib/src/sub/a.erl", ELVIS_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "elvis");
    assert_eq!(findings[0].rule_id, "no_debug_call");
    assert_eq!(findings[0].path, "lib/src/sub/a.erl");
    assert_eq!(
        backend
            .diagnose("elvis", "lint", &single("lib/src/a.erl", "-module(a).\n"))
            .expect("diagnosed"),
        []
    );
    assert_eq!(
        backend
            .apply_fix("elvis", "lib/src/a.erl", ELVIS_DIRTY, "lint")
            .expect("check-only"),
        ELVIS_DIRTY
    );
}

#[test]
fn elvis_bound_config_reaches_the_tool() {
    let tool = RealTool {
        config_rel: Some("cfg/elvis.config".to_owned()),
        tool_files: vec![(
            "cfg/elvis.config".to_owned(),
            b"[{config, [#{files => [\"**/*.erl\"], ruleset => erl_files}]}].\n".to_vec(),
        )],
        ..plain_tool()
    };
    let backend = backend_for("elvis", tool, elvis_bound);
    let findings = backend
        .diagnose("elvis", "lint", &single("src/a.erl", ELVIS_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "src/a.erl");
}

fn redocly_files(root: &str) -> BTreeMap<String, String> {
    single("api/openapi.yaml", root)
}

#[test]
fn redocly_reports_root_findings_and_never_fixes() {
    let backend = backend_for(
        "redocly",
        bound_tool("cfg/redocly.yaml", b""),
        roundtrip_redocly,
    );
    assert_eq!(
        backend
            .diagnose("redocly", "lint", &redocly_files(REDOCLY_ROOT))
            .expect("clean"),
        []
    );
    let dupe = format!("{REDOCLY_ROOT}# dupe\n");
    let findings = backend
        .diagnose("redocly", "lint", &redocly_files(&dupe))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "redocly");
    assert_eq!(findings[0].rule_id, "operation-operationId-unique");
    assert_eq!(findings[0].path, "api/openapi.yaml");
    assert_eq!(findings[0].start_byte, Some(56));
    assert_eq!(
        backend
            .apply_fix("redocly", "api/openapi.yaml", &dupe, "lint")
            .expect("check-only"),
        dupe
    );
}

#[test]
fn redocly_places_fragment_findings_on_the_root() {
    let backend = backend_for(
        "redocly",
        bound_tool("cfg/redocly.yaml", b""),
        roundtrip_redocly,
    );
    let root = format!(
        "{REDOCLY_ROOT}components:\n  schemas:\n    Pet:\n      $ref: schemas/pet.yaml#/Pet\n# fragbad\n"
    );
    let fragment = single("api/schemas/pet.yaml", "Pet:\n  type: 7\n");
    let findings = backend
        .diagnose_with_siblings("redocly", "lint", &redocly_files(&root), &fragment)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "api/openapi.yaml");
    assert_eq!(findings[0].start_byte, Some(0));
    assert!(
        findings[0]
            .message
            .starts_with("api/schemas/pet.yaml:2:3: "),
        "{}",
        findings[0].message
    );
    let resolved = backend
        .diagnose_with_resolve(
            "redocly",
            "lint",
            &redocly_files(&root),
            &BTreeMap::new(),
            &fragment,
        )
        .expect("diagnosed through resolves");
    assert_eq!(resolved.len(), 1);
}

#[test]
fn redocly_preflight_findings_skip_the_tool() {
    let backend = backend_for(
        "redocly",
        bound_tool("cfg/redocly.yaml", b""),
        roundtrip_redocly,
    );
    for (root, rule) in [
        ("swagger: '2.0'\n", "dx/api-spec-root"),
        ("info: {}\n", "dx/api-spec-root"),
        ("openapi: [3\n", "dx/api-spec-syntax"),
        (
            "openapi: 3.1.0\nx:\n  $ref: https://example.com/a.yaml\n",
            "dx/api-spec-remote-ref",
        ),
        (
            "openapi: 3.1.0\nx:\n  $ref: missing.yaml\n",
            "dx/api-spec-unresolved-ref",
        ),
    ] {
        let findings = backend
            .diagnose(
                "redocly",
                "lint",
                &redocly_files(&format!("{root}# BROKEN\n")),
            )
            .expect("preflight findings");
        assert_eq!(findings.len(), 1, "{root}");
        assert_eq!(findings[0].rule_id, rule, "{root}");
        assert_eq!(findings[0].path, "api/openapi.yaml");
    }
}

#[test]
fn redocly_rejects_unsafe_configs_before_running() {
    for config in [
        "plugins:\n  - ./evil.js\n",
        "resolve:\n  http:\n    headers: []\n",
        "extends:\n  - ./other.yaml\n",
    ] {
        let tool = RealTool {
            config_rel: Some("api/redocly.yaml".to_owned()),
            tool_files: vec![("api/redocly.yaml".to_owned(), config.as_bytes().to_vec())],
            ..plain_tool()
        };
        let backend = backend_for("redocly", tool, roundtrip_redocly);
        let err = backend
            .diagnose("redocly", "lint", &redocly_files(REDOCLY_ROOT))
            .expect_err("unsafe config fails");
        assert!(matches!(err, RunnerError::ToolExecution { .. }), "{err}");
    }
}

#[test]
fn redocly_config_errors_are_never_clean() {
    let backend = backend_for(
        "redocly",
        bound_tool("cfg/redocly.yaml", b""),
        roundtrip_redocly,
    );
    let err = backend
        .diagnose(
            "redocly",
            "lint",
            &redocly_files(&format!("{REDOCLY_ROOT}# BROKEN\n")),
        )
        .expect_err("exit 2 fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("exit 2"), "{err}");
    assert!(err.to_string().contains("Unknown rule"), "{err}");
}

fn file_args(argv: &[OsString], extension: &str) -> Vec<PathBuf> {
    argv.iter()
        .skip(1)
        .map(PathBuf::from)
        .filter(|path| path.extension().is_some_and(|ext| ext == extension) && path.is_file())
        .collect()
}

fn trimmed(bytes: &[u8]) -> Vec<u8> {
    let mut fixed = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        let trailing = line.ends_with(b"\n");
        let body = if trailing {
            &line[..line.len() - 1]
        } else {
            line
        };
        fixed.extend_from_slice(trim_end(body));
        if trailing {
            fixed.push(b'\n');
        }
    }
    fixed
}

fn ok_output(code: i32, stdout: String) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}

fn multi_rustfmt(log: &SpawnLog, argv: &[OsString], cwd: &Path) -> io::Result<ChildOutput> {
    let files = file_args(argv, "rs");
    let check = argv.iter().any(|arg| arg == "--check");
    log.lock()
        .map_err(|_poisoned| io::Error::other("spawn log is poisoned"))?
        .push((check, cwd.to_path_buf(), files.len()));
    let mut stdout = String::new();
    for file in &files {
        let bytes = std::fs::read(file)?;
        let fixed = trimmed(&bytes);
        if fixed != bytes {
            if check {
                write!(stdout, "Diff in {}:1:\n-x  \n+x\n", file.display())
                    .map_err(io::Error::other)?;
            } else {
                std::fs::write(file, fixed)?;
            }
        }
    }
    ok_output(i32::from(!stdout.is_empty()), stdout)
}

fn session_rustfmt(
    argv: &[OsString],
    cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    multi_rustfmt(&RUSTFMT_SESSION_LOG, argv, cwd)
}

#[test]
fn rustfmt_fix_spawns_once_per_stage_per_round_in_one_scratch() {
    let names: Vec<String> = (0_usize..20)
        .map(|index| format!("src/m{index:02}.rs"))
        .collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let stages = vec![stage("rustfmt", &["rust"], &refs)];
    let files: Vec<crate::FileInput> = names
        .iter()
        .enumerate()
        .map(|(index, name)| file(name, if index == 7 { "x  \n" } else { "x\n" }))
        .collect();
    let backend = backend_for("rustfmt", rustfmt_tool(), session_rustfmt);
    let result = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect("pipeline runs");
    assert_eq!(result.convergence, Convergence::Stable as i32);
    assert_eq!(result.replacements.len(), 1);
    let log = RUSTFMT_SESSION_LOG.lock().expect("log").clone();
    let shape: Vec<(bool, usize)> = log
        .iter()
        .map(|entry| {
            let check = &entry.0;
            let count = &entry.2;
            (*check, *count)
        })
        .collect();
    assert_eq!(shape, vec![(true, 20), (false, 20), (false, 1), (true, 20)]);
    assert_eq!(log[1].1, log[2].1, "fix spawns share one scratch");
    assert_ne!(log[0].1, log[1].1, "diagnose keeps its own scratch");
}

fn never_spawns(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Err(io::Error::other(format!("unexpected spawn: {argv:?}")))
}

fn assert_keeps_without_scratch(tool_id: &str, tool: RealTool, capability: &str) {
    let parent = tempfile::tempdir().expect("scratch parent");
    let backend = RealBackend {
        tools: BTreeMap::from([(tool_id.to_owned(), tool)]),
        scratch_parent: parent.path().to_path_buf(),
        scratch_roots: RefCell::default(),
        replay: None,
        spawn: never_spawns,
        argv_limit: commands::windows_argv_limit,
        shard: String::new(),
        unsafe_fixes: false,
        last_stderr: RefCell::default(),
    };
    let spec = stage(tool_id, &["any"], &["a.txt", "b.txt"]);
    let current = BTreeMap::from([
        ("a.txt".to_owned(), "a  \n".to_owned()),
        ("b.txt".to_owned(), "b  \n".to_owned()),
    ]);
    let known = BTreeSet::new();
    let mut session = real_fix::FixSession::new(&backend, capability, &known);
    let fixed = session
        .fix(0, &spec, &current, &spec.source_paths)
        .expect("kept");
    session.close().expect("session closes");
    assert_eq!(fixed, current, "{tool_id} keeps its input");
    let left = std::fs::read_dir(parent.path())
        .expect("list parent")
        .count();
    assert_eq!(left, 0, "{tool_id} made no scratch");
}

#[test]
fn diagnose_only_stage_makes_no_fix_spawn() {
    assert_keeps_without_scratch("vale", plain_tool(), "lint");
    assert_keeps_without_scratch("shfmt", plain_tool(), "typecheck");
}

#[test]
fn format_only_tool_outside_format_makes_no_scratch() {
    assert_keeps_without_scratch("prettier", plain_tool(), "lint");
    let backend = backend_for("graphql_eslint", plain_tool(), never_spawns);
    let known = BTreeSet::new();
    let mut session = real_fix::FixSession::new(&backend, "lint", &known);
    let spec = stage("graphql_eslint", &["graphql"], &["a.graphql"]);
    let current = single("a.graphql", "type A\n");
    let err = session
        .fix(0, &spec, &current, &spec.source_paths)
        .expect_err("config is required");
    assert!(err.to_string().contains("invariant"), "{err}");
}

fn trivy_config_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let file = last_file(argv);
    fake_check(
        argv[argv.len() - 2] == OsString::from("--"),
        "trivy argv must separate the file with --",
    )?;
    fake_check(argv[1] == OsString::from("config"), "trivy must run config")?;
    let body = std::fs::read_to_string(&file)?;
    let misconfigurations = if body.contains("USER ") {
        Vec::new()
    } else {
        vec![serde_json::json!({
            "ID": "DS-0002",
            "Title": "Image user should not be 'root'",
            "Severity": "HIGH",
            "CauseMetadata": {"StartLine": 1, "EndLine": 1},
        })]
    };
    let target = Path::new(&file)
        .file_name()
        .ok_or_else(|| io::Error::other("trivy got a file without a name"))?
        .to_string_lossy();
    let report = serde_json::json!({
        "SchemaVersion": 2,
        "Results": [{"Target": target, "Misconfigurations": misconfigurations}],
    });
    Ok(ChildOutput {
        code: Some(0),
        stdout: report.to_string().into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn trivy_config_reports_a_dockerfile_without_a_user() {
    let backend = backend_for("trivy_config", plain_tool(), trivy_config_tool);
    let findings = backend
        .diagnose(
            "trivy_config",
            "lint",
            &single("Dockerfile", "FROM scratch\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "trivy_config");
    assert_eq!(findings[0].rule_id, "DS-0002");
    assert_eq!(findings[0].path, "Dockerfile");
    assert_eq!(
        backend
            .diagnose(
                "trivy_config",
                "lint",
                &single("Dockerfile", "FROM scratch\nUSER 1000\n")
            )
            .expect("diagnosed"),
        []
    );
}

#[test]
fn trivy_config_lands_a_nested_file_finding_on_its_staged_path() {
    let backend = backend_for("trivy_config", plain_tool(), trivy_config_tool);
    let findings = backend
        .diagnose(
            "trivy_config",
            "lint",
            &single("app/Dockerfile", "FROM scratch\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "app/Dockerfile");
}

fn trivy_chart_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let dir = last_file(argv);
    fake_check(
        Path::new(&dir).ends_with("chart"),
        "trivy scans the chart directory",
    )?;
    let report = serde_json::json!({
        "SchemaVersion": 2,
        "Results": [{"Target": "templates/pod.yaml", "Misconfigurations": [{
            "ID": "KSV-0017",
            "Title": "Privileged",
            "Severity": "HIGH",
            "CauseMetadata": {"StartLine": 8, "EndLine": 9},
        }]}],
    });
    Ok(ChildOutput {
        code: Some(0),
        stdout: report.to_string().into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn trivy_config_scans_a_helm_chart_directory() {
    let tool = RealTool {
        tool_files: vec![(
            "dx-helm/context.json".to_owned(),
            br#"{"chart_root":"chart","schema_version":1}"#.to_vec(),
        )],
        ..plain_tool()
    };
    let backend = backend_for("trivy_config", tool, trivy_chart_tool);
    let findings = backend
        .diagnose(
            "trivy_config",
            "lint",
            &single("chart/templates/pod.yaml", "kind: Pod\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "KSV-0017");
    assert_eq!(findings[0].path, "chart/templates/pod.yaml");
}

fn deadnix_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let at = argv
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("deadnix ends its flags"))?;
    let files: Vec<String> = argv[at + 1..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(!files.is_empty(), "deadnix got no files")?;
    let edit = argv.iter().any(|arg| arg == "--edit");
    let mut lines = Vec::new();
    for file in &files {
        let body = std::fs::read_to_string(file)?;
        if !body.contains("a = 1;") {
            continue;
        }
        if edit {
            std::fs::write(file, body.replace("  a = 1;\n", ""))?;
        } else {
            lines.push(
                serde_json::json!({
                    "file": file,
                    "results": [{"column": 3, "endColumn": 4, "line": 2, "message": "Unused let binding: a"}],
                })
                .to_string(),
            );
        }
    }
    Ok(ChildOutput {
        code: Some(i32::from(!lines.is_empty())),
        stdout: lines.join("\n").into_bytes(),
        stderr: Vec::new(),
    })
}

fn deadnix_garbage(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: b"a.nix: unused binding\n".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn deadnix_reports_and_removes_dead_code() {
    let backend = backend_for("deadnix", plain_tool(), deadnix_tool);
    let mut files = single("a.nix", DEADNIX_DIRTY);
    let _unused_4 = files.insert("b.nix".to_owned(), "2\n".to_owned());
    let findings = backend
        .diagnose("deadnix", "lint", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "deadnix");
    assert_eq!(findings[0].rule_id, "unused_let_binding");
    assert_eq!(findings[0].path, "a.nix");
    assert_eq!(
        backend
            .apply_fix("deadnix", "a.nix", DEADNIX_DIRTY, "lint")
            .expect("fixed"),
        "let\nin\n2\n"
    );
}

#[test]
fn deadnix_garbage_fails_the_action() {
    let backend = backend_for("deadnix", plain_tool(), deadnix_garbage);
    let _unused_5 = backend
        .diagnose("deadnix", "lint", &single("a.nix", DEADNIX_DIRTY))
        .expect_err("garbage is never clean");
}

fn kubeconform_tool(config: &str) -> RealTool {
    RealTool {
        config_rel: Some(KUBECONFORM_CONFIG_REL.to_owned()),
        tool_files: vec![
            (
                KUBECONFORM_CONFIG_REL.to_owned(),
                config.as_bytes().to_vec(),
            ),
            (
                "k8s/schemas.kubeconform/core/pod-v1.json".to_owned(),
                b"{}".to_vec(),
            ),
        ],
        ..plain_tool()
    }
}

fn kubeconform_bound() -> RealTool {
    kubeconform_tool(
        r#"{"kubernetes_version":"1.31.0","skip_kinds":[],"core_dir":"schemas.kubeconform/core","crd_dir":"schemas.kubeconform/crd"}"#,
    )
}

fn kubeconform_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let _unused_6 = KUBECONFORM_SPAWNS.bump();
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        words[..4] == ["-output", "json", "-summary=false", "-kubernetes-version"],
        "kubeconform argv has the wrong shape",
    )?;
    fake_check(
        !words
            .iter()
            .any(|arg| arg.contains("ignore-missing-schemas")),
        "kubeconform must not ignore missing schemas",
    )?;
    let locations: Vec<&String> = words
        .iter()
        .zip(words.iter().skip(1))
        .filter(|entry| {
            let flag = &entry.0;
            *flag == "-schema-location"
        })
        .map(|(_, value)| value)
        .collect();
    fake_check(
        locations.len() == 2,
        "kubeconform must pass two schema locations",
    )?;
    let core = locations[0]
        .strip_suffix("/{{.ResourceKind}}{{.KindSuffix}}.json")
        .ok_or_else(|| io::Error::other("kubeconform core location is not a template"))?;
    fake_check(
        Path::new(core).join("pod-v1.json").is_file(),
        &format!("schemas are staged beside the config: {core}"),
    )?;
    let docs: Vec<&String> = words
        .iter()
        .filter(|arg| arg.contains("dx-kubeconform"))
        .collect();
    fake_check(!docs.is_empty(), "kubeconform got no documents")?;
    let mut resources = Vec::new();
    for doc in docs {
        let body = std::fs::read_to_string(doc)?;
        fake_check(
            !body.contains("\n---"),
            &format!("one document per file: {body:?}"),
        )?;
        if body.contains("replicas: \"2\"") {
            resources.push(serde_json::json!({
                "filename": doc,
                "kind": "Deployment",
                "name": "web",
                "version": "apps/v1",
                "status": "statusInvalid",
                "msg": format!("jsonschema: does not validate with file://{core}/deployment-apps-v1.json"),
                "validationErrors": [{"path": "/spec/replicas", "msg": "expected integer, but got string"}],
            }));
        }
    }
    Ok(ChildOutput {
        code: Some(i32::from(!resources.is_empty())),
        stdout: serde_json::json!({ "resources": resources })
            .to_string()
            .into_bytes(),
        stderr: Vec::new(),
    })
}

fn kubeconform_exit_zero_with_failures(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let mut out = kubeconform_fake(argv, cwd, env)?;
    out.code = Some(0);
    Ok(out)
}

#[test]
fn kubeconform_validates_every_document_in_one_run() {
    let backend = backend_for("kubeconform", kubeconform_bound(), kubeconform_fake);
    let mut files = single("k8s/app.yaml", KUBECONFORM_MANIFEST);
    let _unused_7 = files.insert("k8s/notes.yaml".to_owned(), "title: hi\n".to_owned());
    let _unused_8 = files.insert(
        "k8s/broken.yaml".to_owned(),
        "apiVersion: v1\nkind: [\n".to_owned(),
    );
    let before = KUBECONFORM_SPAWNS.get();
    let mut findings = backend
        .diagnose("kubeconform", "lint", &files)
        .expect("diagnosed");
    assert_eq!(KUBECONFORM_SPAWNS.get() - before, 1);
    findings.sort_by(|item, right| item.path.cmp(&right.path));
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|found| (found.path.as_str(), found.rule_id.as_str()))
        .collect();
    assert_eq!(
        seen,
        vec![
            ("k8s/app.yaml", "invalid"),
            ("k8s/broken.yaml", "dx/kubernetes-syntax"),
            ("k8s/notes.yaml", "dx/kubernetes-not-manifest"),
        ]
    );
    let invalid = &findings[0];
    assert_eq!(invalid.tool_id, "kubeconform");
    let replicas = KUBECONFORM_MANIFEST.find("replicas").expect("key") as u64;
    assert_eq!(invalid.start_byte, Some(replicas));
    assert!(!invalid.message.contains("file://"), "{}", invalid.message);
    assert_eq!(
        backend
            .apply_fix("kubeconform", "k8s/app.yaml", KUBECONFORM_MANIFEST, "lint")
            .expect("check-only"),
        KUBECONFORM_MANIFEST
    );
}

#[test]
fn kubeconform_clean_manifests_are_clean() {
    let backend = backend_for("kubeconform", kubeconform_bound(), kubeconform_fake);
    let findings = backend
        .diagnose(
            "kubeconform",
            "lint",
            &single("k8s/pod.yaml", "apiVersion: v1\nkind: Pod\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings, []);
}

#[test]
fn kubeconform_needs_a_local_config() {
    let backend = backend_for("kubeconform", plain_tool(), kubeconform_fake);
    let err = backend
        .diagnose(
            "kubeconform",
            "lint",
            &single("k8s/pod.yaml", "kind: Pod\n"),
        )
        .expect_err("no config");
    assert!(err.to_string().contains("kubernetes_schemas"), "{err}");
    let remote =
        kubeconform_tool(r#"{"kubernetes_version":"1.31.0","core_dir":"default","crd_dir":"c"}"#);
    let remote_backend = backend_for("kubeconform", remote, kubeconform_fake);
    let remote_err = remote_backend
        .diagnose(
            "kubeconform",
            "lint",
            &single("k8s/pod.yaml", "kind: Pod\n"),
        )
        .expect_err("remote schemas");
    assert!(
        remote_err.to_string().contains("local directory"),
        "{remote_err}"
    );
}

#[test]
fn kubeconform_exit_zero_with_failures_fails_the_action() {
    let backend = backend_for(
        "kubeconform",
        kubeconform_bound(),
        kubeconform_exit_zero_with_failures,
    );
    let _unused_9 = backend
        .diagnose(
            "kubeconform",
            "lint",
            &single("k8s/app.yaml", KUBECONFORM_MANIFEST),
        )
        .expect_err("exit 0 with failures is never clean");
}

fn cfn_lint_tool(config: &str) -> RealTool {
    RealTool {
        config_rel: Some("cfn/cfn_lint.yaml".to_owned()),
        tool_files: vec![("cfn/cfn_lint.yaml".to_owned(), config.as_bytes().to_vec())],
        ..plain_tool()
    }
}

fn cfn_lint_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    for denied in ["AWS_REGION", "AWS_DEFAULT_REGION", "HOME"] {
        fake_check(
            env.iter().all(|entry| {
                let key = &entry.0;
                key != denied
            }),
            &format!("{denied} leaked"),
        )?;
    }
    let _unused_10 = CFN_LINT_SPAWNS.bump();
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        words[..5]
            == [
                "--format",
                "json",
                "--non-zero-exit-code",
                "informational",
                "--config-file",
            ],
        "cfn-lint argv has the wrong shape",
    )?;
    fake_check(Path::new(&words[5]).is_file(), "config file exists")?;
    fake_check(
        words[6] == "--",
        "cfn-lint argv must separate the files with --",
    )?;
    let mut entries = Vec::new();
    for name in &words[7..] {
        if std::fs::read_to_string(name)?.contains("Bogus") {
            entries.push(format!(
                r#"{{"Filename":"{name}","Level":"Error","Location":{{"End":{{"ColumnNumber":12,"LineNumber":6}},"Path":null,"Start":{{"ColumnNumber":7,"LineNumber":6}}}},"Message":"Additional properties are not allowed ('Bogus' was unexpected)","Rule":{{"Id":"E3002"}}}}"#,
name = json_escape(name)
            ));
        }
    }
    Ok(ChildOutput {
        code: Some(if entries.is_empty() { 0 } else { 2 }),
        stdout: format!("[{}]", entries.join(",")).into_bytes(),
        stderr: Vec::new(),
    })
}

fn cfn_lint_exit_one(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: b"Invalid configuration key 'x'\n".to_vec(),
        stderr: Vec::new(),
    })
}

fn cfn_lint_crash(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: None,
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn cfn_lint_malformed(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"not json".to_vec(),
        stderr: Vec::new(),
    })
}

fn cfn_lint_missing_binary(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Err(io::Error::new(io::ErrorKind::NotFound, "no such file"))
}

#[test]
fn cfn_lint_lints_every_template_in_one_run() {
    let backend = backend_for(
        "cfn_lint",
        cfn_lint_tool("regions:\n  - eu-west-1\n"),
        cfn_lint_fake,
    );
    let mut files = single("infra/a.yaml", CFN_TEMPLATE);
    let _unused_11 = files.insert("infra/b.yaml".to_owned(), CFN_CLEAN.to_owned());
    let before = CFN_LINT_SPAWNS.get();
    let findings = backend
        .diagnose("cfn_lint", "lint", &files)
        .expect("diagnosed");
    assert_eq!(CFN_LINT_SPAWNS.get() - before, 1);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "infra/a.yaml");
    assert_eq!(findings[0].rule_id, "E3002");
    assert_eq!(findings[0].tool_id, "cfn_lint");
    assert_eq!(
        backend
            .apply_fix("cfn_lint", "infra/a.yaml", CFN_TEMPLATE, "lint")
            .expect("check-only"),
        CFN_TEMPLATE
    );
}

#[test]
fn cfn_lint_always_passes_a_config_file() {
    let backend = backend_for("cfn_lint", plain_tool(), cfn_lint_fake);
    let findings = backend
        .diagnose("cfn_lint", "lint", &single("infra/a.yaml", CFN_CLEAN))
        .expect("the shipped config is written when none is bound");
    assert_eq!(findings, []);
}

#[test]
fn cfn_lint_plain_yaml_never_reaches_the_tool() {
    let backend = backend_for("cfn_lint", plain_tool(), cfn_lint_fake);
    let before = CFN_LINT_SPAWNS.get();
    let findings = backend
        .diagnose("cfn_lint", "lint", &single("infra/data.yaml", "a: 1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "dx/cloudformation-root");
    assert_eq!(CFN_LINT_SPAWNS.get(), before);
}

#[test]
fn cfn_lint_rejects_a_config_key_outside_the_allowlist() {
    let backend = backend_for(
        "cfn_lint",
        cfn_lint_tool("custom_rules: evil.txt\n"),
        cfn_lint_fake,
    );
    let err = backend
        .diagnose("cfn_lint", "lint", &single("infra/a.yaml", CFN_CLEAN))
        .expect_err("disallowed key");
    assert!(err.to_string().contains("not allowed"), "{err}");
}

#[test]
fn cfn_lint_failures_are_never_clean() {
    let one = single("infra/a.yaml", CFN_CLEAN);
    let spawns: [Spawn; 4] = [
        cfn_lint_exit_one,
        cfn_lint_crash,
        cfn_lint_malformed,
        cfn_lint_missing_binary,
    ];
    for spawn in spawns {
        let _unused_12 = backend_for("cfn_lint", plain_tool(), spawn)
            .diagnose("cfn_lint", "lint", &one)
            .expect_err("a failed run is an error");
    }
}

#[test]
fn cfn_lint_has_no_delegated_mode() {
    let tool = RealTool {
        upstream_diagnostics: vec![PathBuf::from("/fake/up.json")],
        ..plain_tool()
    };
    let err = backend_for("cfn_lint", tool, cfn_lint_fake)
        .diagnose("cfn_lint", "lint", &single("infra/a.yaml", CFN_CLEAN))
        .expect_err("delegated");
    assert!(err.to_string().contains("no delegated mode"), "{err}");
}

fn bicep_tool(config: &str) -> RealTool {
    RealTool {
        config_rel: Some("cfg/bicepconfig.json".to_owned()),
        tool_files: vec![(
            "cfg/bicepconfig.json".to_owned(),
            config.as_bytes().to_vec(),
        )],
        ..plain_tool()
    }
}

fn bicep_sarif(file: &str, rule: &str, level: &str, line: u64, column: u64) -> String {
    let text = if rule == "BCP190" {
        "The module is not valid: has not been restored".to_owned()
    } else {
        format!("message {rule}")
    };
    let level = if level.is_empty() {
        String::new()
    } else {
        format!(r#""level":"{level}","#)
    };
    format!(
        r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"bicep"}}}},"results":[{{"ruleId":"{rule}",{level}"message":{{"text":"{text}"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"file://{file}"}},"region":{{"startLine":{line},"charOffset":{column}}}}}}}]}}],"columnKind":"utf16CodeUnits"}}]}}"#,
        file = json_escape(file)
    )
}

/// The scratch root and the environment every bicep launch must see.
fn bicep_scratch(env: &[(OsString, OsString)]) -> PathBuf {
    assert_hermetic_scratch_home(env);
    let value = |key: &str| {
        env.iter()
            .find(|entry| {
                let known = &entry.0;
                known == key
            })
            .map(|entry| {
                let value = &entry.1;
                PathBuf::from(value)
            })
    };
    let home = value("HOME").expect("HOME is pinned");
    assert!(home.is_dir(), "HOME exists");
    assert_eq!(value("USERPROFILE"), Some(home.clone()));
    assert_eq!(
        std::fs::read_dir(&home).expect("home").count(),
        0,
        "the module cache starts empty"
    );
    let root = home.parent().and_then(Path::parent).expect("scratch root");
    assert_eq!(
        Some(root.to_path_buf()),
        value("TMPDIR"),
        "HOME lives in scratch"
    );
    let extract = value("DOTNET_BUNDLE_EXTRACT_BASE_DIR").expect("extract dir is pinned");
    assert!(extract.starts_with(root));
    for (key, want) in [
        ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
        ("DOTNET_NOLOGO", "1"),
        ("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", "1"),
    ] {
        assert_eq!(value(key), Some(PathBuf::from(want)), "{key}");
    }
    root.to_path_buf()
}

fn bicep_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let root = bicep_scratch(env);
    let config = std::fs::read_to_string(root.join("bicepconfig.json"))?;
    fake_check(config.contains("cacheRootDirectory"), &config)?;
    fake_check(config.contains("dx-bicep"), &config)?;
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let file = words
        .last()
        .ok_or_else(|| io::Error::other("bicep got no file"))?
        .clone();
    fake_check(Path::new(&file).starts_with(&root), "file in scratch")?;
    let text = std::fs::read_to_string(&file)?;
    let ok = |stdout: String| {
        Ok(ChildOutput {
            code: Some(0),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        })
    };
    match words[0].as_str() {
        "format" => {
            let formatted = text.replace("  ", " ");
            if words.iter().any(|arg| arg == "--stdout") {
                ok(formatted)
            } else {
                std::fs::write(&file, formatted)?;
                ok(String::new())
            }
        }
        "lint" => {
            fake_check(
                words[..4] == ["lint", "--no-restore", "--diagnostics-format", "sarif"],
                "bicep lint argv has the wrong shape",
            )?;
            if text.contains("= \n") {
                Ok(ChildOutput {
                    code: Some(1),
                    stdout: bicep_sarif(&file, "BCP009", "error", 1, 20).into_bytes(),
                    stderr: Vec::new(),
                })
            } else if text.contains("br:") {
                Ok(ChildOutput {
                    code: Some(1),
                    stdout: bicep_sarif(&file, "BCP190", "error", 1, 10).into_bytes(),
                    stderr: Vec::new(),
                })
            } else if text.contains("unused") {
                ok(bicep_sarif(&file, "no-unused-params", "", 1, 7))
            } else {
                ok(r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#.to_owned())
            }
        }
        other => Err(io::Error::other(format!(
            "unexpected bicep command {other}"
        ))),
    }
}

fn bicep_clean_sarif_exit_one(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout:
            br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#
                .to_vec(),
        stderr: Vec::new(),
    })
}

fn bicep_crash(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: None,
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn bicep_malformed(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"Unhandled exception".to_vec(),
        stderr: Vec::new(),
    })
}

fn bicep_missing_binary(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Err(io::Error::new(io::ErrorKind::NotFound, "no such file"))
}

#[test]
fn bicep_lint_reports_located_findings_in_a_scratch_home() {
    let backend = backend_for(
        "bicep",
        bound_tool("cfg/bicepconfig.json", b"{}"),
        bicep_fake,
    );
    let mut files = single("infra/a.bicep", BICEP_UNUSED);
    let _unused_13 = files.insert("infra/b.bicep".to_owned(), BICEP_CLEAN.to_owned());
    let findings = backend
        .diagnose("bicep", "lint", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "infra/a.bicep");
    assert_eq!(findings[0].rule_id, "no-unused-params");
    assert_eq!(findings[0].tool_id, "bicep");
    assert_eq!(
        backend
            .apply_fix("bicep", "infra/a.bicep", BICEP_UNUSED, "lint")
            .expect("check-only"),
        BICEP_UNUSED
    );
}

#[test]
fn bicep_registry_reference_is_an_error_finding_with_a_hint() {
    let backend = backend_for(
        "bicep",
        bound_tool("cfg/bicepconfig.json", b"{}"),
        bicep_fake,
    );
    let findings = backend
        .diagnose("bicep", "lint", &single("infra/a.bicep", BICEP_REGISTRY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "BCP190");
    assert!(
        findings[0]
            .message
            .contains("declare the module with bicep.registry_module"),
        "{}",
        findings[0].message
    );
}

#[test]
fn bicep_staged_registry_file_lands_in_the_home_cache() {
    fn cached(
        argv: &[OsString],
        _cwd: &Path,
        env: &[(OsString, OsString)],
    ) -> io::Result<ChildOutput> {
        let home = env
            .iter()
            .find(|entry| {
                let key = &entry.0;
                key == "HOME"
            })
            .map(|entry| {
                let value = &entry.1;
                PathBuf::from(value)
            })
            .ok_or_else(|| io::Error::other("HOME is not pinned"))?;
        let file = home.join(".bicep/br/example/m$/main.json");
        fake_check(
            std::fs::read_to_string(file)? == "{}",
            "bicep registry file has the wrong contents",
        )?;
        fake_check(argv[1] == "lint", "bicep must run lint")?;
        Ok(ChildOutput {
            code: Some(0),
            stdout:
                br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#
                    .to_vec(),
            stderr: Vec::new(),
        })
    }
    let tool = RealTool {
        tool_files: vec![(
            "dx-bicep/home/.bicep/br/example/m$/main.json".to_owned(),
            b"{}".to_vec(),
        )],
        ..bound_tool("cfg/bicepconfig.json", b"{}")
    };
    let findings = backend_for("bicep", tool, cached)
        .diagnose("bicep", "lint", &single("infra/a.bicep", BICEP_CLEAN))
        .expect("diagnosed");
    assert_eq!(findings, []);
}

#[test]
fn bicep_bound_config_is_written_at_the_scratch_root() {
    fn bound(
        argv: &[OsString],
        cwd: &Path,
        env: &[(OsString, OsString)],
    ) -> io::Result<ChildOutput> {
        let root = bicep_scratch(env);
        let config = std::fs::read_to_string(root.join("bicepconfig.json"))?;
        fake_check(config.contains("bound-marker"), &config)?;
        bicep_fake(argv, cwd, env)
    }
    let backend = backend_for("bicep", bicep_tool("{\"bound-marker\":1}"), bound);
    let findings = backend
        .diagnose("bicep", "lint", &single("infra/a.bicep", BICEP_CLEAN))
        .expect("diagnosed");
    assert_eq!(findings, []);
}

#[test]
fn bicep_format_compares_stdout_and_fix_rewrites_the_file() {
    let backend = backend_for(
        "bicep",
        bound_tool("cfg/bicepconfig.json", b"{}"),
        bicep_fake,
    );
    assert_eq!(
        backend
            .diagnose("bicep", "format", &single("infra/a.bicep", BICEP_CLEAN))
            .expect("clean"),
        []
    );
    let findings = backend
        .diagnose("bicep", "format", &single("infra/a.bicep", BICEP_DIRTY))
        .expect("dirty");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "infra/a.bicep");
    assert_eq!(
        backend
            .apply_fix("bicep", "infra/a.bicep", BICEP_DIRTY, "format")
            .expect("fixed"),
        BICEP_CLEAN
    );
}

#[test]
fn bicep_format_fails_on_a_syntax_error_but_not_on_other_lint_errors() {
    let backend = backend_for(
        "bicep",
        bound_tool("cfg/bicepconfig.json", b"{}"),
        bicep_fake,
    );
    let err = backend
        .diagnose(
            "bicep",
            "format",
            &single("infra/a.bicep", "param name string = \n"),
        )
        .expect_err("syntax error");
    assert!(
        err.to_string()
            .contains("infra/a.bicep:1:20 does not parse"),
        "{err}"
    );
    assert_eq!(
        backend
            .diagnose("bicep", "format", &single("infra/a.bicep", BICEP_REGISTRY))
            .expect("registry"),
        []
    );
}

#[test]
fn bicep_failures_are_never_clean() {
    let one = single("infra/a.bicep", BICEP_CLEAN);
    let cases: [(Spawn, bool); 4] = [
        (bicep_clean_sarif_exit_one, false),
        (bicep_crash, false),
        (bicep_malformed, true),
        (bicep_missing_binary, false),
    ];
    for (spawn, skip_format) in cases {
        for capability in ["lint", "format"] {
            if capability == "format" && skip_format {
                continue; // format output is source text; garbage there is a diff, not a parse error
            }
            let _unused_14 = backend_for("bicep", plain_tool(), spawn)
                .diagnose("bicep", capability, &one)
                .expect_err("a failed run is an error");
        }
    }
}

#[test]
fn bicep_has_no_delegated_mode() {
    let tool = RealTool {
        upstream_diagnostics: vec![PathBuf::from("/fake/up.json")],
        ..bound_tool("cfg/bicepconfig.json", b"{}")
    };
    let err = backend_for("bicep", tool, bicep_fake)
        .diagnose("bicep", "lint", &single("infra/a.bicep", BICEP_CLEAN))
        .expect_err("delegated");
    assert!(err.to_string().contains("no delegated mode"), "{err}");
}

fn cmakelint_tool(config: &str) -> RealTool {
    RealTool {
        config_rel: Some("cmake/.cmakelintrc".to_owned()),
        tool_files: vec![("cmake/.cmakelintrc".to_owned(), config.as_bytes().to_vec())],
        ..plain_tool()
    }
}

fn cmakelint_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let _unused_15 = CMAKELINT_SPAWNS.bump();
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let config = words[0]
        .strip_prefix("--config=")
        .ok_or_else(|| io::Error::other("cmakelint got no --config flag"))?;
    fake_check(Path::new(config).is_file(), "config file exists")?;
    fake_check(
        words[1] == "--",
        "cmakelint argv must separate the files with --",
    )?;
    let configured = std::fs::read_to_string(config)?;
    let mut stdout = String::new();
    let mut total = 0;
    for name in &words[2..] {
        if std::fs::read_to_string(name)?.contains("SET(") {
            writeln!(
                stdout,
                "{name}:2: Command must be lowercase [readability/wonkycase]"
            )
            .map_err(io::Error::other)?;
            total += 1;
        }
    }
    // A bound config's marker reaches the tool through the file it names.
    if configured.contains("filter=-readability/wonkycase") {
        stdout.clear();
        total = 0;
    }
    Ok(ChildOutput {
        code: Some(i32::from(total > 0)),
        stdout: stdout.into_bytes(),
        stderr: format!("Total Errors: {total}\n").into_bytes(),
    })
}

fn cmakelint_exit_one(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: b"Total Errors: 0\n".to_vec(),
    })
}

fn cmakelint_crash(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: None,
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn cmakelint_malformed(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"not a finding\n".to_vec(),
        stderr: b"Total Errors: 0\n".to_vec(),
    })
}

fn cmakelint_missing_binary(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Err(io::Error::new(io::ErrorKind::NotFound, "no such file"))
}

#[test]
fn cmakelint_lints_every_file_in_one_check_only_run() {
    let backend = backend_for("cmakelint", plain_tool(), cmakelint_fake);
    let mut files = single("CMakeLists.txt", CMAKELINT_DIRTY);
    let _unused_16 = files.insert("cmake/b.cmake".to_owned(), CMAKELINT_CLEAN.to_owned());
    let before = CMAKELINT_SPAWNS.get();
    let findings = backend
        .diagnose("cmakelint", "lint", &files)
        .expect("diagnosed");
    assert_eq!(CMAKELINT_SPAWNS.get() - before, 1);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "CMakeLists.txt");
    assert_eq!(findings[0].rule_id, "readability/wonkycase");
    assert_eq!(findings[0].tool_id, "cmakelint");
    assert_eq!(
        backend
            .apply_fix("cmakelint", "CMakeLists.txt", CMAKELINT_DIRTY, "lint")
            .expect("check-only"),
        CMAKELINT_DIRTY
    );
}

#[test]
fn cmakelint_unbound_config_uses_the_shipped_config() {
    let backend = backend_for("cmakelint", plain_tool(), cmakelint_fake);
    let findings = backend
        .diagnose(
            "cmakelint",
            "lint",
            &single("CMakeLists.txt", CMAKELINT_CLEAN),
        )
        .expect("the shipped config is written when none is bound");
    assert_eq!(findings, []);
}

#[test]
fn cmakelint_bound_config_reaches_the_tool() {
    let backend = backend_for(
        "cmakelint",
        cmakelint_tool("filter=-readability/wonkycase\n"),
        cmakelint_fake,
    );
    let findings = backend
        .diagnose(
            "cmakelint",
            "lint",
            &single("CMakeLists.txt", CMAKELINT_DIRTY),
        )
        .expect("diagnosed");
    assert!(
        findings.is_empty(),
        "the bound filter suppressed the finding"
    );
}

#[test]
fn cmakelint_rejects_quiet_unknown_keys_and_unreadable_configs() {
    for config in ["quiet\n", "spacs=4\n"] {
        let err = backend_for("cmakelint", cmakelint_tool(config), cmakelint_fake)
            .diagnose(
                "cmakelint",
                "lint",
                &single("CMakeLists.txt", CMAKELINT_CLEAN),
            )
            .expect_err("disallowed config");
        assert!(err.to_string().contains("cmakelint config"), "{err}");
    }
    let tool = RealTool {
        config_rel: Some("cmake/missing".to_owned()),
        ..plain_tool()
    };
    let _unused_17 = backend_for("cmakelint", tool, cmakelint_fake)
        .diagnose(
            "cmakelint",
            "lint",
            &single("CMakeLists.txt", CMAKELINT_CLEAN),
        )
        .expect_err("an unreadable config is never ignored");
}

#[test]
fn cmakelint_failures_are_never_clean() {
    let one = single("CMakeLists.txt", CMAKELINT_CLEAN);
    for spawn in [
        cmakelint_exit_one,
        cmakelint_crash,
        cmakelint_malformed,
        cmakelint_missing_binary,
    ] {
        let _unused_18 = backend_for("cmakelint", plain_tool(), spawn)
            .diagnose("cmakelint", "lint", &one)
            .expect_err("a failed run is an error");
    }
}

#[test]
fn cmakelint_has_no_delegated_mode() {
    let tool = RealTool {
        upstream_diagnostics: vec![PathBuf::from("/fake/up.json")],
        ..plain_tool()
    };
    let err = backend_for("cmakelint", tool, cmakelint_fake)
        .diagnose(
            "cmakelint",
            "lint",
            &single("CMakeLists.txt", CMAKELINT_CLEAN),
        )
        .expect_err("delegated");
    assert!(err.to_string().contains("no delegated mode"), "{err}");
}

fn sqlfluff_tool(config: &str) -> RealTool {
    RealTool {
        config_rel: Some("sql/.sqlfluff".to_owned()),
        tool_files: vec![("sql/.sqlfluff".to_owned(), config.as_bytes().to_vec())],
        ..plain_tool()
    }
}

fn sqlfluff_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fake_check(
        env.iter().all(|entry| {
            let key = &entry.0;
            key != "HOME"
        }),
        "HOME leaked",
    )?;
    let _unused_19 = SQLFLUFF_SPAWNS.bump();
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        words[..3] == ["lint", "--format", "json"],
        "sqlfluff must run lint --format json",
    )?;
    let config_at = words
        .iter()
        .position(|arg| arg == "--config")
        .ok_or_else(|| io::Error::other("sqlfluff got no --config"))?;
    fake_check(
        Path::new(&words[config_at + 1]).is_file(),
        "config file exists",
    )?;
    fake_check(
        words[config_at + 2] == "--dialect",
        "sqlfluff argv is missing --dialect",
    )?;
    fake_check(
        words[config_at + 4] == "--ignore-local-config",
        "sqlfluff argv is missing --ignore-local-config",
    )?;
    let separator = words
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("sqlfluff argv has no -- separator"))?;
    let mut entries = Vec::new();
    let mut dirty = false;
    for name in &words[separator + 1..] {
        let violations = if std::fs::read_to_string(name)?.contains("a,b") {
            dirty = true;
            r#"{"start_line_no":1,"start_line_pos":9,"code":"LT01","description":"Expected single whitespace.","name":"layout.spacing","warning":false}"#
        } else {
            ""
        };
        entries.push(format!(
            r#"{{"filepath":"{name}","violations":[{violations}],"statistics":{{}},"timings":{{}}}}"#,
name = json_escape(name)
        ));
    }
    Ok(ChildOutput {
        code: Some(i32::from(dirty)),
        stdout: format!("[{}]", entries.join(",")).into_bytes(),
        stderr: Vec::new(),
    })
}

fn sqlfluff_usage_error(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(2),
        stdout: Vec::new(),
        stderr: b"User Error: No dialect was specified.\n".to_vec(),
    })
}

fn sqlfluff_malformed(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"not json".to_vec(),
        stderr: Vec::new(),
    })
}

fn sqlfluff_skips_every_file(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"[]".to_vec(),
        stderr: b"WARNING    Length of file is over the limit. Skipping".to_vec(),
    })
}

#[test]
fn sqlfluff_lints_every_file_in_one_run_and_stays_check_only() {
    let backend = backend_for("sqlfluff", sqlfluff_tool(SQLFLUFF_CONFIG), sqlfluff_fake);
    let mut files = single("db/a.sql", SQL_DIRTY);
    let _unused_20 = files.insert("db/b.sql".to_owned(), SQL_CLEAN.to_owned());
    let before = SQLFLUFF_SPAWNS.get();
    let findings = backend
        .diagnose("sqlfluff", "lint", &files)
        .expect("diagnosed");
    assert_eq!(SQLFLUFF_SPAWNS.get() - before, 1);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "db/a.sql");
    assert_eq!(findings[0].rule_id, "LT01");
    assert_eq!(findings[0].tool_id, "sqlfluff");
    assert_eq!(
        backend
            .apply_fix("sqlfluff", "db/a.sql", SQL_DIRTY, "lint")
            .expect("check-only"),
        SQL_DIRTY
    );
}

#[test]
fn sqlfluff_without_a_config_is_refused() {
    let backend = backend_for("sqlfluff", plain_tool(), sqlfluff_fake);
    let before = SQLFLUFF_SPAWNS.get();
    let err = backend
        .diagnose("sqlfluff", "lint", &single("db/a.sql", SQL_CLEAN))
        .expect_err("needs a config");
    assert!(
        err.to_string()
            .contains("invariant: sqlfluff reached the runner with no bound config"),
        "{err}"
    );
    assert_eq!(SQLFLUFF_SPAWNS.get(), before);
}

#[test]
fn sqlfluff_refuses_a_config_the_preflight_rejects() {
    for config in [
        "[sqlfluff]\ndialect = postgres\n",
        "[sqlfluff]\ntemplater = dbt\n",
        "[sqlfluff]\n[sqlfluff:templater:jinja]\nload_macros_from_path = m\n",
    ] {
        let err = backend_for("sqlfluff", sqlfluff_tool(config), sqlfluff_fake)
            .diagnose("sqlfluff", "lint", &single("db/a.sql", SQL_CLEAN))
            .expect_err(config);
        assert!(err.to_string().contains("sqlfluff config"), "{err}");
    }
}

#[test]
fn sqlfluff_refuses_inline_directives_that_load_files() {
    let sql = "-- sqlfluff:templater:jinja:library_path:/some/dir\nselect a from t\n";
    let err = backend_for("sqlfluff", sqlfluff_tool(SQLFLUFF_CONFIG), sqlfluff_fake)
        .diagnose("sqlfluff", "lint", &single("db/a.sql", sql))
        .expect_err("inline library_path");
    assert!(
        err.to_string().contains("inline sqlfluff directive"),
        "{err}"
    );
}

#[test]
fn sqlfluff_failures_are_never_clean() {
    let one = single("db/a.sql", SQL_CLEAN);
    for spawn in [
        sqlfluff_usage_error,
        sqlfluff_malformed,
        sqlfluff_skips_every_file,
        cfn_lint_crash,
        cfn_lint_missing_binary,
    ] {
        let _unused_21 = backend_for("sqlfluff", sqlfluff_tool(SQLFLUFF_CONFIG), spawn)
            .diagnose("sqlfluff", "lint", &one)
            .expect_err("a failed run is an error");
    }
}

#[test]
fn sqlfluff_has_no_delegated_mode() {
    let tool = RealTool {
        upstream_diagnostics: vec![PathBuf::from("/fake/up.json")],
        ..sqlfluff_tool(SQLFLUFF_CONFIG)
    };
    let err = backend_for("sqlfluff", tool, sqlfluff_fake)
        .diagnose("sqlfluff", "lint", &single("db/a.sql", SQL_CLEAN))
        .expect_err("delegated");
    assert!(err.to_string().contains("no delegated mode"), "{err}");
}

/// Records each argv, then behaves as `sqlfluff format` (rewrites `a,b`) or as the lint fake.
fn sqlfluff_format_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    SQLFLUFF_FORMAT_ARGV.with(|log| log.borrow_mut().push(words.clone()));
    if words[0] != "format" {
        return sqlfluff_fake(argv, cwd, env);
    }
    fake_check(
        words[1] == "--config",
        "sqlfluff format must pass --config first",
    )?;
    fake_check(
        words[3] == "--dialect",
        "sqlfluff format must pass --dialect",
    )?;
    fake_check(
        words[5] == "--ignore-local-config",
        "sqlfluff format must pass --ignore-local-config",
    )?;
    let separator = words
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("sqlfluff argv has no -- separator"))?;
    for name in &words[separator + 1..] {
        let text = std::fs::read_to_string(name)?;
        std::fs::write(name, text.replace("a,b", "a, b"))?;
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
fn sqlfluff_format_check_lints_with_only_the_format_rules() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_tool("[sqlfluff]\nexclude_rules = LT01\n"),
        sqlfluff_format_fake,
    );
    SQLFLUFF_FORMAT_ARGV.with(|log| log.borrow_mut().clear());
    let findings = backend
        .diagnose("sqlfluff", "format", &single("db/a.sql", SQL_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    let calls = SQLFLUFF_FORMAT_ARGV.with(|log| log.borrow().clone());
    let argv = calls.last().expect("spawned");
    let at = argv
        .iter()
        .position(|arg| arg == "--rules")
        .expect("--rules");
    assert_eq!(argv[at + 1], commands::SQLFLUFF_FORMAT_RULES);
    let clean = backend
        .diagnose("sqlfluff", "format", &single("db/a.sql", SQL_CLEAN))
        .expect("diagnosed");
    assert_eq!(clean, []);
}

/// Records each run's `--dialect` and file names, and reports every file clean.
fn sqlfluff_dialect_fake(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let words: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let at = words
        .iter()
        .position(|arg| arg == "--dialect")
        .ok_or_else(|| io::Error::other("sqlfluff got no --dialect flag"))?;
    let separator = words
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("sqlfluff argv has no -- separator"))?;
    let names: Vec<String> = words[separator + 1..].to_vec();
    let entries: Vec<String> = names
        .iter()
        .map(|name| {
            format!(
                r#"{{"filepath":"{name}","violations":[],"statistics":{{}},"timings":{{}}}}"#,
                name = json_escape(name)
            )
        })
        .collect();
    let files = names
        .iter()
        .map(|name| name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned())
        .collect();
    SQLFLUFF_DIALECT_RUNS.with(|log| log.borrow_mut().push((words[at + 1].clone(), files)));
    Ok(ChildOutput {
        code: Some(0),
        stdout: format!("[{}]", entries.join(",")).into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn sqlfluff_dialect_comes_from_the_tool_or_the_file_suffix() {
    let mut files = single("db/a.sql", SQL_CLEAN);
    let _unused_22 = files.insert("db/b.postgresql.sql".to_owned(), SQL_CLEAN.to_owned());
    let _unused_23 = files.insert("db/c.transactsql.sql".to_owned(), SQL_CLEAN.to_owned());
    SQLFLUFF_DIALECT_RUNS.with(|log| log.borrow_mut().clear());
    let _unused_24 = backend_for(
        "sqlfluff",
        sqlfluff_tool(SQLFLUFF_CONFIG),
        sqlfluff_dialect_fake,
    )
    .diagnose("sqlfluff", "lint", &files)
    .expect("diagnosed");
    let mut runs = SQLFLUFF_DIALECT_RUNS.with(|log| log.borrow().clone());
    runs.sort();
    let want = |dialect: &str, file: &str| (dialect.to_owned(), vec![file.to_owned()]);
    assert_eq!(
        runs,
        [
            want("ansi", "a.sql"),
            want("postgres", "b.postgresql.sql"),
            want("tsql", "c.transactsql.sql"),
        ]
    );
    SQLFLUFF_DIALECT_RUNS.with(|log| log.borrow_mut().clear());
    let tool = RealTool {
        dialect: Some("sparksql".to_owned()),
        ..sqlfluff_tool(SQLFLUFF_CONFIG)
    };
    let _unused_25 = backend_for("sqlfluff", tool, sqlfluff_dialect_fake)
        .diagnose("sqlfluff", "lint", &files)
        .expect("diagnosed");
    let sparksql_runs = SQLFLUFF_DIALECT_RUNS.with(|log| log.borrow().clone());
    assert_eq!(sparksql_runs.len(), 1);
    assert_eq!(sparksql_runs[0].0, "sparksql");
    assert_eq!(sparksql_runs[0].1.len(), 3);
}

#[test]
fn sqlfluff_refuses_a_dialect_it_does_not_know() {
    let tool = RealTool {
        dialect: Some("n1ql".to_owned()),
        ..sqlfluff_tool(SQLFLUFF_CONFIG)
    };
    let err = backend_for("sqlfluff", tool, sqlfluff_dialect_fake)
        .diagnose("sqlfluff", "lint", &single("db/a.sql", SQL_CLEAN))
        .expect_err("unknown dialect");
    assert!(err.to_string().contains("`n1ql` dialect"), "{err}");
}

#[test]
fn sqlfluff_format_refuses_a_config_the_preflight_rejects() {
    for config in [
        "[sqlfluff]\ntemplater = dbt\n",
        "[sqlfluff]\ndialect = ansi\n",
    ] {
        let backend = backend_for("sqlfluff", sqlfluff_tool(config), sqlfluff_format_fake);
        let check = backend
            .diagnose("sqlfluff", "format", &single("db/a.sql", SQL_CLEAN))
            .expect_err(config);
        assert!(check.to_string().contains("sqlfluff config"), "{check}");
        let fix = backend
            .apply_fix("sqlfluff", "db/a.sql", SQL_DIRTY, "format")
            .expect_err(config);
        assert!(fix.to_string().contains("sqlfluff config"), "{fix}");
    }
}

#[test]
fn sqlfluff_format_fix_refuses_inline_directives_that_load_files() {
    let sql = "-- sqlfluff:templater:jinja:library_path:/some/dir\nselect a,b from t\n";
    let err = backend_for(
        "sqlfluff",
        sqlfluff_tool(SQLFLUFF_CONFIG),
        sqlfluff_format_fake,
    )
    .apply_fix("sqlfluff", "db/a.sql", sql, "format")
    .expect_err("inline library_path");
    assert!(
        err.to_string().contains("inline sqlfluff directive"),
        "{err}"
    );
}

#[test]
fn sqlfluff_format_fix_rewrites_and_lint_fix_stays_check_only() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_tool(SQLFLUFF_CONFIG),
        sqlfluff_format_fake,
    );
    let fixed = backend
        .apply_fix("sqlfluff", "db/a.sql", SQL_DIRTY, "format")
        .expect("formatted");
    assert_eq!(fixed, "select a, b from t\n");
    assert_eq!(
        backend
            .apply_fix("sqlfluff", "db/a.sql", SQL_DIRTY, "lint")
            .expect("check-only"),
        SQL_DIRTY
    );
}

fn sqlfluff_nested_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let words: Vec<String> = argv
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    SQLFLUFF_NESTED_ARGV.with(|log| log.borrow_mut().push(words.clone()));
    fake_check(
        words.iter().any(|arg| arg == "--ignore-local-config"),
        "sqlfluff nested run must ignore local config",
    )?;
    if words[0] == "format" {
        return sqlfluff_format_fake(argv, cwd, env);
    }
    sqlfluff_fake(argv, cwd, env)
}

fn sqlfluff_nested_tool(nested: &str) -> RealTool {
    let mut tool = sqlfluff_tool(SQLFLUFF_CONFIG);
    tool.tool_files
        .push(("sql/sub/.sqlfluff".to_owned(), nested.as_bytes().to_vec()));
    tool
}

fn nested_config_args(files: &[&str]) -> Vec<Vec<String>> {
    SQLFLUFF_NESTED_ARGV.with(|log| {
        log.borrow()
            .iter()
            .filter(|args| {
                let separator = args.iter().position(|arg| arg == "--").expect("separator");
                files
                    .iter()
                    .any(|file| args[separator + 1..].iter().any(|arg| arg.ends_with(file)))
            })
            .cloned()
            .collect()
    })
}

#[test]
fn sqlfluff_nested_configs_split_the_run_by_directory() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_nested_tool("[sqlfluff]\ntemplater = placeholder\n"),
        sqlfluff_nested_fake,
    );
    let mut files = single("sql/a_nested_check.sql", SQL_DIRTY);
    let _unused_26 = files.insert(
        "sql/sub/b_nested_check.sql".to_owned(),
        SQL_CLEAN.to_owned(),
    );
    let findings = backend
        .diagnose("sqlfluff", "lint", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    let runs = nested_config_args(&["a_nested_check.sql", "b_nested_check.sql"]);
    assert_eq!(runs.len(), 2);
    let config = |args: &Vec<String>| {
        let at = args
            .iter()
            .position(|arg| arg == "--config")
            .expect("config");
        args[at + 1].clone()
    };
    assert_ne!(config(&runs[0]), config(&runs[1]));
    let merged = runs
        .iter()
        .map(config)
        .find(|path| path.contains(".dx-sqlfluff"))
        .expect("merged config");
    assert!(merged.ends_with(".sqlfluff"));
}

#[test]
fn sqlfluff_without_nested_configs_keeps_the_bound_config() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_tool(SQLFLUFF_CONFIG),
        sqlfluff_nested_fake,
    );
    let mut files = single("sql/a_plain.sql", SQL_CLEAN);
    let _unused_27 = files.insert("sql/sub/b_plain.sql".to_owned(), SQL_CLEAN.to_owned());
    let _unused_28 = backend
        .diagnose("sqlfluff", "lint", &files)
        .expect("diagnosed");
    let runs = nested_config_args(&["a_plain.sql", "b_plain.sql"]);
    assert_eq!(runs.len(), 1);
    assert!(runs[0].iter().all(|arg| !arg.contains(".dx-sqlfluff")));
}

#[test]
fn sqlfluff_refuses_a_nested_config_with_a_banned_templater() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_nested_tool("[sqlfluff]\ntemplater = python\n"),
        sqlfluff_nested_fake,
    );
    let err = backend
        .diagnose("sqlfluff", "lint", &single("sql/sub/c.sql", SQL_CLEAN))
        .expect_err("refused");
    let text = err.to_string();
    assert!(text.contains("sql/sub/.sqlfluff"), "{text}");
    assert!(text.contains("templater"), "{text}");
}

#[test]
fn sqlfluff_format_fix_uses_the_merged_config_below_a_nested_config() {
    let backend = backend_for(
        "sqlfluff",
        sqlfluff_nested_tool("[sqlfluff]\ntemplater = placeholder\n"),
        sqlfluff_nested_fake,
    );
    let plain = backend
        .apply_fix("sqlfluff", "sql/a_nested_fix.sql", SQL_DIRTY, "format")
        .expect("formatted");
    let nested = backend
        .apply_fix("sqlfluff", "sql/sub/b_nested_fix.sql", SQL_DIRTY, "format")
        .expect("formatted");
    assert_eq!(plain, "select a, b from t\n");
    assert_eq!(nested, "select a, b from t\n");
    let runs = nested_config_args(&["a_nested_fix.sql", "b_nested_fix.sql"]);
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|args| args[0] == "format"));
    let merged = runs
        .iter()
        .filter(|args| args.iter().any(|arg| arg.contains(".dx-sqlfluff")))
        .count();
    assert_eq!(merged, 1);
}

#[test]
fn latexindent_crlf_settles_to_the_source_line_ending() {
    let crlf = "a\r\n\tb\r\n";
    let lf = RealBackend::settle("latexindent", "a.tex", "a\nb\n", crlf.to_owned());
    assert_eq!(lf.expect("lf"), "a\n\tb\n");
    let kept = RealBackend::settle("latexindent", "a.tex", "a\r\nb\r\n", crlf.to_owned());
    assert_eq!(kept.expect("crlf"), crlf);
}

fn typstyle_tool(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fake_check(
        env.iter().any(|entry| {
            let key = &entry.0;
            let value = &entry.1;
            key == "NO_COLOR" && value == "1"
        }),
        "typstyle runs without colour",
    )?;
    let write = argv.iter().any(|arg| arg == "-i");
    fake_check(
        write || argv.iter().any(|arg| arg == "--check"),
        "typstyle must check or write",
    )?;
    fake_check(!argv.iter().any(|arg| arg == "-q"), "-q hides the listing")?;
    let mut stdout = String::new();
    let mut stderr = String::new();
    let mut code = 0;
    for arg in argv
        .iter()
        .skip(1)
        .filter(|arg| !arg.to_string_lossy().starts_with('-'))
    {
        let path = Path::new(arg);
        let shown = path
            .strip_prefix(cwd)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned();
        let body = std::fs::read_to_string(path)?;
        if body.contains("erroneous") {
            writeln!(
                stderr,
                "warn: Failed to parse {shown}. The source is erroneous."
            )
            .map_err(io::Error::other)?;
        } else if body.contains("   ") {
            if write {
                std::fs::write(path, body.replace("   ", " "))?;
            } else {
                writeln!(stdout, "Would reformat: {shown}").map_err(io::Error::other)?;
                code = 1;
            }
        }
    }
    Ok(ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
    })
}

fn typstyle_unknown_exit(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(7),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn typstyle_junk(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"all good\n".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn typstyle_check_reports_dirty_files_by_workspace_path() {
    let backend = backend_for("typstyle", plain_tool(), typstyle_tool);
    let mut files = single("docs/a.typ", TYPST_DIRTY);
    let _unused_29 = files.insert("docs/b.typ".to_owned(), TYPST_CLEAN.to_owned());
    let findings = backend
        .diagnose("typstyle", "format", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "typstyle");
    assert_eq!(findings[0].path, "docs/a.typ");
    assert_eq!(
        backend
            .diagnose("typstyle", "format", &single("docs/b.typ", TYPST_CLEAN))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn typstyle_apply_rewrites_the_owned_file_and_the_recheck_is_clean() {
    let backend = backend_for("typstyle", plain_tool(), typstyle_tool);
    let fixed = backend
        .apply_fix("typstyle", "docs/a.typ", TYPST_DIRTY, "format")
        .expect("fixed");
    assert_eq!(fixed, TYPST_CLEAN);
    assert_eq!(
        backend
            .diagnose("typstyle", "format", &single("docs/a.typ", &fixed))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn typstyle_syntax_error_at_exit_zero_is_never_clean() {
    let backend = backend_for("typstyle", plain_tool(), typstyle_tool);
    let findings = backend
        .diagnose("typstyle", "format", &single("a.typ", TYPST_ERRONEOUS))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "a.typ");
    // typstyle leaves the erroneous file as it was, so the recheck still reports it.
    let kept = backend
        .apply_fix("typstyle", "a.typ", TYPST_ERRONEOUS, "format")
        .expect("fix round completes");
    assert_eq!(kept, TYPST_ERRONEOUS);
    let again = backend
        .diagnose("typstyle", "format", &single("a.typ", &kept))
        .expect("diagnosed");
    assert_eq!(again.len(), 1);
}

#[test]
fn typstyle_unknown_exit_and_junk_output_are_never_clean() {
    let spawns: [Spawn; 2] = [typstyle_unknown_exit, typstyle_junk];
    for tool in spawns {
        let backend = backend_for("typstyle", plain_tool(), tool);
        let _unused_30 = backend
            .diagnose("typstyle", "format", &single("a.typ", TYPST_CLEAN))
            .expect_err("malformed output is never clean");
    }
}

/// A fake nixfmt that follows the real contract: `--check` never writes, a syntax error exits 1
/// with a located block on stderr and leaves the file alone, and a fix rewrites unformatted files.
fn fake_nixfmt(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let check = argv.iter().any(|arg| arg == "--check");
    let mut stderr = String::new();
    for file in argv.iter().skip(1).filter(|arg| *arg != "--check") {
        let name = file.to_string_lossy().into_owned();
        let text = std::fs::read_to_string(file)?;
        if text.contains("BROKEN") {
            write!(stderr, "{name}:1:7:\n  |\n1 | {{ a = ; }}\n  |       ^^^^\nunexpected \";\"\nexpecting expression\n\n").map_err(io::Error::other)?;
        } else if text != NIXFMT_CLEAN {
            if check {
                writeln!(stderr, "{name}: not formatted").map_err(io::Error::other)?;
            } else {
                std::fs::write(file, NIXFMT_CLEAN)?;
            }
        }
    }
    Ok(ChildOutput {
        code: Some(i32::from(!stderr.is_empty())),
        stdout: Vec::new(),
        stderr: stderr.into_bytes(),
    })
}

/// A fake `dx_topiary` that follows its contract: check mode lists the paths that would change
/// and exits 1, `--write` rewrites them, and a file holding `BROKEN` is a syntax error (exit 2).
fn fake_topiary(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let write = argv.iter().any(|arg| arg == "--write");
    let mut dirty = String::new();
    let mut stderr = String::new();
    for file in argv.iter().skip(1).filter(|arg| *arg != "--write") {
        let name = file.to_string_lossy().into_owned();
        let text = std::fs::read_to_string(file)?;
        if text.contains("BROKEN") {
            writeln!(stderr, "{name}:1:5: syntax error").map_err(io::Error::other)?;
        } else if text != TOPIARY_CLEAN {
            if write {
                std::fs::write(file, TOPIARY_CLEAN)?;
            } else {
                writeln!(dirty, "{name}").map_err(io::Error::other)?;
            }
        }
    }
    let code = if stderr.is_empty() {
        i32::from(!dirty.is_empty())
    } else {
        2
    };
    Ok(ChildOutput {
        code: Some(code),
        stdout: dirty.into_bytes(),
        stderr: stderr.into_bytes(),
    })
}

#[test]
fn topiary_reports_a_dirty_file_and_fix_rewrites_it() {
    let backend = backend_for("topiary", plain_tool(), fake_topiary);
    let findings = backend
        .diagnose("topiary", "format", &single("a.ml", "let   x=1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "topiary");
    assert_eq!(findings[0].path, "a.ml");
    assert_eq!(
        backend
            .diagnose("topiary", "format", &single("a.mli", TOPIARY_CLEAN))
            .expect("diagnosed"),
        []
    );
    let fixed = backend
        .apply_fix("topiary", "a.ml", "let   x=1\n", "format")
        .expect("fixed");
    assert_eq!(fixed, TOPIARY_CLEAN);
}

#[test]
fn topiary_syntax_error_is_an_error_not_a_clean_run() {
    let backend = backend_for("topiary", plain_tool(), fake_topiary);
    let _unused_31 = backend
        .diagnose("topiary", "format", &single("a.ml", "BROKEN\n"))
        .expect_err("diagnosis is an error");
}

fn tflint_arg<'a>(argv: &'a [OsString], prefix: &str) -> Vec<&'a str> {
    argv.iter()
        .filter_map(|arg| arg.to_str()?.strip_prefix(prefix))
        .collect()
}

fn tflint_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let _unused_32 = TFLINT_SPAWNS.bump();
    assert_hermetic(env);
    let value = |key: &str| {
        env.iter()
            .find(|entry| {
                let known = &entry.0;
                known == key
            })
            .map(|entry| {
                let value = &entry.1;
                PathBuf::from(value)
            })
    };
    let plugins = value("TFLINT_PLUGIN_DIR")
        .ok_or_else(|| io::Error::other("TFLINT_PLUGIN_DIR is not pinned"))?;
    fake_check(value("HOME").is_none(), "HOME never reaches tflint")?;
    fake_check(plugins.is_dir(), "tflint plugin dir is missing")?;
    fake_check(
        std::fs::read_dir(&plugins)?.count() == 0,
        "tflint plugin dir is not empty",
    )?;
    fake_check(
        value("TFLINT_CONFIG_FILE").is_none(),
        "TFLINT_CONFIG_FILE leaked",
    )?;
    if cfg!(unix) {
        let tmp = value("TMPDIR").ok_or_else(|| io::Error::other("TMPDIR is not pinned"))?;
        fake_check(
            tmp.as_os_str().len() < 48,
            &format!("socket-safe TMPDIR, got {tmp:?}"),
        )?;
    }
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .ok_or_else(|| io::Error::other("tflint always gets --config"))?;
    let config = PathBuf::from(&argv[at + 1]);
    fake_check(
        config.ends_with("cfg/.tflint.hcl"),
        &format!("tflint reads the bound config, got {config:?}"),
    )?;
    let text = std::fs::read_to_string(&config)?;
    fake_check(
        text.contains("call_module_type = \"none\""),
        "tflint config lacks call_module_type",
    )?;
    fake_check(
        text.contains("preset  = \"recommended\""),
        "tflint config lacks the recommended preset",
    )?;
    for flag in ["--format=json", "--no-color", "--call-module-type=none"] {
        fake_check(
            argv.iter().any(|arg| arg == flag),
            &format!("{flag} is passed"),
        )?;
    }
    let dir = tflint_arg(argv, "--chdir=")[0].to_owned();
    let filters = tflint_arg(argv, "--filter=");
    let mut flagged = Vec::new();
    for name in &filters {
        if std::fs::read_to_string(cwd.join(&dir).join(name))?.contains("bad") {
            flagged.push(name);
        }
    }
    let issues: Vec<serde_json::Value> = flagged
        .into_iter()
        .map(|name| {
            serde_json::json!({
                "rule": {"name": "terraform_typed_variables", "severity": "warning", "link": ""},
                "message": "variable has no type",
                "range": {
                    "filename": format!("{dir}/{name}"),
                    "start": {"line": 1, "column": 1},
                    "end": {"line": 1, "column": 3},
                },
            })
        })
        .collect();
    let code = if issues.is_empty() { 0 } else { 2 };
    Ok(ChildOutput {
        code: Some(code),
        stdout: serde_json::json!({"issues": issues, "errors": []})
            .to_string()
            .into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn nixfmt_reports_a_dirty_file_and_fix_rewrites_it() {
    let backend = backend_for("nixfmt", plain_tool(), fake_nixfmt);
    let findings = backend
        .diagnose("nixfmt", "format", &single("a.nix", "{a=1;}\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "nixfmt");
    assert_eq!(findings[0].path, "a.nix");
    assert_eq!(
        backend
            .diagnose("nixfmt", "format", &single("a.nix", NIXFMT_CLEAN))
            .expect("diagnosed"),
        []
    );
    let fixed = backend
        .apply_fix("nixfmt", "a.nix", "{a=1;}\n", "format")
        .expect("fixed");
    assert_eq!(fixed, NIXFMT_CLEAN);
    assert_eq!(
        backend
            .diagnose("nixfmt", "format", &single("a.nix", &fixed))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn nixfmt_syntax_error_is_reported_and_a_fix_leaves_it_unchanged() {
    let backend = backend_for("nixfmt", plain_tool(), fake_nixfmt);
    let findings = backend
        .diagnose("nixfmt", "format", &single("b.nix", "BROKEN\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "b.nix");
    assert_eq!(
        backend
            .apply_fix("nixfmt", "b.nix", "BROKEN\n", "format")
            .expect("kept"),
        "BROKEN\n"
    );
}

#[test]
fn tflint_runs_once_per_directory_with_scratch_home_and_bound_config() {
    TFLINT_SPAWNS.reset();
    let backend = backend_for("tflint", bound_tool(
            "cfg/.tflint.hcl",
            b"config {\n  call_module_type = \"none\"\n}\n\nplugin \"terraform\" {\n  enabled = true\n  preset  = \"recommended\"\n}\n",
        ), tflint_fake);
    let mut files = BTreeMap::new();
    let _unused_33 = files.insert("infra/a/main.tf".to_owned(), "bad\n".to_owned());
    let _unused_34 = files.insert("infra/a/vars.tf".to_owned(), "ok\n".to_owned());
    let _unused_35 = files.insert("infra/b/main.tf".to_owned(), "bad\n".to_owned());
    let findings = backend
        .diagnose("tflint", "lint", &files)
        .expect("diagnosed");
    assert_eq!(TFLINT_SPAWNS.get(), 2);
    let mut paths: Vec<&str> = findings.iter().map(|item| item.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["infra/a/main.tf", "infra/b/main.tf"]);
    assert_eq!(findings[0].tool_id, "tflint");
    assert_eq!(findings[0].rule_id, "terraform_typed_variables");
}

#[test]
fn tflint_is_check_only() {
    let backend = backend_for("tflint", plain_tool(), tflint_fake);
    assert_eq!(
        backend
            .apply_fix("tflint", "a/main.tf", "bad\n", "lint")
            .expect("check-only"),
        "bad\n"
    );
}

fn tflint_plugin_failure(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: br#"{"issues":[],"errors":[{"message":"Failed to initialize plugins; Plugin \"aws\" not found. Did you run \"tflint --init\"?","severity":"error"}]}"#.to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn tflint_plugin_failure_is_an_error_not_a_clean_run() {
    let backend = backend_for(
        "tflint",
        bound_tool("cfg/.tflint.hcl", b""),
        tflint_plugin_failure,
    );
    let err = backend
        .diagnose("tflint", "lint", &single("a/main.tf", "ok\n"))
        .expect_err("never clean");
    assert!(err.to_string().contains("tflint --init"), "{err}");
}

fn tflint_crash(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(2),
        stdout: Vec::new(),
        stderr: b"ruleset plugin crashed\n".to_vec(),
    })
}

#[test]
fn a_tflint_failure_carries_its_own_stderr() {
    let backend = backend_for("tflint", bound_tool("cfg/.tflint.hcl", b""), tflint_crash);
    *backend.last_stderr.borrow_mut() = b"stderr of an earlier tool\n".to_vec();
    let err = backend
        .diagnose("tflint", "lint", &single("a/main.tf", "ok\n"))
        .expect_err("a crash is an error");
    let located = backend.located(err).to_string();
    assert!(located.contains("ruleset plugin crashed"), "{located}");
    assert!(!located.contains("earlier tool"), "{located}");
}

fn latexindent_tool(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic_scratch_home(env);
    for name in ["HOME", "USERPROFILE"] {
        let home = env
            .iter()
            .find(|entry| {
                let key = &entry.0;
                key == name
            })
            .map(|entry| {
                let value = &entry.1;
                PathBuf::from(value)
            })
            .ok_or_else(|| io::Error::other(format!("{name} names the scratch home")))?;
        fake_check(home.is_dir(), &format!("{name} {home:?} exists"))?;
    }
    let write = argv.iter().any(|arg| arg == "-w");
    fake_check(
        write || argv.iter().any(|arg| arg == "-k"),
        "latexindent must write or keep backups",
    )?;
    let flag = |prefix: &str| {
        argv.iter()
            .find_map(|arg| arg.to_str()?.strip_prefix(prefix).map(PathBuf::from))
    };
    let log = flag("-g=").ok_or_else(|| io::Error::other("latexindent log has no file"))?;
    let cruft =
        flag("-c=").ok_or_else(|| io::Error::other("latexindent backups have no directory"))?;
    fake_check(
        log.starts_with(cwd),
        &format!("log {log:?} stays in the scratch tree"),
    )?;
    fake_check(
        cruft.starts_with(cwd),
        &format!("cruft {cruft:?} stays in the scratch tree"),
    )?;
    fake_check(cruft.is_dir(), "the cruft directory exists")?;
    fake_check(
        argv.iter().all(|arg| arg != "-l"),
        "a bare -l would auto-load settings from the source directory",
    )?;
    let path = Path::new(
        argv.last()
            .ok_or_else(|| io::Error::other("latexindent got no file argument"))?,
    );
    let body = std::fs::read_to_string(path)?;
    let formatted = body.replace("\n\\item", "\n\t\\item");
    let mut code = 0;
    let mut stdout = String::new();
    if write {
        std::fs::write(path, &formatted)?;
    } else if formatted != body {
        stdout = formatted;
        code = 1;
    } else {
        stdout = body;
    }
    Ok(ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}

fn latexindent_with_config(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(
        argv.iter()
            .any(|arg| arg.to_str().is_some_and(|arg| arg.starts_with("-l="))),
        "a bound config is passed as -l=<file>",
    )?;
    latexindent_tool(argv, cwd, env)
}

fn latexindent_unknown_exit(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(7),
        stdout: LATEX_CLEAN.as_bytes().to_vec(),
        stderr: Vec::new(),
    })
}

fn latexindent_fatal(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(3),
        stdout: b"FATAL: I couldn't find a.tex, are you sure it exists?\n".to_vec(),
        stderr: Vec::new(),
    })
}

fn latexindent_junk_stderr(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: LATEX_CLEAN.as_bytes().to_vec(),
        stderr: b"Can't locate YAML/Tiny.pm\n".to_vec(),
    })
}

#[test]
fn latexindent_check_reports_dirty_files_by_workspace_path() {
    let backend = backend_for("latexindent", plain_tool(), latexindent_tool);
    let mut files = single("docs/a.tex", LATEX_DIRTY);
    let _unused_36 = files.insert("docs/b.tex".to_owned(), LATEX_CLEAN.to_owned());
    let findings = backend
        .diagnose("latexindent", "format", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "latexindent");
    assert_eq!(findings[0].path, "docs/a.tex");
    assert_eq!(
        backend
            .diagnose("latexindent", "format", &single("docs/b.tex", LATEX_CLEAN))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn latexindent_apply_rewrites_the_owned_file_and_the_recheck_is_clean() {
    let backend = backend_for("latexindent", plain_tool(), latexindent_tool);
    let fixed = backend
        .apply_fix("latexindent", "docs/a.tex", LATEX_DIRTY, "format")
        .expect("fixed");
    assert_eq!(fixed, LATEX_CLEAN);
    assert_eq!(
        backend
            .diagnose("latexindent", "format", &single("docs/a.tex", &fixed))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn latexindent_passes_the_bound_config_and_keeps_log_and_backups_in_scratch() {
    let tool = RealTool {
        config_rel: Some("cfg/localSettings.yaml".to_owned()),
        ..plain_tool()
    };
    let backend = backend_for("latexindent", tool, latexindent_with_config);
    let mut files = single("docs/a.tex", LATEX_DIRTY);
    let _unused_37 = files.insert(
        "cfg/localSettings.yaml".to_owned(),
        "defaultIndent: \"  \"\n".to_owned(),
    );
    let findings = backend
        .diagnose("latexindent", "format", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
}

#[test]
fn latexindent_unknown_exit_fatal_and_stderr_are_never_clean() {
    let spawns: [Spawn; 3] = [
        latexindent_unknown_exit,
        latexindent_fatal,
        latexindent_junk_stderr,
    ];
    for tool in spawns {
        let backend = backend_for("latexindent", plain_tool(), tool);
        let _unused_38 = backend
            .diagnose("latexindent", "format", &single("a.tex", LATEX_CLEAN))
            .expect_err("malformed output is never clean");
    }
}

fn chktex_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    // TEXMFCNF names the web2c dir of the TeX Live tree the binary sits in.
    let texmfcnf: Vec<PathBuf> = env
        .iter()
        .filter(|entry| {
            let key = &entry.0;
            key == "TEXMFCNF"
        })
        .map(|entry| {
            let value = &entry.1;
            PathBuf::from(value)
        })
        .collect();
    let binary = Path::new(
        argv.first()
            .ok_or_else(|| io::Error::other("chktex got no binary"))?,
    );
    let root = binary
        .ancestors()
        .nth(3)
        .ok_or_else(|| io::Error::other("chktex binary is not in a TeX Live tree"))?;
    fake_check(
        texmfcnf == [root.join("texmf-dist").join("web2c")],
        "chktex TEXMFCNF points outside the TeX Live tree",
    )?;
    let flag = |name: &str| argv.iter().position(|arg| arg == name);
    fake_check(
        flag("-q").is_some() && flag("-I0").is_some(),
        "chktex must run quietly with -I0",
    )?;
    let format_at = flag("-f").ok_or_else(|| io::Error::other("chktex got no -f flag"))?;
    fake_check(
        argv[format_at + 1] == OsString::from(commands::CHKTEX_FORMAT),
        "chktex format argument is wrong",
    )?;
    let file = PathBuf::from(
        argv.last()
            .ok_or_else(|| io::Error::other("chktex got no file"))?,
    );
    let dirty = std::fs::read_to_string(&file)?.contains("\\ref");
    if !dirty {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(2),
        stdout: format!("{}{CHKTEX_WARNING}", file.display()).into_bytes(),
        stderr: Vec::new(),
    })
}

fn chktex_error_exit(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(3),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn chktex_unknown_exit(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(7),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn chktex_junk_output(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"not a diagnostic\n".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn chktex_reports_findings_by_workspace_path_per_file() {
    let backend = backend_for("chktex", plain_tool(), chktex_tool);
    let mut files = single("docs/a.tex", CHKTEX_DIRTY);
    let _unused_39 = files.insert("docs/b.tex".to_owned(), LATEX_CLEAN.to_owned());
    let findings = backend
        .diagnose("chktex", "lint", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "chktex");
    assert_eq!(findings[0].path, "docs/a.tex");
}

#[test]
fn chktex_clean_file_has_no_findings() {
    let backend = backend_for("chktex", plain_tool(), chktex_tool);
    assert_eq!(
        backend
            .diagnose("chktex", "lint", &single("docs/b.tex", LATEX_CLEAN))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn chktex_error_exit_unknown_exit_and_junk_are_never_clean() {
    let spawns: [Spawn; 3] = [chktex_error_exit, chktex_unknown_exit, chktex_junk_output];
    for tool in spawns {
        let backend = backend_for("chktex", plain_tool(), tool);
        let _unused_40 = backend
            .diagnose("chktex", "lint", &single("a.tex", LATEX_CLEAN))
            .expect_err("never clean");
    }
}

fn detekt_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let value = |flag: &str| {
        argv.windows(2)
            .find(|pair| pair[0] == flag)
            .map(|pair| pair[1].to_string_lossy().into_owned())
            .ok_or_else(|| io::Error::other(format!("detekt passes {flag}")))
    };
    let config = value("--config")?;
    fake_check(
        Path::new(&config).ends_with("cfg/detekt.yml"),
        &format!("detekt reads the bound config, got {config:?}"),
    )?;
    fake_check(Path::new(&config).is_file(), "bound config is materialized")?;
    let report = value("--report")?;
    let report = report
        .strip_prefix("xml:")
        .ok_or_else(|| io::Error::other("detekt report has no xml: prefix"))?;
    let input = value("--input")?;
    let unused = std::fs::read_to_string(&input)?.contains("private fun unused");
    let body = if unused {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n<file name=\"{input}\">\n\t<error line=\"2\" column=\"13\" severity=\"info\" message=\"Private function `unused` is unused.\" source=\"detekt.UnusedPrivateMember\" />\n</file>\n</checkstyle>\n"
        )
    } else {
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n</checkstyle>\n"
            .to_owned()
    };
    std::fs::write(report, body)?;
    Ok(ChildOutput {
        code: Some(if unused { 2 } else { 0 }),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
fn detekt_reports_an_unused_private_function_as_warning() {
    let backend = backend_for("detekt", bound_tool("cfg/detekt.yml", b""), detekt_fake);
    let findings = backend
        .diagnose(
            "detekt",
            "lint",
            &single("src/A.kt", "package a\nprivate fun unused() {}\n"),
        )
        .expect("detekt diagnose");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "UnusedPrivateMember");
    assert_eq!(
        findings[0].severity,
        quality_result::proto::Severity::Warning as i32
    );
    let clean = backend
        .diagnose("detekt", "lint", &single("src/A.kt", "package a\n"))
        .expect("detekt clean");
    assert_eq!(clean, []);
}

fn credo_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let [_, flag, config_arg, ..] = argv else {
        return Err(io::Error::other("credo got too few arguments"));
    };
    fake_check(
        *flag == OsString::from("--config-file"),
        "credo must pass --config-file first",
    )?;
    let config = PathBuf::from(config_arg);
    fake_check(
        config.ends_with("cfg/.credo.exs"),
        &format!("credo reads the bound config, got {config:?}"),
    )?;
    let file = last_file(argv);
    fake_check(
        !Path::new(&file).is_absolute(),
        "credo gets cwd-relative paths",
    )?;
    let text = std::fs::read_to_string(cwd.join(&file))?;
    let (issues, invalid) = if text.contains("broken") {
        (
            String::new(),
            format!(
                r#"{{"path":"{file}","line":2,"column":8,"message":"missing terminator: )"}}"#,
                file = json_escape(&file)
            ),
        )
    } else if text.contains("IO.inspect") {
        (
            format!(
                r#"{{"category":"warning","check":"Credo.Check.Warning.IoInspect","column":3,"filename":"{file}","line_no":2,"message":"There should be no calls to `IO.inspect/1`."}}"#,
                file = json_escape(&file)
            ),
            String::new(),
        )
    } else {
        (String::new(), String::new())
    };
    let code = i32::from(!issues.is_empty() || !invalid.is_empty());
    Ok(ChildOutput {
        code: Some(code),
        stdout: format!(r#"{{"issues":[{issues}]}}"#).into_bytes(),
        stderr: format!("dx-credo: {{\"invalid\":[{invalid}]}}\n").into_bytes(),
    })
}

#[test]
fn credo_reports_findings_as_warnings_with_the_bound_config() {
    let backend = backend_for("credo", bound_tool("cfg/.credo.exs", b""), credo_fake);
    let findings = backend
        .diagnose("credo", "lint", &single("lib/a.ex", "x\nIO.inspect(1)\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "lib/a.ex");
    assert_eq!(findings[0].rule_id, "credo/Warning.IoInspect");
    let clean = backend
        .diagnose("credo", "lint", &single("lib/a.ex", "ok\n"))
        .expect("clean");
    assert_eq!(clean, []);
}

#[test]
fn credo_reports_a_file_it_could_not_parse() {
    let backend = backend_for("credo", bound_tool("cfg/.credo.exs", b""), credo_fake);
    let findings = backend
        .diagnose("credo", "lint", &single("lib/a.ex", "x\nbroken (\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "credo/syntax");
    assert_eq!(findings[0].message, "missing terminator: )");
}

#[test]
fn credo_lint_apply_leaves_bytes_unchanged() {
    let backend = backend_for("credo", plain_tool(), credo_fake);
    assert_eq!(
        backend
            .apply_fix("credo", "lib/a.ex", "IO.inspect(1)\n", "lint")
            .expect("check-only"),
        "IO.inspect(1)\n"
    );
}

fn outputs_backend() -> RealBackend {
    backend_for("notebook_outputs", plain_tool(), notebook_outputs_behavior)
}

fn outputs_stripped() -> String {
    NOTEBOOK_DIRTY
        .replace("\"execution_count\": 7", "\"execution_count\": null")
        .replace(
            "[{\"name\": \"stdout\", \"output_type\": \"stream\", \"text\": [\"hi\\n\"]}]",
            "[]",
        )
}

#[test]
fn notebook_outputs_findings_name_the_cell_and_never_write() {
    let backend = outputs_backend();
    let before = single("n.ipynb", NOTEBOOK_DIRTY);
    let findings = backend
        .diagnose("notebook_outputs", "lint", &before)
        .expect("diagnosed");
    assert_eq!(findings.len(), 2);
    assert!(
        findings
            .iter()
            .all(|item| item.message.starts_with("cell 2: "))
    );
    let rules: Vec<&str> = findings.iter().map(|item| item.rule_id.as_str()).collect();
    assert_eq!(rules, ["execution-count", "cell-outputs"]);
    assert_eq!(before["n.ipynb"], NOTEBOOK_DIRTY, "check mode never writes");
}

#[test]
fn notebook_outputs_fix_strips_only_outputs_and_counts() {
    let backend = outputs_backend();
    let fixed = backend
        .apply_fix("notebook_outputs", "n.ipynb", NOTEBOOK_DIRTY, "lint")
        .expect("fixed");
    assert_eq!(fixed, outputs_stripped());
    assert_eq!(
        backend
            .diagnose("notebook_outputs", "lint", &single("n.ipynb", &fixed))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn ruff_fix_then_notebook_outputs_fix_keeps_both_edits() {
    let after_ruff = notebook_backend()
        .apply_fix("ruff", "n.ipynb", NOTEBOOK_DIRTY, "lint")
        .expect("ruff fixed");
    let both = outputs_backend()
        .apply_fix("notebook_outputs", "n.ipynb", &after_ruff, "lint")
        .expect("outputs fixed");
    assert!(!both.contains("import os"));
    assert!(both.contains("\"execution_count\": null"));
    assert!(!both.contains("\"stdout\""));
}

#[test]
fn notebook_outputs_rewrite_that_touches_more_is_refused() {
    let backend = backend_for(
        "notebook_outputs",
        plain_tool(),
        notebook_outputs_tampering_behavior,
    );
    let err = backend
        .apply_fix("notebook_outputs", "n.ipynb", NOTEBOOK_DIRTY, "lint")
        .expect_err("refused");
    assert!(err.to_string().contains("n.ipynb"), "{err}");
}

#[test]
fn notebook_outputs_failures_never_report_clean() {
    let notebook = single("n.ipynb", NOTEBOOK_DIRTY);
    let behaviors: [Spawn; 3] = [
        notebook_outputs_malformed_behavior,
        notebook_outputs_crash_behavior,
        notebook_outputs_missing_behavior,
    ];
    for behavior in behaviors {
        let backend = backend_for("notebook_outputs", plain_tool(), behavior);
        let _unused_41 = backend
            .diagnose("notebook_outputs", "lint", &notebook)
            .expect_err("a broken tool is an error");
    }
    let err = outputs_backend()
        .diagnose("notebook_outputs", "lint", &single("n.ipynb", "{ not json"))
        .expect_err("invalid JSON");
    assert!(err.to_string().contains("n.ipynb"), "{err}");
    let r_notebook = NOTEBOOK_DIRTY.replace(
        "{\"language_info\": {\"name\": \"python\"}}",
        "{\"kernelspec\": {\"language\": \"R\"}}",
    );
    let found = outputs_backend()
        .diagnose("notebook_outputs", "lint", &single("n.ipynb", &r_notebook))
        .expect("any kernel language is accepted");
    assert_eq!(found.len(), 2);
}

#[test]
fn notebook_outputs_settles_only_the_exact_strip() {
    let ok = RealBackend::settle(
        "notebook_outputs",
        "n.ipynb",
        NOTEBOOK_DIRTY,
        outputs_stripped(),
    )
    .expect("exact strip");
    assert_eq!(ok, outputs_stripped());
    let _unused_42 = RealBackend::settle(
        "notebook_outputs",
        "n.ipynb",
        NOTEBOOK_DIRTY,
        NOTEBOOK_DIRTY.replace("# Title", "# Other"),
    )
    .expect_err("any other rewrite is refused");
}

fn dialyzer_listed_beams(text: &[String]) -> Vec<String> {
    assert!(!text.iter().any(|arg| arg == "--"), "{text:?}");
    let flag = text
        .iter()
        .position(|arg| arg == "--input_list_file")
        .expect("input list flag");
    assert_eq!(flag + 2, text.len(), "{text:?}");
    std::fs::read_to_string(&text[flag + 1])
        .expect("input list written before the spawn")
        .lines()
        .map(str::to_owned)
        .collect()
}

fn dialyzer_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let plts = text
        .iter()
        .position(|arg| arg == "--plts")
        .ok_or_else(|| io::Error::other("dialyzer got no --plts flag"))?;
    fake_check(
        text[plts + 1].ends_with("dx-dialyzer/plt/000-core.plt"),
        &format!("{text:?}"),
    )?;
    fake_check(
        text[plts + 2].ends_with("dx-dialyzer/plt/001-ext.plt"),
        &format!("{text:?}"),
    )?;
    fake_check(
        text[plts + 3] == "--no_check_plt",
        "dialyzer must skip the PLT check",
    )?;
    let beams = dialyzer_listed_beams(&text);
    let [owned, aux] = beams.as_slice() else {
        return Err(io::Error::other(format!("{beams:?}")));
    };
    fake_check(
        owned.contains("dx-dialyzer/owned/") && owned.ends_with("/a.beam"),
        "dialyzer owned beam is listed",
    )?;
    fake_check(
        aux.contains("dx-dialyzer/aux/") && aux.ends_with("/dep.beam"),
        "dialyzer aux beam is listed",
    )?;
    Ok(ChildOutput {
        code: Some(2),
        stdout: b"  Proceeding with analysis...\na.erl:3:2: Function f/0 has no local return\ndep.erl:9:1: Function x/0 has no local return\nUnknown functions:\n  foo:bar/1 (a.erl:5:5)\n".to_vec(),
        stderr: Vec::new(),
    })
}

fn dialyzer_tool() -> RealTool {
    RealTool {
        tool_files: vec![
            ("dx-dialyzer/plt/001-ext.plt".to_owned(), b"e".to_vec()),
            ("dx-dialyzer/plt/000-core.plt".to_owned(), b"c".to_vec()),
            ("dx-dialyzer/aux/0/dep.beam".to_owned(), b"d".to_vec()),
            ("dx-dialyzer/owned/0/a.beam".to_owned(), b"a".to_vec()),
        ],
        ..plain_tool()
    }
}

#[test]
fn dialyzer_orders_plts_keeps_owned_findings_and_maps_basenames() {
    let backend = backend_for("dialyzer", dialyzer_tool(), dialyzer_report);
    let findings = backend
        .diagnose(
            "dialyzer",
            "typecheck",
            &single("lib/src/a.erl", DIALYZER_SRC),
        )
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(
        seen,
        vec![
            ("lib/src/a.erl", "no_return"),
            ("lib/src/a.erl", "unknown_function")
        ]
    );
}

fn dialyzer_many_aux_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        dialyzer_listed_beams(&text).len() == 602,
        "dialyzer must list 602 beams",
    )?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"  Proceeding with analysis... done in 0m0.1s\ndone (passed successfully)\n"
            .to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn dialyzer_many_aux_beams_fit_one_windows_spawn() {
    let mut tool = dialyzer_tool();
    tool.tool_files.extend((0_usize..600).map(|n| {
        (
            format!("dx-dialyzer/aux/{n}/{}{n:04}.beam", "m".repeat(55)),
            b"d".to_vec(),
        )
    }));
    let backend = backend_for("dialyzer", tool, dialyzer_many_aux_report);
    let findings = backend
        .diagnose(
            "dialyzer",
            "typecheck",
            &single("lib/src/a.erl", DIALYZER_SRC),
        )
        .expect("one spawn analyses every aux beam");
    assert!(findings.is_empty(), "{findings:?}");
}

#[test]
fn dialyzer_shared_basenames_resolve_to_the_first_sorted_path() {
    let backend = backend_for("dialyzer", dialyzer_tool(), dialyzer_report);
    let mut files = single("z/src/a.erl", DIALYZER_SRC);
    let _unused_43 = files.insert("b/src/a.erl".to_owned(), DIALYZER_SRC.to_owned());
    let findings = backend
        .diagnose("dialyzer", "typecheck", &files)
        .expect("diagnosed");
    assert!(
        findings.iter().all(|item| item.path == "b/src/a.erl"),
        "{findings:?}"
    );
}

fn dialyzer_elixir_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let pa = text
        .iter()
        .position(|arg| arg == "-pa")
        .ok_or_else(|| io::Error::other("dialyzer got no code path flag"))?;
    fake_check(
        text[pa + 1].ends_with("dx-dialyzer/pa"),
        &format!("{text:?}"),
    )?;
    fake_check(
        text.iter().any(|arg| arg == "--fullpath"),
        &format!("{text:?}"),
    )?;
    let beams = dialyzer_listed_beams(&text);
    fake_check(beams.len() == 2, &format!("{beams:?}"))?;
    fake_check(
        beams.iter().all(|item| has_extension(item, "beam")),
        &format!("only beams are analysed: {beams:?}"),
    )?;
    Ok(ChildOutput {
        code: Some(2),
        stdout: b"  Proceeding with analysis...\n/sandbox/pkg/lib/b/w.ex:3:2: Function f/0 has no local return\npkg/lib/a/w.ex:4:1: Function g/0 has no local return\n".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn dialyzer_stages_owned_directories_and_reports_each_source_path() {
    let tool = RealTool {
        tool_files: vec![
            ("dx-dialyzer/plt/000-core.plt".to_owned(), b"c".to_vec()),
            ("dx-dialyzer/pa/elixir_erl.beam".to_owned(), b"p".to_vec()),
            (
                "dx-dialyzer/owned/0/ebin/Elixir.A.beam".to_owned(),
                b"a".to_vec(),
            ),
            ("dx-dialyzer/owned/0/ebin/a.app".to_owned(), b"app".to_vec()),
            (
                "dx-dialyzer/owned/0/ebin/Elixir.B.beam".to_owned(),
                b"b".to_vec(),
            ),
        ],
        ..plain_tool()
    };
    let backend = backend_for("dialyzer", tool, dialyzer_elixir_report);
    let mut files = single(
        "pkg/lib/a/w.ex",
        "defmodule A do\n\n\n  def g, do: 1\nend\n",
    );
    let _unused_44 = files.insert(
        "pkg/lib/b/w.ex".to_owned(),
        "defmodule B do\n\n  def f, do: 1\nend\n".to_owned(),
    );
    let findings = backend
        .diagnose("dialyzer", "typecheck", &files)
        .expect("diagnosed");
    let seen: Vec<&str> = findings.iter().map(|item| item.path.as_str()).collect();
    assert_eq!(seen, vec!["pkg/lib/a/w.ex", "pkg/lib/b/w.ex"]);
}

#[test]
fn dialyzer_skips_an_app_without_beams() {
    let tool = RealTool {
        tool_files: vec![
            ("dx-dialyzer/plt/000-core.plt".to_owned(), b"c".to_vec()),
            ("dx-dialyzer/owned/0/ebin/a.app".to_owned(), b"app".to_vec()),
        ],
        ..plain_tool()
    };
    let backend = backend_for("dialyzer", tool, |_, _, _| {
        panic!("dialyzer must not run without beams")
    });
    let findings = backend
        .diagnose("dialyzer", "typecheck", &single("lib/a.ex", "x\n"))
        .expect("skipped");
    assert_eq!(findings, []);
}

#[test]
fn dialyzer_is_check_only() {
    let backend = backend_for("dialyzer", dialyzer_tool(), dialyzer_report);
    assert_eq!(
        backend
            .apply_fix("dialyzer", "lib/src/a.erl", DIALYZER_SRC, "typecheck")
            .expect("check-only"),
        DIALYZER_SRC
    );
}

fn phpcs_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        text.contains(&"--standard=PSR12".to_owned()),
        &format!("{text:?}"),
    )?;
    let sep = text
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("argv has no -- separator"))?;
    let paths = &text[sep + 1..];
    let [path] = paths else {
        return Err(io::Error::other(format!("{paths:?}")));
    };
    let clean = path.ends_with("clean.php");
    let body = if clean {
        r#"{"totals":{"errors":0,"warnings":0,"fixable":0},"files":{}}"#.to_owned()
    } else {
        format!(
            r#"{{"totals":{{"errors":1,"warnings":0,"fixable":1}},"files":{{"{0}":{{"errors":1,"warnings":0,"messages":[{{"message":"Header blocks must be separated by a single blank line","source":"PSR12.Files.FileHeader.SpacingAfterTagBlock","severity":5,"fixable":true,"type":"ERROR","line":2,"column":1}}]}}}}}}"#,
            json_escape(path)
        )
    };
    Ok(ChildOutput {
        code: Some(i32::from(!clean)),
        stdout: body.into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn phpcs_passes_the_default_standard_and_maps_paths_back() {
    let backend = backend_for("phpcs", plain_tool(), phpcs_report);
    let findings = backend
        .diagnose("phpcs", "lint", &single("lib/bad.php", "<?php\n$x = 1;\n"))
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(
        seen,
        vec![(
            "lib/bad.php",
            "phpcs/PSR12.Files.FileHeader.SpacingAfterTagBlock"
        )]
    );
    assert_eq!(
        backend
            .diagnose("phpcs", "lint", &single("lib/clean.php", "<?php\n"))
            .expect("clean"),
        []
    );
}

#[test]
fn phpcs_is_check_only() {
    let backend = backend_for("phpcs", plain_tool(), phpcs_report);
    assert_eq!(
        backend
            .apply_fix("phpcs", "lib/a.php", "<?php\n", "lint")
            .expect("check-only"),
        "<?php\n"
    );
}

fn luals_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let flag = |name: &str| {
        text.iter()
            .find_map(|arg| arg.strip_prefix(name))
            .map(str::to_owned)
            .ok_or_else(|| io::Error::other(format!("luals got no {name} flag")))
    };
    let root = flag("--check=")?;
    let luarc = std::fs::read_to_string(flag("--configpath=")?)?;
    fake_check(luarc.contains("dx-luals/mod"), &luarc)?;
    fake_check(luarc.contains("\"Lua 5.4\""), &luarc)?;
    fake_check(
        flag("--logpath=")?.contains(".dx-luals"),
        "luals logs outside dx-luals",
    )?;
    fake_check(
        flag("--metapath=")?.contains(".dx-luals"),
        "luals meta path is outside dx-luals",
    )?;
    let body = format!(
        r#"{{"file://{root}/lib/bad.lua":[{{"code":"param-type-mismatch","message":"Cannot assign","range":{{"start":{{"line":2,"character":4}}}},"severity":2}}],"file://{root}/dx-luals/mod/dep.lua":[{{"code":"x","message":"dep","range":{{"start":{{"line":0,"character":0}}}},"severity":2}}]}}"#,
        root = json_escape(&root)
    );
    std::fs::write(flag("--check_out_path=")?, body)?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn luals_tool() -> RealTool {
    RealTool {
        config_rel: Some("cfg/luarc.json".to_owned()),
        tool_files: vec![
            ("cfg/luarc.json".to_owned(), b"{}".to_vec()),
            ("dx-luals/mod/dep.lua".to_owned(), b"return {}\n".to_vec()),
        ],
        ..plain_tool()
    }
}

#[test]
fn luals_writes_its_config_keeps_owned_findings_and_maps_paths_back() {
    let backend = backend_for("luals", luals_tool(), luals_report);
    let findings = backend
        .diagnose(
            "luals",
            "typecheck",
            &single("lib/bad.lua", "local x = 1\nlocal y = 2\nf('a')\n"),
        )
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(seen, vec![("lib/bad.lua", "luals/param-type-mismatch")]);
}

#[test]
fn luals_without_a_report_fails_the_run() {
    fn crash(
        _argv: &[OsString],
        _cwd: &Path,
        _env: &[(OsString, OsString)],
    ) -> io::Result<ChildOutput> {
        Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: b"boom".to_vec(),
        })
    }
    let backend = backend_for("luals", luals_tool(), crash);
    let _unused_45 = backend
        .diagnose("luals", "typecheck", &single("lib/a.lua", "return 1\n"))
        .unwrap_err();
}

#[test]
fn luals_is_check_only() {
    let backend = backend_for("luals", luals_tool(), luals_report);
    assert_eq!(
        backend
            .apply_fix("luals", "lib/a.lua", "return 1\n", "typecheck")
            .expect("check-only"),
        "return 1\n"
    );
}

fn jet_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let after = |name: &str| -> io::Result<String> {
        let at = text
            .iter()
            .position(|item| item == name)
            .ok_or_else(|| io::Error::other(format!("jet got no {name} flag")))?;
        Ok(text[at + 1].clone())
    };
    let root = after("--scratch")?;
    let config = std::fs::read_to_string(after("--config")?)?;
    fake_check(config.contains("roots"), &config)?;
    fake_check(
        after("--report")?.contains(".dx-jet"),
        "jet report lands in .dx-jet",
    )?;
    let body = format!(
        concat!(
            r#"{{"v":1,"kind":"UndefVarError","message":"x is not defined","frames":[{{"file":"{0}","line":3}}]}}"#,
            "\n",
            r#"{{"v":1,"kind":"MethodError","message":"dep","frames":[{{"file":"{1}","line":1}}]}}"#,
            "\n"
        ),
        json_escape(
            &Path::new(&root)
                .join("lib")
                .join("bad.jl")
                .to_string_lossy()
        ),
        json_escape(
            &Path::new(&root)
                .join("dx-jet")
                .join("rf")
                .join("_main")
                .join("dep.jl")
                .to_string_lossy()
        )
    );
    std::fs::write(after("--report")?, body)?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn jet_tool() -> RealTool {
    RealTool {
        tool_files: vec![
            (
                "dx-jet/config.toml".to_owned(),
                b"includes = []\nroots = [\"lib/bad.jl\"]\n".to_vec(),
            ),
            ("dx-jet/rf/_main/dep.jl".to_owned(), b"x = 1\n".to_vec()),
        ],
        ..plain_tool()
    }
}

#[test]
fn jet_keeps_owned_findings_and_maps_paths_back() {
    let backend = backend_for("jet", jet_tool(), jet_report);
    let findings = backend
        .diagnose("jet", "typecheck", &single("lib/bad.jl", "f() = x\n\n\n"))
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(seen, vec![("lib/bad.jl", "jet/UndefVarError")]);
}

#[test]
fn jet_without_a_report_fails_the_run() {
    fn crash(
        _argv: &[OsString],
        _cwd: &Path,
        _env: &[(OsString, OsString)],
    ) -> io::Result<ChildOutput> {
        Ok(ChildOutput {
            code: Some(2),
            stdout: Vec::new(),
            stderr: b"boom".to_vec(),
        })
    }
    let backend = backend_for("jet", jet_tool(), crash);
    let _unused_46 = backend
        .diagnose("jet", "typecheck", &single("lib/a.jl", "x = 1\n"))
        .expect_err("diagnosis is an error");
}

#[test]
fn jet_is_check_only() {
    let backend = backend_for("jet", jet_tool(), jet_report);
    assert_eq!(
        backend
            .apply_fix("jet", "lib/a.jl", "x = 1\n", "typecheck")
            .expect("check-only"),
        "x = 1\n"
    );
}

fn sorbet_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        text.contains(&"--no-config".to_owned()),
        &format!("{text:?}"),
    )?;
    fake_check(
        !text.iter().any(|arg| arg.contains("cache-dir")),
        &format!("{text:?}"),
    )?;
    let separator = text
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("sorbet argv has no -- separator"))?;
    let paths = &text[separator + 1..];
    let owned = paths
        .iter()
        .find(|path| path.replace('\\', "/").ends_with("lib/bad.rb"))
        .ok_or_else(|| io::Error::other("sorbet got no owned source"))?;
    let dep = paths
        .iter()
        .find(|path| {
            let path = path.replace('\\', "/");
            path.contains("dx-sorbet/dep/") && path.ends_with("dep.rb")
        })
        .ok_or_else(|| io::Error::other("sorbet got no staged dependency"))?;
    let body = format!(
        "{owned}:3: Method `g` does not exist on `A` https://srb.help/7003\n     3 |A.new.g\n\n{dep}:1: dep https://srb.help/5002\n     1 |x\n\nErrors: 2\n"
    );
    Ok(ChildOutput {
        code: Some(100),
        stdout: Vec::new(),
        stderr: body.into_bytes(),
    })
}

fn sorbet_tool() -> RealTool {
    RealTool {
        tool_files: vec![("dx-sorbet/dep/lib/dep.rb".to_owned(), b"X = 1\n".to_vec())],
        ..plain_tool()
    }
}

#[test]
fn sorbet_checks_dependencies_too_but_keeps_only_owned_findings() {
    let backend = backend_for("sorbet", sorbet_tool(), sorbet_report);
    let findings = backend
        .diagnose(
            "sorbet",
            "typecheck",
            &single("lib/bad.rb", "# typed: true\nA.new\nA.new.g\n"),
        )
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(seen, vec![("lib/bad.rb", "sorbet/7003")]);
}

#[test]
fn sorbet_with_unparsable_output_fails_the_run() {
    fn crash(
        _argv: &[OsString],
        _cwd: &Path,
        _env: &[(OsString, OsString)],
    ) -> io::Result<ChildOutput> {
        Ok(ChildOutput {
            code: Some(100),
            stdout: Vec::new(),
            stderr: b"boom".to_vec(),
        })
    }
    let backend = backend_for("sorbet", sorbet_tool(), crash);
    let _unused_47 = backend
        .diagnose("sorbet", "typecheck", &single("lib/a.rb", "puts 1\n"))
        .expect_err("diagnosis is an error");
}

#[test]
fn sorbet_is_check_only() {
    let backend = backend_for("sorbet", sorbet_tool(), sorbet_report);
    assert_eq!(
        backend
            .apply_fix("sorbet", "lib/a.rb", "puts 1\n", "typecheck")
            .expect("check-only"),
        "puts 1\n"
    );
}

fn phpstan_report(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let config = text
        .iter()
        .position(|arg| arg == "-c")
        .ok_or_else(|| io::Error::other("phpstan got no -c flag"))?;
    let neon = std::fs::read_to_string(&text[config + 1])?;
    for needle in [
        "maximumNumberOfProcesses: 1",
        "tmpDir",
        "dx-phpstan/scan",
        "dx-phpstan/pkg",
        "level: 5",
    ] {
        fake_check(
            neon.contains(needle),
            &format!("missing {needle} in {neon}"),
        )?;
    }
    let sep = text
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("argv has no -- separator"))?;
    let paths = &text[sep + 1..];
    let [path] = paths else {
        return Err(io::Error::other(format!("{paths:?}")));
    };
    let clean = path.ends_with("clean.php");
    let body = if clean {
        r#"{"totals":{"errors":0,"file_errors":0},"files":[],"errors":[]}"#.to_owned()
    } else {
        format!(
            r#"{{"totals":{{"errors":0,"file_errors":2}},"files":{{"{0}":{{"errors":1,"messages":[{{"message":"Method f() should return int.","line":3,"ignorable":true,"identifier":"return.type"}}]}},"/elsewhere/dep.php":{{"errors":1,"messages":[{{"message":"x","line":1,"ignorable":true}}]}}}},"errors":[]}}"#,
            json_escape(path)
        )
    };
    Ok(ChildOutput {
        code: Some(i32::from(!clean)),
        stdout: body.into_bytes(),
        stderr: Vec::new(),
    })
}

fn phpstan_tool() -> RealTool {
    RealTool {
        tool_files: vec![
            (
                "dx-phpstan/scan/lib/Dep.php".to_owned(),
                b"<?php\n".to_vec(),
            ),
            (
                "dx-phpstan/pkg/vendor/x/X.php".to_owned(),
                b"<?php\n".to_vec(),
            ),
        ],
        ..plain_tool()
    }
}

#[test]
fn phpstan_writes_its_config_keeps_owned_findings_and_maps_paths_back() {
    let backend = backend_for("phpstan", phpstan_tool(), phpstan_report);
    let findings = backend
        .diagnose(
            "phpstan",
            "typecheck",
            &single("lib/bad.php", "<?php\nfunction f(): int { return 'a'; }\n"),
        )
        .expect("diagnosed");
    let seen: Vec<(&str, &str)> = findings
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect();
    assert_eq!(seen, vec![("lib/bad.php", "phpstan/return.type")]);
    assert_eq!(
        backend
            .diagnose("phpstan", "typecheck", &single("lib/clean.php", "<?php\n"))
            .expect("clean"),
        []
    );
}

#[test]
fn phpstan_is_check_only() {
    let backend = backend_for("phpstan", phpstan_tool(), phpstan_report);
    assert_eq!(
        backend
            .apply_fix("phpstan", "lib/a.php", "<?php\n", "typecheck")
            .expect("check-only"),
        "<?php\n"
    );
}

fn ansible_clean(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fake_check(argv[1] != "--dx-collections-path", &format!("{argv:?}"))?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: ANSIBLE_CLEAN_SARIF.as_bytes().to_vec(),
        stderr: Vec::new(),
    })
}

fn ansible_expects_external_root(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let [_, flag, roots_arg, ..] = argv else {
        return Err(io::Error::other(format!("{argv:?}")));
    };
    fake_check(*flag == "--dx-collections-path", &format!("{argv:?}"))?;
    let roots: Vec<PathBuf> = std::env::split_paths(roots_arg).collect();
    let [root] = roots.as_slice() else {
        return Err(io::Error::other(format!("{roots:?}")));
    };
    fake_check(root.ends_with("_external/dx_hub"), &format!("{roots:?}"))?;
    fake_check(
        root.join("ansible_collections/dxtest/tiny/MANIFEST.json")
            .is_file(),
        "collection files are staged under the root",
    )?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: ANSIBLE_CLEAN_SARIF.as_bytes().to_vec(),
        stderr: Vec::new(),
    })
}

fn ansible_collection_tool(files: &[&str]) -> RealTool {
    RealTool {
        tool_files: files
            .iter()
            .map(|rel| ((*rel).to_owned(), b"{}".to_vec()))
            .collect(),
        ..plain_tool()
    }
}

#[test]
fn ansible_lint_collection_roots_reach_argv_from_external_repos() {
    let tool = ansible_collection_tool(&[
        "_external/dx_hub/ansible_collections/dxtest/tiny/MANIFEST.json",
        "_external/dx_hub/ansible_collections/dxtest/tiny/plugins/modules/hello.py",
    ]);
    let backend = backend_for("ansible_lint", tool, ansible_expects_external_root);
    let findings = backend
        .diagnose("ansible_lint", "lint", &single("site.yml", "---\n"))
        .expect("diagnosed");
    assert_eq!(findings, []);
}

#[test]
fn ansible_lint_without_collections_gets_no_flag() {
    let backend = backend_for("ansible_lint", plain_tool(), ansible_clean);
    let findings = backend
        .diagnose("ansible_lint", "lint", &single("site.yml", "---\n"))
        .expect("diagnosed");
    assert_eq!(findings, []);
}

#[test]
fn ansible_lint_duplicate_collection_under_two_roots_is_an_error() {
    let tool = ansible_collection_tool(&[
        "_external/a/ansible_collections/dxtest/tiny/MANIFEST.json",
        "_external/b/ansible_collections/dxtest/tiny/MANIFEST.json",
    ]);
    let backend = backend_for("ansible_lint", tool, ansible_clean);
    let err = backend
        .diagnose("ansible_lint", "lint", &single("site.yml", "---\n"))
        .expect_err("duplicate roots must not be clean");
    assert!(err.to_string().contains("dxtest.tiny"), "{err}");
}

/// Stands in for `cue vet`: asserts the argv, the module-root cwd and the sealed environment.
fn cue_vet_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let flags: Vec<String> = argv[1..4]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(flags == ["vet", "-c=false", "-E"], &format!("{flags:?}"))?;
    fake_check(cwd.ends_with("app"), &format!("{cwd:?}"))?;
    let get = |key: &str| {
        env.iter()
            .find(|entry| {
                let known = &entry.0;
                known == key
            })
            .map(|entry| {
                let value = &entry.1;
                PathBuf::from(value)
            })
    };
    let scratch = cwd
        .parent()
        .ok_or_else(|| io::Error::other("cue cwd has no scratch root"))?;
    let cache =
        get("CUE_CACHE_DIR").ok_or_else(|| io::Error::other("CUE_CACHE_DIR is not pinned"))?;
    fake_check(
        cache.starts_with(scratch),
        "CUE_CACHE_DIR is outside scratch",
    )?;
    let config =
        get("CUE_CONFIG_DIR").ok_or_else(|| io::Error::other("CUE_CONFIG_DIR is not pinned"))?;
    fake_check(
        config.starts_with(scratch),
        "CUE_CONFIG_DIR is outside scratch",
    )?;
    for key in ["HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
        fake_check(
            env.iter()
                .all(|entry| !entry.0.to_string_lossy().eq_ignore_ascii_case(key)),
            &format!("{key} never reaches cue"),
        )?;
    }
    let targets: Vec<String> = argv[4..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(
        targets.len() == 1,
        &format!("one package per spawn: {targets:?}"),
    )?;
    fake_check(
        targets[0] == ".:app" || targets[0] == "./lib:lib",
        &format!("vetted by import path with package: {targets:?}"),
    )?;
    let (dir, _) = targets[0]
        .split_once(':')
        .ok_or_else(|| io::Error::other("cue target has no package"))?;
    fake_check(dir == "." || dir.starts_with("./"), &format!("{targets:?}"))?;
    let main = cwd.join(dir).join("main.cue");
    let text = std::fs::read_to_string(&main).unwrap_or_default();
    if text.contains("BAD") {
        return Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: b"name: conflicting values 1 and string:\n    ./main.cue:1:1\n".to_vec(),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

/// Stands in for `pkl eval`: asserts the sealed argv and environment, one module per spawn.
fn pkl_eval_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let words: Vec<String> = argv[1..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(words[0] == "eval", &format!("{words:?}"))?;
    for flag in ["--no-cache", "--no-project", "--root-dir"] {
        fake_check(
            words.iter().any(|arg| arg == flag),
            &format!("{flag} in {words:?}"),
        )?;
    }
    let root_dir = words
        .iter()
        .position(|arg| arg == "--root-dir")
        .ok_or_else(|| io::Error::other("pkl argv has no --root-dir"))?;
    let modules = &words[root_dir + 2..];
    let load_only = words.iter().any(|arg| arg == "-x");
    let module = PathBuf::from(
        words
            .last()
            .ok_or_else(|| io::Error::other("pkl argv has no module"))?,
    );
    fake_check(
        module.is_absolute() && module.extension().is_some_and(|ext| ext == "pkl"),
        "pkl evaluates an absolute .pkl module",
    )?;
    fake_check(
        modules.len() == if load_only { 3 } else { 1 },
        &format!("{words:?}"),
    )?;
    for key in ["HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
        fake_check(
            env.iter()
                .all(|entry| !entry.0.to_string_lossy().eq_ignore_ascii_case(key)),
            &format!("{key} never reaches pkl"),
        )?;
    }
    let text = std::fs::read_to_string(&module).unwrap_or_default();
    if text.contains("abstract module") {
        fake_check(load_only, "abstract modules are only loaded")?;
    }
    let located = |file: &Path| {
        format!(
            "\u{2013}\u{2013} Pkl Error \u{2013}\u{2013}\nBoom.\n\n1 | x\n    ^\nat m#x (file://{}, line 1)\n",
            file.display()
        )
        .into_bytes()
    };
    if text.contains("DEPBAD") {
        let dep = module
            .parent()
            .ok_or_else(|| io::Error::other("pkl module has no parent"))?
            .join("lib/dep.pkl");
        return Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: located(&dep),
        });
    }
    if text.contains("BAD") {
        return Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: located(&module),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"x = 1\n".to_vec(),
        stderr: Vec::new(),
    })
}

fn pkl_modules(main: &str) -> BTreeMap<String, String> {
    let mut files = single("app/main.pkl", main);
    let _unused_48 = files.insert("app/lib/dep.pkl".to_owned(), "y = 1\n".to_owned());
    files
}

#[test]
fn pkl_typecheck_evals_each_module_sealed_and_offline() {
    let backend = backend_for("pkl", plain_tool(), pkl_eval_fake);
    let clean = backend
        .diagnose("pkl", "typecheck", &pkl_modules("x = 1\n"))
        .expect("diagnosed");
    assert!(clean.is_empty(), "{clean:?}");
    let found = backend
        .diagnose("pkl", "typecheck", &pkl_modules("BAD\n"))
        .expect("diagnosed");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path, "app/main.pkl");
}

#[test]
fn pkl_typecheck_only_loads_abstract_modules() {
    let backend = backend_for("pkl", plain_tool(), pkl_eval_fake);
    let clean = backend
        .diagnose(
            "pkl",
            "typecheck",
            &pkl_modules("abstract module m\nname: String\n"),
        )
        .expect("diagnosed");
    assert!(clean.is_empty(), "{clean:?}");
}

#[test]
fn pkl_typecheck_dependency_failure_is_an_execution_error() {
    let backend = backend_for("pkl", plain_tool(), pkl_eval_fake);
    let mut files = pkl_modules("DEPBAD\n");
    let _unused_49 = files.remove("app/lib/dep.pkl");
    let err = backend
        .diagnose("pkl", "typecheck", &files)
        .expect_err("an unlocatable dependency must not be clean");
    assert!(err.to_string().contains("pkl"), "{err}");
}

fn terraform_calls() -> Vec<Vec<String>> {
    TERRAFORM_CALLS.with(|calls| core::mem::take(&mut *calls.borrow_mut()))
}

/// A terraform tool whose module-source preflight is the `dx terraform_preflight` the family supplies.
fn terraform_tool() -> RealTool {
    let mut tool = plain_tool();
    tool.path_tools = vec![PathTool {
        args: vec!["terraform_preflight".to_owned()],
        binary: PathBuf::from("dx"),
        name: "terraform_preflight".to_owned(),
    }];
    tool
}

/// Stands in for `terraform` and for `dx terraform_preflight`: `init -json` and `validate -json`, decided by the module text, and a preflight that finds nothing.
fn terraform_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    if argv.get(1).is_some_and(|arg| arg == "terraform_preflight") {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    let words: Vec<String> = argv[1..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    TERRAFORM_CALLS.with(|calls| calls.borrow_mut().push(words.clone()));
    // Path tools put their directory on PATH; every other pin must still hold.
    let unpathed: Vec<(OsString, OsString)> = env
        .iter()
        .filter(|pair| !pair.0.eq_ignore_ascii_case("PATH"))
        .cloned()
        .collect();
    assert_hermetic(&unpathed);
    let value = |key: &str| {
        env.iter()
            .find(|entry| entry.0 == key)
            .map(|entry| PathBuf::from(&entry.1))
    };
    for key in [
        "TF_DATA_DIR",
        "TF_PLUGIN_CACHE_DIR",
        "TF_CLI_ARGS",
        "DX_TERRAFORM_PLUGIN_DIRS",
    ] {
        fake_check(
            value(key).is_none(),
            &format!("{key} never reaches terraform"),
        )?;
    }
    let config =
        value("TF_CLI_CONFIG_FILE").ok_or_else(|| io::Error::other("cli config is pinned"))?;
    fake_check(std::fs::read(&config)?.is_empty(), "cli config is empty")?;
    if cfg!(unix) {
        let tmp = value("TMPDIR").ok_or_else(|| io::Error::other("TMPDIR is pinned"))?;
        fake_check(
            tmp.as_os_str().len() < 48,
            &format!("socket-safe TMPDIR, got {tmp:?}"),
        )?;
    }
    let dir = PathBuf::from(
        words[0]
            .strip_prefix("-chdir=")
            .ok_or_else(|| io::Error::other("chdir comes first"))?,
    );
    let text = std::fs::read_to_string(dir.join("main.tf")).unwrap_or_default();
    let located = |severity: &str, file: &str| {
        format!(
            r#"{{"severity":"{severity}","summary":"Boom","detail":"d","range":{{"filename":"{file}","start":{{"line":2,"column":3,"byte":1}},"end":{{"line":2,"column":6,"byte":4}}}}}}"#,
            file = json_escape(file)
        )
    };
    match words[1].as_str() {
        "init" => {
            fake_check(
                words.iter().any(|arg| arg == "-json"),
                "terraform init runs with -json",
            )?;
            if text.contains("NOPROVIDER") {
                let line = r#"{"type":"diagnostic","diagnostic":{"severity":"error","summary":"Failed to query available provider packages","detail":"d"}}"#;
                return Ok(ChildOutput {
                    code: Some(1),
                    stdout: format!("{line}\n").into_bytes(),
                    stderr: Vec::new(),
                });
            }
            if text.contains("SYNTAX") {
                let line = format!(
                    r#"{{"type":"diagnostic","diagnostic":{}}}"#,
                    located("error", "main.tf")
                );
                return Ok(ChildOutput {
                    code: Some(1),
                    stdout: format!("{line}\n").into_bytes(),
                    stderr: Vec::new(),
                });
            }
            Ok(ChildOutput {
                code: Some(0),
                stdout: br#"{"type":"init_output","@message":"ok"}"#.to_vec(),
                stderr: Vec::new(),
            })
        }
        "validate" => {
            let diags = if text.contains("RANGELESS") {
                r#"{"severity":"error","summary":"No module","detail":"d"}"#.to_owned()
            } else if text.contains("DEPBAD") {
                located("error", "lib/dep.tf")
            } else if text.contains("BAD") {
                located("error", "main.tf")
            } else {
                String::new()
            };
            let count = i32::from(!diags.is_empty());
            let out = format!(
                r#"{{"format_version":"1.0","valid":{},"error_count":{count},"warning_count":0,"diagnostics":[{diags}]}}"#,
                count == 0
            );
            Ok(ChildOutput {
                code: Some(count),
                stdout: out.into_bytes(),
                stderr: Vec::new(),
            })
        }
        other => Err(io::Error::other(format!("unexpected subcommand {other}"))),
    }
}

fn terraform_files(main: &str) -> BTreeMap<String, String> {
    let mut files = single("app/main.tf", main);
    let _unused_50 = files.insert("app/lib/dep.tf".to_owned(), "# dep\n".to_owned());
    files
}

#[test]
fn terraform_typecheck_clean_runs_init_then_validate_with_an_empty_mirror() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let _unused_51 = terraform_calls();
    let clean = backend
        .diagnose("terraform", "typecheck", &single("app/main.tf", "# ok\n"))
        .expect("diagnosed");
    assert!(clean.is_empty(), "{clean:?}");
    let calls = terraform_calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0][1], "init");
    assert_eq!(calls[1][1], "validate");
    let mirrors: Vec<&String> = calls[0]
        .iter()
        .filter(|arg| arg.starts_with("-plugin-dir="))
        .collect();
    assert_eq!(
        mirrors.len(),
        1,
        "an empty mirror still pins init offline: {calls:?}"
    );
    assert!(
        mirrors[0].ends_with("dx-terraform/empty-mirror"),
        "{mirrors:?}"
    );
}

#[test]
fn terraform_typecheck_maps_a_finding_to_the_owned_file() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let found = backend
        .diagnose(
            "terraform",
            "typecheck",
            &terraform_files("BAD\nxxxxxxx\ny\n"),
        )
        .expect("diagnosed");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path, "app/main.tf");
    assert_eq!(found[0].tool_id, "terraform");
    assert_eq!(found[0].rule_id, "validate");
}

#[test]
fn terraform_typecheck_passes_each_mirror_root_absolute_and_in_order() {
    let mut tool = terraform_tool();
    tool.extra_env = vec![(
        "DX_TERRAFORM_PLUGIN_DIRS".to_owned(),
        "mirrors/b|mirrors/a".to_owned(),
    )];
    let backend = backend_for("terraform", tool, terraform_fake);
    let _unused_52 = terraform_calls();
    let _unused_53 = backend
        .diagnose("terraform", "typecheck", &single("app/main.tf", "# ok\n"))
        .expect("diagnosed");
    let calls = terraform_calls();
    let cwd = std::env::current_dir().expect("cwd");
    let mirrors: Vec<String> = calls[0]
        .iter()
        .filter_map(|arg| arg.strip_prefix("-plugin-dir=").map(str::to_owned))
        .collect();
    assert_eq!(
        mirrors,
        vec![
            cwd.join("mirrors/b").to_string_lossy().into_owned(),
            cwd.join("mirrors/a").to_string_lossy().into_owned()
        ]
    );
}

#[test]
fn terraform_typecheck_init_missing_provider_is_an_execution_error() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let err = backend
        .diagnose(
            "terraform",
            "typecheck",
            &single("app/main.tf", "NOPROVIDER\n"),
        )
        .expect_err("never clean");
    assert!(
        err.to_string()
            .contains("Failed to query available provider"),
        "{err}"
    );
}

#[test]
fn terraform_typecheck_init_syntax_error_is_a_finding_and_skips_validate() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let _unused_54 = terraform_calls();
    let found = backend
        .diagnose(
            "terraform",
            "typecheck",
            &single("app/main.tf", "SYNTAX\nxxxxxxx\ny\n"),
        )
        .expect("diagnosed");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].rule_id, "init");
    let calls = terraform_calls();
    assert!(calls.iter().all(|call| call[1] == "init"), "{calls:?}");
}

#[test]
fn terraform_typecheck_rangeless_validate_error_is_an_execution_error() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let err = backend
        .diagnose(
            "terraform",
            "typecheck",
            &single("app/main.tf", "RANGELESS\n"),
        )
        .expect_err("never clean");
    assert!(err.to_string().contains("No module"), "{err}");
}

#[test]
fn terraform_typecheck_error_in_an_unowned_file_is_an_execution_error() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let mut files = terraform_files("DEPBAD\n");
    let _unused_55 = files.remove("app/lib/dep.tf");
    let _unused_56 = backend
        .diagnose("terraform", "typecheck", &files)
        .expect_err("an unlocatable dependency must not be clean");
}

#[test]
fn terraform_typecheck_runs_every_directory_and_deduplicates_findings() {
    let backend = backend_for("terraform", terraform_tool(), terraform_fake);
    let _unused_57 = terraform_calls();
    let mut files = BTreeMap::new();
    let _unused_58 = files.insert("a/main.tf".to_owned(), "BAD\nxxxxxxx\ny\n".to_owned());
    let _unused_59 = files.insert("b/main.tf".to_owned(), "BAD\nxxxxxxx\ny\n".to_owned());
    let _unused_60 = files.insert("b/vars.tf".to_owned(), "# v\n".to_owned());
    let found = backend
        .diagnose("terraform", "typecheck", &files)
        .expect("diagnosed");
    let mut paths: Vec<&str> = found.iter().map(|item| item.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["a/main.tf", "b/main.tf"]);
    assert_eq!(
        terraform_calls().len(),
        4,
        "init and validate for each directory"
    );
}

fn cue_module(main: &str) -> BTreeMap<String, String> {
    let mut files = single("app/main.cue", main);
    let _unused_61 = files.insert(
        "app/cue.mod/module.cue".to_owned(),
        "module: \"x.com/app\"\n".to_owned(),
    );
    let _unused_62 = files.insert("app/lib/g.cue".to_owned(), "package lib\n".to_owned());
    files
}

#[test]
fn cue_typecheck_vets_per_package_from_the_module_root() {
    let backend = backend_for("cue", plain_tool(), cue_vet_fake);
    let clean = backend
        .diagnose("cue", "typecheck", &cue_module("package app\n"))
        .expect("diagnosed");
    assert!(clean.is_empty(), "{clean:?}");
    let found = backend
        .diagnose("cue", "typecheck", &cue_module("package app\nBAD\n"))
        .expect("diagnosed");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path, "app/main.cue");
}

#[test]
fn typos_lint_reports_and_fix_corrects() {
    let backend = backend_for("typos", plain_tool(), typos_behavior);
    let misspelled = format!("say {MISSPELLED} word\n");
    let findings = backend
        .diagnose("typos", "lint", &single("notes.txt", &misspelled))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "typos");
    assert_eq!(
        findings[0].message,
        format!("`{MISSPELLED}` should be `the`")
    );
    assert_eq!(findings[0].path, "notes.txt");
    assert_eq!(
        backend
            .diagnose("typos", "lint", &single("notes.txt", "say the word\n"))
            .expect("diagnosed"),
        []
    );
    let fixed = backend
        .apply_fix("typos", "notes.txt", &misspelled, "lint")
        .expect("fixed");
    assert_eq!(fixed, "say the word\n");
}

fn lychee_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fake_check(
        argv.iter().any(|arg| arg == "--offline"),
        &format!("{argv:?}"),
    )?;
    let at = argv
        .iter()
        .position(|arg| arg == "--root-dir")
        .ok_or_else(|| io::Error::other("lychee got no --root-dir"))?;
    let root = argv[at + 1].to_string_lossy().replace('\\', "/");
    let mut broken = String::new();
    for file in &argv[at + 2..] {
        let text = std::fs::read_to_string(file)?;
        if text.contains("BROKEN") {
            let name = file.to_string_lossy().replace('\\', "/");
            let slashes = if root.starts_with('/') { "//" } else { "///" };
            write!(broken, "\"{name}\":[{{\"url\":\"file:{slashes}{root}/gone.md\",\"status\":{{\"text\":\"File not found\"}},\"span\":{{\"line\":2,\"column\":3}}}}]",
name = json_escape(&name), root = json_escape(&root)).map_err(io::Error::other)?;
        }
    }
    let code = if broken.is_empty() { 0 } else { 2 };
    Ok(ChildOutput {
        code: Some(code),
        stdout: format!("{{\"error_map\":{{{broken}}},\"timeout_map\":{{}}}}").into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn lychee_reports_broken_links_with_scratch_free_messages() {
    let backend = backend_for("lychee", plain_tool(), lychee_fake);
    let findings = backend
        .diagnose("lychee", "lint", &single("docs/a.md", "# a\nsee BROKEN\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].tool_id, "lychee");
    assert_eq!(findings[0].path, "docs/a.md");
    assert_eq!(findings[0].message, "gone.md: File not found");
    assert_eq!(
        backend
            .diagnose("lychee", "lint", &single("docs/a.md", "fine\n"))
            .expect("diagnosed"),
        []
    );
}

fn actionlint_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let file = argv
        .last()
        .ok_or_else(|| io::Error::other("checker got no file argument"))?;
    let text = std::fs::read_to_string(file)?;
    let name = file.to_string_lossy().replace('\\', "/");
    if text.contains("env.foo") {
        return Ok(ChildOutput {
            code: Some(1),
            stdout: format!(
                "[{{\"message\":\"property \\\"foo\\\" is not defined in object type {{}}\",\"filepath\":\"{name}\",\"line\":7,\"column\":14,\"kind\":\"expression\"}}]",
name = json_escape(&name)
            )
            .into_bytes(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"null".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn actionlint_reports_an_undefined_context_property() {
    let backend = backend_for("actionlint", plain_tool(), actionlint_fake);
    let path = ".github/workflows/ci.yml";
    let findings = backend
        .diagnose("actionlint", "lint", &single(path, "name: ci\non: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - run: ${{ env.foo }}\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].tool_id, "actionlint");
    assert_eq!(findings[0].path, path);
    assert_eq!(findings[0].rule_id, "expression");
    assert!(
        findings[0]
            .message
            .contains("property \"foo\" is not defined in object type")
    );
    assert_eq!(
        backend
            .diagnose("actionlint", "lint", &single(path, "name: ci\n"))
            .expect("diagnosed"),
        []
    );
}

fn zizmor_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fake_check(
        argv.iter().any(|arg| arg == "--offline"),
        &format!("{argv:?}"),
    )?;
    let file = argv
        .last()
        .ok_or_else(|| io::Error::other("checker got no file argument"))?;
    let text = std::fs::read_to_string(file)?;
    let name = file.to_string_lossy().replace('\\', "/");
    if text.contains("actions/checkout@v4") {
        return Ok(ChildOutput {
            code: Some(11),
            stdout: format!(
                "[{{\"ident\":\"unpinned-uses\",\"desc\":\"unpinned action reference\",\"url\":\"u\",\"determinations\":{{\"confidence\":\"High\",\"severity\":\"Medium\"}},\"locations\":[{{\"symbolic\":{{\"key\":{{\"Local\":{{\"prefix\":\"/w\",\"given_path\":\"{name}\"}}}},\"annotation\":\"a\",\"kind\":\"Primary\"}},\"concrete\":{{\"location\":{{\"start_point\":{{\"row\":6,\"column\":14}},\"end_point\":{{\"row\":6,\"column\":35}}}},\"feature\":\"f\",\"comments\":[]}}}}],\"ignored\":false}}]",
name = json_escape(&name)
            )
            .into_bytes(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"[]".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn zizmor_reports_an_unpinned_action() {
    let backend = backend_for("zizmor", plain_tool(), zizmor_fake);
    let path = ".github/workflows/ci.yml";
    let dirty = "name: ci\non: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - uses: actions/checkout@v4\n";
    let findings = backend
        .diagnose("zizmor", "lint", &single(path, dirty))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].tool_id, "zizmor");
    assert_eq!(findings[0].path, path);
    assert_eq!(findings[0].rule_id, "unpinned-uses");
    assert_eq!(
        backend
            .diagnose("zizmor", "lint", &single(path, "name: ci\n"))
            .expect("diagnosed"),
        []
    );
}

fn lychee_online_fake(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(
        !argv.iter().any(|arg| arg == "--offline"),
        &format!("{argv:?}"),
    )?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"{\"error_map\":{},\"timeout_map\":{}}".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn lychee_goes_online_when_the_request_sets_the_env() {
    let mut tool = plain_tool();
    tool.extra_env = vec![("DX_LINT_ONLINE".to_owned(), "1".to_owned())];
    let backend = backend_for("lychee", tool, lychee_online_fake);
    assert_eq!(
        backend
            .diagnose("lychee", "lint", &single("docs/a.md", "fine\n"))
            .expect("diagnosed"),
        []
    );
}

fn quiet_success() -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn has_arg(argv: &[OsString], flag: &str) -> bool {
    argv.iter().any(|arg| arg == flag)
}

fn fix_without_unsafe_flags(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    for flag in [
        "--unsafe-fixes",
        "--fix=all",
        "--unsafe",
        "--autocorrect-all",
    ] {
        fake_check(!has_arg(argv, flag), &format!("{argv:?}"))?;
    }
    quiet_success()
}

fn ruff_fix_with_unsafe_flag(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(has_arg(argv, "--unsafe-fixes"), &format!("{argv:?}"))?;
    quiet_success()
}

fn ansible_fix_with_all(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(has_arg(argv, "--fix=all"), &format!("{argv:?}"))?;
    quiet_success()
}

fn biome_fix_with_unsafe(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(has_arg(argv, "--write"), &format!("{argv:?}"))?;
    fake_check(has_arg(argv, "--unsafe"), &format!("{argv:?}"))?;
    quiet_success()
}

fn rubocop_fix_with_all(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(has_arg(argv, "--autocorrect-all"), &format!("{argv:?}"))?;
    quiet_success()
}

#[test]
fn biome_and_rubocop_lint_fixes_are_unsafe_only_on_request() {
    let biome = || bound_tool("cfg/biome.json", b"{}");
    let _unused_63 = backend_for("biome", biome(), fix_without_unsafe_flags)
        .apply_fix("biome", "src/a.js", "let a = 1;\n", "lint")
        .expect("safe biome fix");
    let _unused_64 = backend_for("biome", biome(), biome_fix_with_unsafe)
        .with_unsafe_fixes(true)
        .apply_fix("biome", "src/a.js", "let a = 1;\n", "lint")
        .expect("unsafe biome fix");
    let _unused_65 = backend_for("rubocop", plain_tool(), fix_without_unsafe_flags)
        .apply_fix("rubocop", "a.rb", "x = 1\n", "lint")
        .expect("safe rubocop fix");
    let _unused_66 = backend_for("rubocop", plain_tool(), rubocop_fix_with_all)
        .with_unsafe_fixes(true)
        .apply_fix("rubocop", "a.rb", "x = 1\n", "lint")
        .expect("unsafe rubocop fix");
}

#[test]
fn unsafe_fixes_reach_the_fixers_only_on_request() {
    for tool_id in ["ruff", "ansible_lint"] {
        let backend = backend_for(tool_id, plain_tool(), fix_without_unsafe_flags);
        let _unused_67 = backend
            .apply_fix(tool_id, "a.py", "x = 1\n", "lint")
            .expect("safe fix");
    }
    let ruff = backend_for("ruff", plain_tool(), ruff_fix_with_unsafe_flag).with_unsafe_fixes(true);
    let _unused_68 = ruff.apply_fix("ruff", "a.py", "x = 1\n", "lint")
        .expect("unsafe ruff fix");
    let ansible =
        backend_for("ansible_lint", plain_tool(), ansible_fix_with_all).with_unsafe_fixes(true);
    let _unused_69 = ansible
        .apply_fix("ansible_lint", "site.yml", "---\n", "lint")
        .expect("unsafe ansible-lint fix");
}

fn read_text(path: &Path) -> String {
    use std::fs;
    fs::read_to_string(path).expect("ignore file")
}

fn trivy_image_config_tool(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fake_check(
        argv[1] == OsString::from("image"),
        "trivy runs an image scan",
    )?;
    fake_check(
        argv.contains(&OsString::from("--offline-scan")),
        "trivy scans offline",
    )?;
    let layout = argv
        .last()
        .ok_or_else(|| io::Error::other("trivy got no layout argument"))?
        .to_string_lossy()
        .into_owned();
    fake_check(!Path::new(&layout).is_absolute(), &layout)?;
    fake_check(cwd.join(&layout).join("oci-layout").is_file(), &layout)?;
    let path = argv
        .iter()
        .skip_while(|arg| *arg != "--ignorefile")
        .nth(1)
        .ok_or_else(|| io::Error::other("trivy got no --ignorefile path"))?;
    let ignored = read_text(&cwd.join(path));
    let misconfigurations: Vec<_> = [
        ("DS-0002", "Image user should not be 'root'", "HIGH"),
        ("DS-0026", "No HEALTHCHECK defined", "LOW"),
    ]
    .into_iter()
    .filter(|check| !ignored.lines().any(|line| line == check.0))
    .map(|check| serde_json::json!({"ID": check.0, "Title": check.1, "Severity": check.2}))
    .collect();
    let report = serde_json::json!({
        "SchemaVersion": 2,
        "Results": [{
            "Target": layout,
            "Class": "config",
            "Misconfigurations": misconfigurations,
        }],
    });
    Ok(ChildOutput {
        code: Some(0),
        stdout: report.to_string().into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn trivy_image_config_reports_the_image_on_the_build_file() {
    let layout = tempfile::tempdir().expect("layout");
    let image = layout.path().join("image");
    std::fs::create_dir_all(image.join("blobs/sha256")).expect("blobs");
    std::fs::write(image.join("oci-layout"), "{}").expect("marker");
    let blob = layout.path().join("real-blob");
    std::fs::write(&blob, "layer").expect("blob");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&blob, image.join("blobs/sha256/abc")).expect("symlink");
    let tool = RealTool {
        args: vec![image.to_string_lossy().into_owned()],
        ..plain_tool()
    };
    let backend = backend_for("trivy_image_config", tool, trivy_image_config_tool);
    let findings = backend
        .diagnose(
            "trivy_image_config",
            "lint",
            &single("BUILD.bazel", "# images\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "trivy_image_config");
    assert_eq!(findings[0].rule_id, "DS-0002");
    assert_eq!(findings[0].path, "BUILD.bazel");
    assert!(findings[0].message.starts_with("image: "));
}

#[test]
fn trivy_image_config_needs_the_layout() {
    let backend = backend_for("trivy_image_config", plain_tool(), trivy_image_config_tool);
    let _unused_70 = backend
        .diagnose(
            "trivy_image_config",
            "lint",
            &single("BUILD.bazel", "# images\n"),
        )
        .expect_err("diagnosis is an error");
}

fn container_structure_test_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let text: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let at = |flag: &str| {
        text.iter()
            .position(|arg| arg == flag)
            .ok_or_else(|| io::Error::other(format!("container-structure-test got no {flag}")))
    };
    fake_check(text[at("--driver")? + 1] == "tar", &format!("{text:?}"))?;
    let archive = std::fs::read(&text[at("--image")? + 1])?;
    fake_check(&archive[..13] == b"manifest.json", "image is a tar archive")?;
    fake_check(&archive[257..262] == b"ustar", "image is a ustar archive")?;
    let body = String::from_utf8_lossy(&archive).into_owned();
    fake_check(body.contains("blobs/sha256/cc"), "image has the layer blob")?;
    fake_check(body.contains("layer-bytes"), "image has the layer bytes")?;
    fake_check(
        text[at("--config")? + 1].ends_with("test.yaml"),
        "container-structure-test reads the bound config",
    )?;
    let report = serde_json::json!({
        "Pass": 0,
        "Fail": 1,
        "Total": 1,
        "Results": [{
            "Name": "Metadata Test",
            "Pass": false,
            "Errors": ["Image config entrypoint [/app/hello] does not match expected value: [/x]"],
        }],
    });
    Ok(ChildOutput {
        code: Some(1),
        stdout: report.to_string().into_bytes(),
        stderr: Vec::new(),
    })
}

fn structure_test_layout(root: &Path) -> PathBuf {
    let image = root.join("image");
    let blobs = image.join("blobs/sha256");
    std::fs::create_dir_all(&blobs).expect("blobs");
    let layer = format!("{}{}", "dd", "0".repeat(62));
    let config = format!("{}{}", "cc", "0".repeat(62));
    let manifest = format!("{}{}", "aa", "0".repeat(62));
    std::fs::write(blobs.join(&layer), "layer-bytes").expect("layer");
    std::fs::write(blobs.join(&config), "{}").expect("config");
    std::fs::write(
        blobs.join(&manifest),
        serde_json::json!({
            "config": {"digest": format!("sha256:{config}")},
            "layers": [{"digest": format!("sha256:{layer}")}],
        })
        .to_string(),
    )
    .expect("manifest");
    std::fs::write(
        image.join("index.json"),
        serde_json::json!({"manifests": [{"digest": format!("sha256:{manifest}")}]}).to_string(),
    )
    .expect("index");
    image
}

#[test]
fn container_structure_test_reports_failed_tests_on_the_build_file() {
    let root = tempfile::tempdir().expect("root");
    let image = structure_test_layout(root.path());
    let config = root.path().join("test.yaml");
    std::fs::write(&config, "schemaVersion: \"2.0.0\"\n").expect("config");
    let tool = RealTool {
        args: vec![
            image.to_string_lossy().into_owned(),
            config.to_string_lossy().into_owned(),
        ],
        ..plain_tool()
    };
    let backend = backend_for(
        "container_structure_test",
        tool,
        container_structure_test_tool,
    );
    let findings = backend
        .diagnose(
            "container_structure_test",
            "typecheck",
            &single("BUILD.bazel", "# images\n"),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "container_structure_test");
    assert_eq!(findings[0].rule_id, "Metadata Test");
    assert_eq!(findings[0].path, "BUILD.bazel");
    assert!(findings[0].message.starts_with("image: Metadata Test: "));
}

#[test]
fn container_structure_test_needs_the_layout() {
    let backend = backend_for(
        "container_structure_test",
        plain_tool(),
        container_structure_test_tool,
    );
    let _unused_71 = backend
        .diagnose(
            "container_structure_test",
            "typecheck",
            &single("BUILD.bazel", "# images\n"),
        )
        .expect_err("diagnosis is an error");
}
