use super::super::explicit_steps::staged_path;
use super::*;
use crate::FileInput;
use alloc::collections::{BTreeMap, BTreeSet};
use quality_exec::schema::{Command, FILES, FILES_COMMA_JOINED, Runfiles, SCRATCH, SCRATCH_JSON};
use quality_exec::{expanded, launcher, wrapper};
use std::sync::{Mutex, PoisonError};

/// The recorded spawns and clean runs are shared, so the tests that read them run one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

static SPAWNED: Mutex<Vec<Spawned>> = Mutex::new(Vec::new());

static WRAPPERS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

static DIRS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

static CONFIGS: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());

static CLEAN_RUN: Mutex<CleanRun> = Mutex::new(nothing);

const RUNFILES_DIR: &str = "RUNFILES_DIR";
const RUNFILES_MANIFEST_FILE: &str = "RUNFILES_MANIFEST_FILE";

const CASES: &[Case] = &[
    Case {
        capability: "lint",
        clean_run: credo_clean,
        config: Some(".credo.exs"),
        edition: None,
        file: "lib/a.ex",
        key: "TMPDIR",
        tool_id: "credo",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: Some("elvis.config"),
        edition: None,
        file: "src/a.erl",
        key: "TMPDIR",
        tool_id: "elvis",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: Some("docs.markdown_check"),
        edition: None,
        file: "docs/a.md",
        key: "TMPDIR",
        tool_id: "markdown_check",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: phpcs_clean,
        config: Some("phpcs.xml"),
        edition: None,
        file: "src/A.php",
        key: "TMPDIR",
        tool_id: "phpcs",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: redocly_clean,
        config: Some("redocly.yaml"),
        edition: None,
        file: "api/openapi.yaml",
        key: "TMPDIR",
        tool_id: "redocly",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: regal_clean,
        config: Some(".regal/config.yaml"),
        edition: None,
        file: "policy/a.rego",
        key: "TMPDIR",
        tool_id: "regal",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: sqlfluff_clean,
        config: Some(".sqlfluff"),
        edition: None,
        file: "db/a.sql",
        key: "TMPDIR",
        tool_id: "sqlfluff",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: sqlfluff_clean,
        config: Some(".sqlfluff"),
        edition: None,
        file: "db/a.sql",
        key: "TMPDIR",
        tool_id: "sqlfluff",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: tflint_clean,
        config: Some("infra/.tflint.hcl"),
        edition: None,
        file: "infra/main.tf",
        key: "TMPDIR",
        tool_id: "tflint",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "infra/main.tf",
        key: "TF_IN_AUTOMATION",
        path_tools: &[],
        tool_id: "terraform",
    },
    Case {
        capability: "typecheck",
        clean_run: terraform_clean,
        config: None,
        edition: None,
        file: "infra/main.tf",
        key: "TF_IN_AUTOMATION",
        path_tools: &["terraform_preflight"],
        tool_id: "terraform",
    },
    Case {
        capability: "lint",
        clean_run: trivy_image_clean,
        config: None,
        edition: None,
        file: "infra/main.tf",
        key: "TMPDIR",
        path_tools: &["terraform_preflight"],
        tool_id: "trivy_config",
    },
    Case {
        capability: "lint",
        clean_run: trivy_image_clean,
        config: None,
        edition: None,
        file: "deploy/pod.yaml",
        key: "TMPDIR",
        path_tools: &[],
        tool_id: "trivy_config",
    },
    Case {
        capability: "lint",
        clean_run: trivy_image_clean,
        config: None,
        edition: None,
        file: "infra/main.bicep",
        key: "TMPDIR",
        path_tools: &["bicep"],
        tool_id: "trivy_config",
    },
    Case {
        capability: "typecheck",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "src/a.erl",
        key: "TMPDIR",
        tool_id: "dialyzer",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "src/A.hs",
        key: "TMPDIR",
        tool_id: "weeder",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "schema/a.capnp",
        key: "TMPDIR",
        tool_id: "capnp",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "schema/a.fbs",
        key: "TMPDIR",
        tool_id: "flatc",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "schema/a.avsc",
        key: "TMPDIR",
        tool_id: "avro_tools",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: thrift_clean,
        config: None,
        edition: None,
        file: "schema/a.thrift",
        key: "TMPDIR",
        tool_id: "thrift",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "pkg/a.jl",
        key: "TMPDIR",
        tool_id: "julialint",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "pkg/a.jl",
        key: "TMPDIR",
        tool_id: "jet",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: nothing,
        config: Some("lua/.luarc.json"),
        edition: None,
        file: "lua/a.lua",
        key: "TMPDIR",
        tool_id: "luals",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: trivy_image_clean,
        config: None,
        edition: None,
        file: "deploy/BUILD.bazel",
        key: "TMPDIR",
        tool_id: "trivy_image_config",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: structure_test_clean,
        config: None,
        edition: None,
        file: "deploy/BUILD.bazel",
        key: "TMPDIR",
        tool_id: "container_structure_test",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: psscriptanalyzer_clean,
        config: None,
        edition: None,
        file: "lib/A.psm1",
        key: "TMPDIR",
        tool_id: "psscriptanalyzer",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: psscriptanalyzer_clean,
        config: None,
        edition: None,
        file: "lib/A.psm1",
        key: "TMPDIR",
        tool_id: "psscriptanalyzer",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: no_findings,
        config: None,
        edition: None,
        file: "src/a.f90",
        key: "TMPDIR",
        path_tools: &[],
        tool_id: "fortitude",
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: Some("scalafix.conf"),
        edition: None,
        file: "a/A.scala",
        key: "TMPDIR",
        tool_id: "scalafix",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: spotbugs_clean,
        config: None,
        edition: None,
        file: "a/A.java",
        key: "TMPDIR",
        tool_id: "spotbugs",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "lib/a.ml",
        key: "TMPDIR",
        tool_id: "zanuda",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: no_findings,
        config: None,
        edition: None,
        file: "cfn/a.template.yaml",
        key: "TMPDIR",
        tool_id: "cfn_lint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: kubeconform_clean,
        config: Some("k.kubeconform.json"),
        edition: None,
        file: "k8s/a.yaml",
        key: "TMPDIR",
        tool_id: "kubeconform",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: detekt_clean,
        config: Some("detekt.yml"),
        edition: None,
        file: "src/A.kt",
        key: "TMPDIR",
        tool_id: "detekt",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "docs/a.tex",
        key: "TEXMFCNF",
        tool_id: "chktex",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "docs/a.typ",
        key: "NO_COLOR",
        tool_id: "typstyle",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "tools/a.sh",
        key: "TMPDIR",
        tool_id: "shellcheck",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: no_findings,
        config: Some(".hadolint.yaml"),
        edition: None,
        file: "docker/Dockerfile",
        key: "TMPDIR",
        tool_id: "hadolint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: checkmake_clean,
        config: Some("checkmake.ini"),
        edition: None,
        file: "build/Makefile",
        key: "TMPDIR",
        tool_id: "checkmake",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: djlint_clean,
        config: None,
        edition: None,
        file: "web/a.html",
        key: RUNFILES_DIR,
        tool_id: "djlint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "web/a.html",
        key: RUNFILES_DIR,
        tool_id: "djlint",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: docstrfmt_clean,
        config: Some("pyproject.toml"),
        edition: None,
        file: "docs/a.rst",
        key: RUNFILES_DIR,
        tool_id: "docstrfmt",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: no_findings,
        config: Some("eslint.config.mjs"),
        edition: None,
        file: "web/a.js",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "eslint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: gplint_clean,
        config: Some(".gplintrc"),
        edition: None,
        file: "features/a.feature",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "gplint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: graphql_eslint_clean,
        config: Some("graphql.config.json"),
        edition: None,
        file: "api/a.graphql",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "graphql_eslint",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: Some("bake.toml"),
        edition: None,
        file: "Makefile",
        key: RUNFILES_DIR,
        tool_id: "mbake",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "web/a.css",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "prettier",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: no_findings,
        config: None,
        edition: None,
        file: "docs/a.md",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "remark",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: stylelint_clean,
        config: Some(".stylelintrc.json"),
        edition: None,
        file: "web/a.css",
        key: RUNFILES_MANIFEST_FILE,
        tool_id: "stylelint",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "docs/a.tex",
        key: "HOME",
        tool_id: "latexindent",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: Some("latexindent.yaml"),
        edition: None,
        file: "docs/a.tex",
        key: "HOME",
        tool_id: "latexindent",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: tombi_clean,
        config: None,
        edition: None,
        file: "config/a.toml",
        key: "NO_COLOR",
        tool_id: "tombi",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: tombi_clean,
        config: None,
        edition: None,
        file: "config/a.toml",
        key: "NO_COLOR",
        tool_id: "tombi",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: cmakelint_clean,
        config: None,
        edition: None,
        file: "lib/CMakeLists.txt",
        key: RUNFILES_DIR,
        tool_id: "cmakelint",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: phpstan_clean,
        config: None,
        edition: None,
        file: "lib/a.php",
        key: "TMPDIR",
        tool_id: "phpstan",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: phpstan_clean,
        config: Some("phpstan.neon"),
        edition: None,
        file: "lib/a.php",
        key: "TMPDIR",
        tool_id: "phpstan",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "lib/a.rb",
        key: "TMPDIR",
        tool_id: "sorbet",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: vale_clean,
        config: Some(".vale.ini"),
        edition: None,
        file: "docs/a.rst",
        key: "TMPDIR",
        path_tools: &["rst2html"],
        tool_id: "vale",
    },
    Case {
        capability: "lint",
        clean_run: vale_clean,
        config: Some(".vale.ini"),
        edition: None,
        file: "docs/a.adoc",
        key: "TMPDIR",
        path_tools: &["asciidoctor"],
        tool_id: "vale",
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "config/a.yaml",
        key: RUNFILES_DIR,
        tool_id: "yamllint",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a.cs",
        key: "TMPDIR",
        tool_id: "csharpier",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/A.java",
        key: "TMPDIR",
        tool_id: "google_java_format",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/A.fs",
        key: "TMPDIR",
        tool_id: "fantomas",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.kt",
        key: "TMPDIR",
        tool_id: "ktfmt",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: Some("fsharplint.json"),
        edition: None,
        file: "a/a.fs",
        key: "TMPDIR",
        tool_id: "fsharplint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: Some("buf.yaml"),
        edition: None,
        file: "a/a.proto",
        key: "BUF_CACHE_DIR",
        tool_id: "buf",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.proto",
        key: "BUF_CACHE_DIR",
        tool_id: "buf",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.proto",
        key: "BUF_CACHE_DIR",
        tool_id: "buf",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: pmd_clean,
        config: Some("ruleset.xml"),
        edition: None,
        file: "a/A.java",
        key: "TMPDIR",
        tool_id: "pmd",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: Some(".scalafmt.conf"),
        edition: None,
        file: "a/A.scala",
        key: "TMPDIR",
        tool_id: "scalafmt",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "docs/a.typ",
        key: "TMPDIR",
        tool_id: "tinymist",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.ml",
        key: "TMPDIR",
        tool_id: "topiary",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: biome_clean,
        config: Some("biome.json"),
        edition: None,
        file: "web/a.ts",
        key: "TMPDIR",
        tool_id: "biome",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: biome_clean,
        config: Some("biome.json"),
        edition: None,
        file: "web/a.ts",
        key: "TMPDIR",
        tool_id: "biome",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: Some("go1.26"),
        file: "a/a.go",
        key: "TMPDIR",
        tool_id: "gofumpt",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.jl",
        key: "TMPDIR",
        tool_id: "julia_format",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "go.mod",
        key: "TMPDIR",
        tool_id: "modfmt",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.pkl",
        key: "USERPROFILE",
        tool_id: "pkl_lsp",
        path_tools: &["java", "pkl-lsp.jar", "pkl-lsp-natives.jar"],
    },
    Case {
        capability: "typecheck",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.py",
        key: "TMPDIR",
        tool_id: "ty",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: Some(".perlcriticrc"),
        edition: None,
        file: "a/a.pl",
        key: "TMPDIR",
        tool_id: "perlcritic",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: qmllint_clean,
        config: Some(".qmllint.ini"),
        edition: None,
        file: "a/a.qml",
        key: "TMPDIR",
        tool_id: "qmllint",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: qmllint_clean,
        config: None,
        edition: None,
        file: "a/a.qml",
        key: "TMPDIR",
        tool_id: "qmllint",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: Some("qmlformat.ini"),
        edition: None,
        file: "a/a.qml",
        key: "TMPDIR",
        tool_id: "qmlformat",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: Some(".swiftlint.yml"),
        edition: None,
        file: "a/a.swift",
        key: "TMPDIR",
        tool_id: "swift_lint",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.zig",
        key: "TMPDIR",
        tool_id: "zig_ast_check",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.zig",
        key: "TMPDIR",
        tool_id: "zig_fmt",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: ansible_lint_clean,
        config: None,
        edition: None,
        file: "a/a.yml",
        key: RUNFILES_DIR,
        tool_id: "ansible_lint",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.erl",
        key: "TMPDIR",
        tool_id: "erlfmt",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.ex",
        key: "TMPDIR",
        tool_id: "mix_format",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.pl",
        key: "TMPDIR",
        tool_id: "perltidy",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: rubocop_clean,
        config: None,
        edition: None,
        file: "a/a.rb",
        key: "TMPDIR",
        tool_id: "rubocop",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: rubocop_clean,
        config: None,
        edition: None,
        file: "a/a.rb",
        key: "TMPDIR",
        tool_id: "rubocop",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "a/a.swift",
        key: "TMPDIR",
        tool_id: "swift_format",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: bicep_clean,
        config: Some("bicepconfig.json"),
        edition: None,
        file: "infra/a.bicep",
        key: "DOTNET_NOLOGO",
        tool_id: "bicep",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: bicep_clean,
        config: Some("bicepconfig.json"),
        edition: None,
        file: "infra/a.bicep",
        key: "DOTNET_NOLOGO",
        tool_id: "bicep",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "schema/a.cue",
        key: "CUE_CACHE_DIR",
        tool_id: "cue",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: dart_clean,
        config: None,
        edition: None,
        file: "lib/a.dart",
        key: "DART_SUPPRESS_ANALYTICS",
        tool_id: "dart",
        path_tools: &[],
    },
    Case {
        capability: "lint",
        clean_run: dart_clean,
        config: None,
        edition: None,
        file: "lib/a.dart",
        key: "DART_SUPPRESS_ANALYTICS",
        tool_id: "dart",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: dart_clean,
        config: None,
        edition: None,
        file: "lib/a.dart",
        key: "DART_SUPPRESS_ANALYTICS",
        tool_id: "dart",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "policy/a.rego",
        key: "TMPDIR",
        tool_id: "opa",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "policy/a.rego",
        key: "TMPDIR",
        tool_id: "opa",
        path_tools: &[],
    },
    Case {
        capability: "format",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "config/a.pkl",
        key: "TMPDIR",
        tool_id: "pkl",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "schema/a.cue",
        key: "CUE_CACHE_DIR",
        tool_id: "cue",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "config/a.pkl",
        key: "TMPDIR",
        tool_id: "pkl",
        path_tools: &[],
    },
    Case {
        capability: "typecheck",
        clean_run: nothing,
        config: None,
        edition: None,
        file: "config/a.toml",
        key: "TMPDIR",
        tool_id: "taplo",
        path_tools: &[],
    },
];

type Spawned = (Vec<OsString>, PathBuf, Vec<(OsString, OsString)>);

/// What a tool prints to stdout and stderr for a clean run of the given argv, so the full runner's parse accepts it.
type CleanRun = fn(&[OsString]) -> (String, String);

struct Case {
    capability: &'static str,
    clean_run: CleanRun,
    config: Option<&'static str>,
    edition: Option<&'static str>,
    file: &'static str,
    key: &'static str,
    path_tools: &'static [&'static str],
    tool_id: &'static str,
}

/// The argv and working directory of one spawn.
type Spawn2 = (Vec<String>, PathBuf);

/// What a widened parity case puts around the one checked file.
struct Around<'case> {
    resolves: &'case [(&'case str, &'case str)],
    siblings: &'case [(&'case str, &'case str)],
    text: &'case str,
}

fn recorded(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let (stdout, stderr) = (*CLEAN_RUN.lock().unwrap_or_else(PoisonError::into_inner))(argv);
    let tools_dir = env
        .iter()
        .find(|pair| pair.0 == "PATH")
        .map(|pair| PathBuf::from(&pair.1))
        .filter(|dir| dir.ends_with(wrapper::PATH_TOOLS_DIR));
    if let Some(dir) = tools_dir {
        let mut files: Vec<(String, String)> = std::fs::read_dir(&dir)
            .expect("wrapper dir")
            .map(|entry| {
                let path = entry.expect("wrapper entry").path();
                (
                    text_of(path.file_name().expect("name")),
                    std::fs::read_to_string(&path).expect("wrapper"),
                )
            })
            .collect();
        files.sort();
        *WRAPPERS.lock().unwrap_or_else(PoisonError::into_inner) = files;
    }
    let scratch_root = cwd
        .ancestors()
        .find(|dir| {
            dir.file_name()
                .is_some_and(|name| text_of(name).starts_with("dx-scratch-"))
        })
        .map(Path::to_path_buf);
    if let Some(root) = scratch_root {
        let dirs = directories(&root);
        let configs: Vec<(PathBuf, String)> = dirs
            .iter()
            .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
            .map(|entry| entry.path())
            .filter_map(|path| std::fs::read_to_string(&path).ok().map(|text| (path, text)))
            .collect();
        *DIRS.lock().unwrap_or_else(PoisonError::into_inner) = dirs;
        *CONFIGS.lock().unwrap_or_else(PoisonError::into_inner) = configs;
    }
    // zanuda, jet and luals report through a file they were told to write.
    if let Some(report) = argv
        .iter()
        .position(|arg| {
            arg == "-ordjsonl" || (arg == "--report" && argv.iter().any(|arg| arg == "--scratch"))
        })
        .and_then(|at| argv.get(at.saturating_add(1)))
    {
        std::fs::write(report, "")?;
    }
    if let Some(report) = argv
        .iter()
        .find_map(|arg| arg.to_str()?.strip_prefix("--check_out_path="))
    {
        std::fs::write(report, "[]")?;
    }
    SPAWNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((argv.to_vec(), cwd.to_owned(), env.to_vec()));
    Ok(ChildOutput {
        code: Some(0),
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
    })
}

fn directories(root: &Path) -> Vec<PathBuf> {
    let mut found = vec![root.to_path_buf()];
    let mut next = 0;
    while let Some(dir) = found.get(next).cloned() {
        next = next.saturating_add(1);
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                found.push(entry.path());
            }
        }
    }
    found
}

/// The source text a case checks: the tools whose plan reads their sources need text the preflight accepts.
fn case_text(tool_id: &str) -> &'static str {
    match tool_id {
        "cfn_lint" => "Resources:\n  Topic:\n    Type: AWS::SNS::Topic\n",
        "cue" => "package schema\n",
        "redocly" => "openapi: 3.0.0\n",
        "pkl" => "x = 1\n",
        "taplo" => "a = 1\n",
        "kubeconform" => "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: a\n",
        "sqlfluff" => "SELECT 1\n",
        _ => "",
    }
}

fn case_config(tool_id: &str) -> &'static [u8] {
    match tool_id {
        "kubeconform" => br#"{"kubernetes_version":"1.31.0","core_dir":"k.kubeconform/core","crd_dir":"k.kubeconform/crd"}"#,
        "sqlfluff" => b"[sqlfluff]\nmax_line_length = 120\n",
        _ => b"{}\n",
    }
}

fn case_sources(tool_id: &str, file: &str) -> Vec<FileInput> {
    vec![FileInput {
        bytes: case_text(tool_id).as_bytes().to_vec(),
        path: file.to_owned(),
    }]
}

/// Every spawn of the tool's own binary in one full-runner check, in spawn order.
fn full_runner_spawns(tool_id: &str, tool: RealTool, capability: &str, file: &str) -> Vec<Spawned> {
    let mut programs = vec![tool.binary.clone()];
    // The preflight spawns dx and the bicep scan spawns bicep, which the plan lists as steps too.
    programs.extend(
        tool.path_tools
            .iter()
            .filter(|helper| matches!(helper.name.as_str(), "terraform_preflight" | "bicep"))
            .map(|helper| helper.binary.clone()),
    );
    let backend = backend_for(tool_id, tool, recorded);
    backend
        .diagnose(tool_id, capability, &single(file, case_text(tool_id)))
        .expect("clean check");
    let mut spawned = SPAWNED.lock().unwrap_or_else(PoisonError::into_inner);
    let (own, rest): (Vec<Spawned>, Vec<Spawned>) = spawned.drain(..).partition(|run| {
        programs
            .iter()
            .any(|binary| Path::new(&run.0[0]).ends_with(binary))
    });
    *spawned = rest;
    assert!(!own.is_empty(), "the full runner spawned {tool_id}");
    own
}

fn full_runner_spawn(tool_id: &str, tool: RealTool, capability: &str, file: &str) -> Spawned {
    let [only]: [Spawned; 1] = full_runner_spawns(tool_id, tool, capability, file)
        .try_into()
        .expect("one spawn");
    only
}

/// The commands of the planned check steps, in run order.
fn planned_steps(
    tool_id: &str,
    tool: RealTool,
    capability: &str,
    file: &str,
    staged: Vec<(String, String)>,
) -> Vec<Command> {
    // The plan sees the tool's own files as staged names, as the full runner finds them in the scratch tree.
    let with_tool_files: Vec<(String, String)> = staged
        .into_iter()
        .chain(
            tool.tool_files
                .iter()
                .map(|pair| (pair.0.clone(), pair.0.clone())),
        )
        .collect();
    let backend = backend_for(tool_id, tool, recorded);
    let known = BTreeSet::from([file.to_owned()]);
    split_stage(
        &backend,
        tool_id,
        capability,
        vec![file.to_owned()],
        with_tool_files,
        &Surroundings {
            known: &known,
            resolves: &[],
            siblings: &[],
            sources: &case_sources(tool_id, file),
        },
    )
    .expect("split plan")
    .checks
    .into_iter()
    .map(|step| step.command)
    .collect()
}

fn planned_check(
    tool_id: &str,
    tool: RealTool,
    capability: &str,
    file: &str,
    staged: Vec<(String, String)>,
) -> Command {
    let [only]: [Command; 1] = planned_steps(tool_id, tool, capability, file, staged)
        .try_into()
        .expect("one check step");
    only
}

fn text_of(value: &OsStr) -> String {
    value.to_str().expect("UTF-8").to_owned()
}

fn nothing(_argv: &[OsString]) -> (String, String) {
    (String::new(), String::new())
}

fn qmllint_clean(argv: &[OsString]) -> (String, String) {
    let files: Vec<String> = argv
        .iter()
        .filter_map(|arg| arg.to_str())
        .filter(|arg| Path::new(arg).extension().is_some_and(|ext| ext == "qml"))
        .map(|arg| {
            format!(
                r#"{{"filename":"{}","success":true,"warnings":[]}}"#,
                arg.replace('\\', "\\\\")
            )
        })
        .collect();
    (
        format!(r#"{{"files":[{}],"revision":6}}"#, files.join(",")),
        String::new(),
    )
}

fn no_findings(_argv: &[OsString]) -> (String, String) {
    ("[]".to_owned(), String::new())
}

fn ansible_lint_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"ansible-lint"}},"results":[]}]}"#
            .to_owned(),
        String::new(),
    )
}

fn rubocop_clean(_argv: &[OsString]) -> (String, String) {
    (r#"{"files":[]}"#.to_owned(), String::new())
}

fn pmd_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"PMD"}},"results":[]}]}"#
            .to_owned(),
        String::new(),
    )
}

fn biome_clean(argv: &[OsString]) -> (String, String) {
    let command = if argv.iter().any(|arg| arg == "format") {
        "format"
    } else {
        "lint"
    };
    (
        serde_json::json!({ "command": command, "diagnostics": [] }).to_string(),
        String::new(),
    )
}

fn djlint_clean(_argv: &[OsString]) -> (String, String) {
    ("0 files would be updated.\n".to_owned(), String::new())
}

fn docstrfmt_clean(_argv: &[OsString]) -> (String, String) {
    (
        "1 file was checked.\nDone! \u{1f389}\n".to_owned(),
        String::new(),
    )
}

fn checkmake_clean(argv: &[OsString]) -> (String, String) {
    let config = argv
        .iter()
        .filter_map(|arg| arg.to_str())
        .find(|arg| arg.ends_with("checkmake.ini"))
        .map(|arg| arg.rsplit('=').next().unwrap_or(arg))
        .unwrap_or_default();
    (
        String::new(),
        format!("Using configuration file: {config:?}\n"),
    )
}

fn credo_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"issues":[]}"#.to_owned(),
        "dx-credo: {\"invalid\":[]}\n".to_owned(),
    )
}

fn redocly_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"totals":{"errors":0,"warnings":0},"problems":[]}"#.to_owned(),
        String::new(),
    )
}

fn tflint_clean(_argv: &[OsString]) -> (String, String) {
    (r#"{"issues":[],"errors":[]}"#.to_owned(), String::new())
}

/// `sqlfluff lint` reports each `.sql` file it was given as clean.
fn sqlfluff_clean(argv: &[OsString]) -> (String, String) {
    let entries: Vec<String> = argv
        .iter()
        .filter_map(|arg| arg.to_str())
        .filter(|arg| Path::new(arg).extension().is_some_and(|ext| ext == "sql"))
        .map(|file| format!(r#"{{"filepath":{file:?},"violations":[]}}"#))
        .collect();
    (format!("[{}]", entries.join(",")), String::new())
}

/// `terraform validate -json` reports a valid module; init and the preflight print nothing.
fn terraform_clean(argv: &[OsString]) -> (String, String) {
    let validate = argv.iter().any(|arg| arg == "validate");
    let out = if validate {
        r#"{"format_version":"1.0","valid":true,"error_count":0,"warning_count":0,"diagnostics":[]}"#
    } else {
        ""
    };
    (out.to_owned(), String::new())
}

fn phpcs_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"totals":{"errors":0,"warnings":0,"fixable":0},"files":[]}"#.to_owned(),
        String::new(),
    )
}

fn regal_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"violations":[],"summary":{"files_scanned":1,"files_failed":0,"num_violations":0}}"#
            .to_owned(),
        String::new(),
    )
}

fn bicep_clean(argv: &[OsString]) -> (String, String) {
    let lint = argv.iter().any(|arg| arg == "lint");
    (
        if lint {
            r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[]}]}"#
        } else {
            ""
        }
        .to_owned(),
        String::new(),
    )
}

fn dart_clean(argv: &[OsString]) -> (String, String) {
    let analyze = argv.iter().any(|arg| arg == "analyze");
    (
        if analyze {
            r#"{"version":1,"diagnostics":[]}"#
        } else {
            "Formatted 1 file (0 changed) in 0.01 seconds.\n"
        }
        .to_owned(),
        String::new(),
    )
}

fn phpstan_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"totals":{"errors":0,"file_errors":0},"files":[],"errors":[]}"#.to_owned(),
        String::new(),
    )
}

fn tombi_clean(argv: &[OsString]) -> (String, String) {
    let report = argv
        .iter()
        .position(|arg| arg == "--diagnostics-file")
        .and_then(|at| argv.get(at.saturating_add(1)));
    if let Some(path) = report {
        std::fs::write(path, "[]").expect("tombi report");
    }
    (String::new(), String::new())
}

fn cmakelint_clean(_argv: &[OsString]) -> (String, String) {
    (String::new(), "Total Errors: 0\n".to_owned())
}

fn psscriptanalyzer_clean(argv: &[OsString]) -> (String, String) {
    // One report that both the lint and the format grammar accept.
    (
        format!(
            r#"{{"files":[{{"path":{:?},"diagnostics":[],"formatted":true}}]}}"#,
            last_arg(argv)
        ),
        String::new(),
    )
}

fn spotbugs_clean(_argv: &[OsString]) -> (String, String) {
    (
        r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"SpotBugs"}},"results":[]}]}"#
            .to_owned(),
        String::new(),
    )
}

fn detekt_clean(argv: &[OsString]) -> (String, String) {
    let report = argv
        .iter()
        .filter_map(|arg| arg.to_str())
        .find_map(|arg| arg.strip_prefix("xml:"));
    if let Some(path) = report {
        std::fs::write(
            path,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n</checkstyle>\n",
        )
        .expect("detekt report");
    }
    (String::new(), String::new())
}

/// thrift lists every file it scanned on a clean run, and the full runner rejects a run that lists none.
fn thrift_clean(argv: &[OsString]) -> (String, String) {
    (
        format!("Scanning {} for includes\n", last_arg(argv)),
        String::new(),
    )
}

fn trivy_image_clean(_argv: &[OsString]) -> (String, String) {
    (r#"{"Results":[]}"#.to_owned(), String::new())
}

fn structure_test_clean(_argv: &[OsString]) -> (String, String) {
    (r#"{"Results":[]}"#.to_owned(), String::new())
}

fn kubeconform_clean(_argv: &[OsString]) -> (String, String) {
    (r#"{"resources":[]}"#.to_owned(), String::new())
}

fn vale_clean(_argv: &[OsString]) -> (String, String) {
    ("{}".to_owned(), String::new())
}

fn last_arg(argv: &[OsString]) -> String {
    argv.last().map(|arg| text_of(arg)).unwrap_or_default()
}

fn gplint_clean(argv: &[OsString]) -> (String, String) {
    (
        serde_json::json!([{ "errors": [], "filePath": last_arg(argv) }]).to_string(),
        String::new(),
    )
}

fn stylelint_clean(argv: &[OsString]) -> (String, String) {
    (
        serde_json::json!([{ "source": last_arg(argv), "warnings": [] }]).to_string(),
        String::new(),
    )
}

fn graphql_eslint_clean(argv: &[OsString]) -> (String, String) {
    (
        serde_json::json!([{ "filePath": last_arg(argv), "messages": [] }]).to_string(),
        String::new(),
    )
}

/// A path tool with its own runfiles laid out beside it, for the mode the shared table gives it.
fn helper_tool(root: &Path, name: &str) -> PathTool {
    let dir = root.join("path-tools").join(name);
    std::fs::create_dir_all(&dir).expect("path tool dir");
    let binary = dir.join(name);
    if super::super::tool_env::runfiles(name) == Runfiles::Own {
        std::fs::create_dir_all(dir.join(format!("{name}.runfiles"))).expect("runfiles tree");
    } else {
        std::fs::write(dir.join(format!("{name}.runfiles_manifest")), "").expect("manifest");
    }
    PathTool {
        args: vec!["lead".to_owned()],
        binary,
        name: name.to_owned(),
    }
}

/// The tool a case runs: toolchain tools keep their relative paths, and every runfiles case gets an absolute binary with its own runfiles laid out beside it.
/// Jars that hold a semanticdb member, as the full runner extracts them before a scalafix spawn.
fn fsharplint_files() -> Vec<(String, Vec<u8>)> {
    vec![
        (
            "dx-fsharplint/context.json".to_owned(),
            br#"{"defines":["DEBUG"],"langversion":"8.0","refs":["dx-fsharplint/ref/0-lib.dll"],"sources":["a/a.fs"]}"#.to_vec(),
        ),
        ("dx-fsharplint/ref/0-lib.dll".to_owned(), Vec::new()),
    ]
}

fn with_nested_sqlfluff(mut files: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    files.push((
        "db/.sqlfluff".to_owned(),
        b"[sqlfluff]\nmax_line_length = 80\n".to_vec(),
    ));
    files
}

fn scalafix_jars() -> Vec<(String, Vec<u8>)> {
    let mut writer = dx_archive_testing::RawZip::new();
    writer
        .add_file("META-INF/semanticdb/a/A.scala.semanticdb", b"db")
        .expect("semanticdb member");
    let jar = writer.finish().expect("jar");
    vec![
        ("dx-scalafix/aux/0-lib.jar".to_owned(), jar.clone()),
        ("dx-scalafix/owned/a.jar".to_owned(), jar),
    ]
}

fn case_tool(case: &Case, root: &Path) -> (RealTool, Option<PathBuf>) {
    let configured = RealTool {
        edition: case.edition.map(str::to_owned),
        ..case
            .config
            .map_or_else(plain_tool, |rel| bound_tool(rel, case_config(case.tool_id)))
    };
    let args = match case.tool_id {
        "trivy_image_config" | "container_structure_test" => {
            use std::fs;
            let layout = root.join("image-layout");
            fs::create_dir_all(layout.join("blobs").join("sha256")).expect("layout dir");
            let blob = |name: &str, text: String| {
                fs::write(layout.join("blobs").join("sha256").join(name), text).expect("blob");
            };
            let (config, manifest) = ("aa".repeat(32), "bb".repeat(32));
            blob(&config, "{}".to_owned());
            blob(
                &manifest,
                format!(r#"{{"config":{{"digest":"sha256:{config}"}},"layers":[]}}"#),
            );
            fs::write(
                layout.join("index.json"),
                format!(r#"{{"manifests":[{{"digest":"sha256:{manifest}"}}]}}"#),
            )
            .expect("layout index");
            let test = root.join("structure.yaml");
            fs::write(&test, "schemaVersion: 2.0.0\n").expect("structure test");
            let mut args = vec![text_of(layout.as_os_str())];
            if case.tool_id == "container_structure_test" {
                args.push(text_of(test.as_os_str()));
            }
            args
        }
        _ => configured.args,
    };
    let configured = RealTool {
        args,
        tool_files: match case.tool_id {
            "dialyzer" => vec![
                ("dx-dialyzer/aux/0/b.beam".to_owned(), Vec::new()),
                ("dx-dialyzer/owned/a.beam".to_owned(), Vec::new()),
                ("dx-dialyzer/pa/c.beam".to_owned(), Vec::new()),
                ("dx-dialyzer/plt/000-core.plt".to_owned(), Vec::new()),
            ],
            "fsharplint" => fsharplint_files(),
            "weeder" => vec![("weeder.hie/A.hie".to_owned(), Vec::new())],
            "zanuda" => vec![("dx-zanuda/impl/lib/a.ml.cmt".to_owned(), Vec::new())],
            "spotbugs" => vec![("dx-spotbugs/owned/a.jar".to_owned(), Vec::new())],
            "scalafix" => scalafix_jars(),
            // A nested config makes the plan merge it and write the result beside the files.
            "sqlfluff" => with_nested_sqlfluff(configured.tool_files),
            _ => configured.tool_files,
        },
        ..configured
    };
    let (binary, runfiles) = match case.key {
        RUNFILES_DIR => {
            let binary = root.join(case.tool_id).join(case.tool_id);
            let tree = root
                .join(case.tool_id)
                .join(format!("{}.runfiles", case.tool_id));
            std::fs::create_dir_all(&tree).expect("runfiles tree");
            (binary, Some(tree))
        }
        RUNFILES_MANIFEST_FILE => {
            let binary = root.join(case.tool_id).join(case.tool_id);
            let manifest = root
                .join(case.tool_id)
                .join(format!("{}.runfiles_manifest", case.tool_id));
            std::fs::create_dir_all(root.join(case.tool_id)).expect("tool dir");
            std::fs::write(&manifest, "").expect("runfiles manifest");
            (binary, Some(manifest))
        }
        _ if case.tool_id == "chktex" => (
            PathBuf::from("external/texlive/bin/x86_64-linux/chktex"),
            None,
        ),
        _ => (
            PathBuf::from(format!("external/{0}/{0}", case.tool_id)),
            None,
        ),
    };
    let path_tools = case
        .path_tools
        .iter()
        .map(|&name| helper_tool(root, name))
        .collect();
    (
        RealTool {
            binary,
            path_tools,
            ..configured
        },
        runfiles,
    )
}

/// What the plan's argv expands to for the case's file, the program first.
fn planned_argv(
    command: &Command,
    case: &Case,
    spawned_program: &Path,
    expand: &dyn Fn(&str) -> String,
) -> Vec<String> {
    let mut planned = vec![text_of(spawned_program.as_os_str())];
    for arg in command.argv.iter().skip(1) {
        if arg == FILES || arg == FILES_COMMA_JOINED {
            planned.push(expand(&text_of(
                staged_path(Path::new(SCRATCH), case.file).as_os_str(),
            )));
        } else {
            planned.push(expand(arg));
        }
    }
    planned
}

/// The wrapper scripts the plan's path tools write must be the ones the full runner wrote.
fn assert_wrappers(
    label: &str,
    command: &Command,
    case: &Case,
    root: &Path,
    exec_root: &Path,
    spawned_env: &mut Vec<(String, String)>,
) {
    let spawned_path = spawned_env.iter().position(|pair| pair.0 == "PATH");
    if case.path_tools.is_empty() || case.tool_id == "pkl_lsp" {
        assert_eq!(spawned_path, None, "{label} sets no PATH");
        return;
    }
    let at = spawned_path.unwrap_or_else(|| panic!("{label} sets PATH"));
    assert!(
        Path::new(&spawned_env.remove(at).1).ends_with(wrapper::PATH_TOOLS_DIR),
        "{label} PATH is the wrapper dir"
    );
    let planned_wrappers =
        root.join("planned")
            .join(format!("{}-{}", case.tool_id, case.path_tools.join("-")));
    std::fs::create_dir_all(&planned_wrappers).expect("planned wrappers");
    assert_eq!(
        command.path_tools.len(),
        case.path_tools.len(),
        "{label} path tools"
    );
    for helper in &command.path_tools {
        let binary = exec_root.join(&helper.binary);
        let vars: Vec<(String, String)> = launcher::runfiles_env(helper.runfiles, &binary)
            .iter()
            .map(|pair| (text_of(&pair.0), text_of(&pair.1)))
            .collect();
        wrapper::write_path_wrapper(
            &planned_wrappers,
            &helper.name,
            &text_of(binary.as_os_str()),
            &helper.args,
            &vars,
        )
        .expect("planned wrapper");
    }
    let mut planned_files: Vec<(String, String)> = std::fs::read_dir(&planned_wrappers)
        .expect("planned dir")
        .map(|entry| {
            let path = entry.expect("entry").path();
            (
                text_of(path.file_name().expect("name")),
                std::fs::read_to_string(&path).expect("wrapper"),
            )
        })
        .collect();
    planned_files.sort();
    let spawned_files = WRAPPERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(spawned_files, planned_files, "{label} path tool wrappers");
}

/// The dirs, copies and files the plan makes before the spawn must be the ones the full runner made.
fn assert_made(label: &str, case: &Case, command: &Command, expand: &dyn Fn(&str) -> String) {
    let made_dirs = DIRS.lock().unwrap_or_else(PoisonError::into_inner).clone();
    for dir in &command.make_dirs {
        assert!(
            made_dirs.contains(&PathBuf::from(expand(dir))),
            "{label} makes {dir} before the spawn: {made_dirs:?}"
        );
    }
    for tree in command.make_copies.iter().chain(&command.make_archives) {
        let target = PathBuf::from(expand(&tree.1));
        assert!(
            made_dirs.contains(&target)
                || target
                    .parent()
                    .is_some_and(|parent| made_dirs.contains(&parent.to_path_buf())),
            "{label} copies to {} before the spawn: {made_dirs:?}",
            tree.1
        );
        if tree.0.starts_with(SCRATCH) {
            let bound = case.config.map(|rel| format!("{SCRATCH}/{rel}"));
            assert_eq!(
                Some(&tree.0),
                bound.as_ref(),
                "{label} copies only the config exec stages"
            );
        } else {
            assert!(
                Path::new(&expand(&tree.0)).exists(),
                "{label} copies a path that exists: {}",
                tree.0
            );
        }
    }
    let configs = CONFIGS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    for row in &command.make_files {
        let path = &row.0;
        let content = &row.1;
        let at = PathBuf::from(expand(path));
        let seen = configs.iter().find(|pair| pair.0 == at);
        assert_eq!(
            seen.map(|pair| pair.1.as_str()),
            Some(expand(content).as_str()),
            "{label} {path}"
        );
    }
}

/// A command that asks exec for a short private temp dir is the one the full runner gives one; the dir's name differs per spawn, so only its shape is compared.
fn drop_short_tmp(
    tool_id: &str,
    label: &str,
    command: &Command,
    spawned_env: &mut Vec<(String, String)>,
    planned_env: &mut Vec<(String, String)>,
) {
    if !cfg!(unix) {
        return;
    }
    assert_eq!(
        command.short_tmp,
        super::super::tool_env::short_tmp(tool_id),
        "{label} short tmp"
    );
    if !command.short_tmp {
        return;
    }
    let temp_keys = ["TMPDIR", "TEMP", "TMP"];
    for key in temp_keys {
        let value = spawned_env
            .iter()
            .find(|pair| pair.0 == key)
            .unwrap_or_else(|| panic!("{label} sets {key}"));
        assert!(
            Path::new(&value.1)
                .file_name()
                .is_some_and(|name| text_of(name).starts_with(quality_exec::scratch::SHORT_PREFIX)),
            "{label} {key} is a short private dir: {}",
            value.1
        );
    }
    spawned_env.retain(|pair| !temp_keys.contains(&pair.0.as_str()));
    planned_env.retain(|pair| !temp_keys.contains(&pair.0.as_str()));
}

#[test]
fn split_commands_spawn_what_the_full_runner_spawns() {
    let _serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    let exec_root = std::env::current_dir().expect("exec root");
    let exec_root_text = text_of(exec_root.as_os_str());
    let root = dx_test_scratch::scratch("split-spawns").expect("scratch");
    for case in CASES {
        WRAPPERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        let tool_id = case.tool_id;
        let label = format!("{tool_id} {}", case.capability);
        let (planned_tool, runfiles) = case_tool(case, root.path());
        let steps = planned_steps(
            tool_id,
            planned_tool,
            case.capability,
            case.file,
            Vec::new(),
        );
        let (spawned_tool, _) = case_tool(case, root.path());
        *CLEAN_RUN.lock().unwrap_or_else(PoisonError::into_inner) = case.clean_run;
        let spawns = full_runner_spawns(tool_id, spawned_tool, case.capability, case.file);
        assert_eq!(steps.len(), spawns.len(), "{label} spawns one per step");
        for (command, (argv, cwd, env)) in steps.iter().zip(spawns) {
            let scratch: PathBuf = cwd
                .ancestors()
                .find(|dir| dir.join(&command.cwd) == cwd)
                .expect("cwd under the scratch root")
                .components()
                .collect();
            let scratch_text = text_of(scratch.as_os_str());
            let expand = |template: &str| expanded(template, &scratch_text, &exec_root_text);
            let program = exec_root.join(expand(&command.argv[0]));
            assert_eq!(
                command.resolve_program,
                resolves_launcher(tool_id),
                "{label} resolves its program"
            );
            let spawned_program = if command.resolve_program {
                std::fs::canonicalize(&program).unwrap_or_else(|_| program.clone())
            } else {
                program.clone()
            };
            let planned_argv = planned_argv(command, case, &spawned_program, &expand);
            let spawned_argv: Vec<String> = argv.iter().map(|arg| text_of(arg)).collect();
            assert_eq!(spawned_argv, planned_argv, "{label} argv");
            let mut planned_env: Vec<(String, String)> = command
                .env
                .iter()
                .map(|pair| (pair.0.clone(), expand(&pair.1)))
                .chain(
                    launcher::runfiles_env(command.runfiles, &program)
                        .iter()
                        .map(|pair| (text_of(&pair.0), text_of(&pair.1))),
                )
                .collect();
            let mut spawned_env: Vec<(String, String)> = env
                .iter()
                .map(|pair| (text_of(&pair.0), text_of(&pair.1)))
                .filter(|pair| {
                    !command
                        .inherit
                        .iter()
                        .any(|key| key.eq_ignore_ascii_case(&pair.0))
                })
                .collect();
            assert_wrappers(
                &label,
                command,
                case,
                root.path(),
                &exec_root,
                &mut spawned_env,
            );
            assert_made(&label, case, command, &expand);
            let planned_all = planned_env.clone();
            drop_short_tmp(tool_id, &label, command, &mut spawned_env, &mut planned_env);
            planned_env.sort();
            spawned_env.sort();
            assert_eq!(spawned_env, planned_env, "{label} env");
            let found = planned_all
                .iter()
                .find(|pair| pair.0 == case.key)
                .unwrap_or_else(|| panic!("{label} spawns with {}", case.key));
            if let Some(path) = runfiles.as_ref() {
                assert_eq!(found.1, text_of(path.as_os_str()), "{label} runfiles");
            }
        }
    }
}

#[test]
fn split_commands_name_the_dirs_and_files_their_tools_need() {
    let root = dx_test_scratch::scratch("split-made").expect("scratch");
    let mut by_tool: Vec<(&str, Command)> = Vec::new();
    for case in CASES
        .iter()
        .filter(|case| matches!(case.tool_id, "latexindent" | "phpstan"))
        .filter(|case| case.config.is_none())
    {
        let (tool, _) = case_tool(case, root.path());
        by_tool.push((
            case.tool_id,
            planned_check(case.tool_id, tool, case.capability, case.file, Vec::new()),
        ));
    }
    let made = |tool: &str| -> &Command {
        &by_tool
            .iter()
            .find(|pair| pair.0 == tool)
            .expect("planned")
            .1
    };
    let latex = made("latexindent");
    assert!(
        latex
            .make_dirs
            .contains(&format!("{SCRATCH}/.dx-latexindent")),
        "{latex:?}"
    );
    assert!(
        latex
            .make_dirs
            .contains(&format!("{SCRATCH}/dx-latexindent/home")),
        "{latex:?}"
    );
    let php = made("phpstan");
    assert!(
        php.make_dirs
            .contains(&format!("{SCRATCH}/.dx-phpstan/tmp")),
        "{php:?}"
    );
    let Some(config) = sole(&php.make_files) else {
        panic!("one generated config: {php:?}");
    };
    assert_eq!(config.0, format!("{SCRATCH}/.dx-phpstan/dx.neon"));
    assert!(
        config
            .1
            .contains(&format!("tmpDir: '{SCRATCH}/.dx-phpstan/tmp'")),
        "{}",
        config.1
    );
}

#[test]
fn staged_dependencies_reach_the_spawn_of_sorbet_and_phpstan() {
    let _serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    let root = dx_test_scratch::scratch("split-deps").expect("scratch");
    let staged = vec![
        ("dx-sorbet/dep/b/B.rb".to_owned(), "exec/b".to_owned()),
        ("dx-sorbet/dep/a/A.rbi".to_owned(), "exec/a".to_owned()),
    ];
    let case = CASES
        .iter()
        .find(|case| case.tool_id == "sorbet")
        .expect("sorbet case");
    let (tool, _) = case_tool(case, root.path());
    let command = planned_check("sorbet", tool, case.capability, case.file, staged.clone());
    let want: Vec<String> = vec![
        FILES.to_owned(),
        format!("{SCRATCH}/dx-sorbet/dep/a/A.rbi"),
        format!("{SCRATCH}/dx-sorbet/dep/b/B.rb"),
    ];
    let tail = &command.argv[command.argv.len() - 3..];
    assert_eq!(tail, want.as_slice(), "{:?}", command.argv);
    let (mut full, _) = case_tool(case, root.path());
    full.tool_files = staged
        .iter()
        .map(|pair| (pair.0.clone(), Vec::new()))
        .collect();
    *CLEAN_RUN.lock().unwrap_or_else(PoisonError::into_inner) = nothing;
    let (argv, cwd, _) = full_runner_spawn("sorbet", full, case.capability, case.file);
    let scratch: PathBuf = cwd
        .ancestors()
        .find(|dir| dir.join(&command.cwd) == cwd)
        .expect("scratch")
        .components()
        .collect();
    let scratch_text = text_of(scratch.as_os_str());
    let spawned: Vec<String> = argv[argv.len() - 3..]
        .iter()
        .map(|arg| text_of(arg))
        .collect();
    let planned: Vec<String> = want
        .iter()
        .map(|arg| {
            let arg = if arg == FILES {
                format!("{SCRATCH}/{}", case.file)
            } else {
                arg.clone()
            };
            expanded(&arg, &scratch_text, "")
        })
        .collect();
    assert_eq!(spawned, planned);
}

#[test]
fn bicep_plans_its_pinned_config_in_place_of_the_bound_one() {
    let root = dx_test_scratch::scratch("split-bicep").expect("scratch");
    let case = CASES
        .iter()
        .find(|case| case.tool_id == "bicep" && case.config.is_some())
        .expect("bicep case");
    let staged = vec![
        (
            "bicepconfig.json".to_owned(),
            "exec/bicepconfig.json".to_owned(),
        ),
        (
            "dx-bicep/home/.bicep/br/m.json".to_owned(),
            "exec/m.json".to_owned(),
        ),
    ];
    for (capability, steps) in [("format", 2usize), ("lint", 1usize)] {
        let (tool, _) = case_tool(case, root.path());
        let backend = backend_for("bicep", tool, recorded);
        let known = BTreeSet::from([case.file.to_owned()]);
        let stage = split_stage(
            &backend,
            "bicep",
            capability,
            vec![case.file.to_owned()],
            staged.clone(),
            &Surroundings {
                known: &known,
                resolves: &[],
                siblings: &[],
                sources: &[],
            },
        )
        .expect("split plan");
        assert_eq!(stage.checks.len(), steps, "{capability}");
        let pinned = format!("{SCRATCH}/bicepconfig.json");
        for step in &stage.checks {
            let Some(written) = sole(&step.command.make_files) else {
                panic!("one written config: {:?}", step.command.make_files);
            };
            assert_eq!(written.0, pinned);
            let config: serde_json::Value = serde_json::from_str(&written.1).expect("JSON");
            let cache = config["cacheRootDirectory"].as_str().expect("cache root");
            assert!(cache.starts_with(SCRATCH_JSON), "{cache}");
        }
        assert_eq!(
            stage.tool_files,
            vec![staged[1].clone()],
            "{capability} drops the bound config"
        );
    }
}

#[test]
fn bicep_passes_a_non_utf8_config_through_as_the_bound_file() {
    let root = dx_test_scratch::scratch("split-bicep-bytes").expect("scratch");
    let case = CASES
        .iter()
        .find(|case| case.tool_id == "bicep" && case.config.is_some())
        .expect("bicep case");
    let (plain, _) = case_tool(case, root.path());
    let tool = RealTool {
        tool_files: vec![("bicepconfig.json".to_owned(), vec![0xff, 0xfe, b'{', b'}'])],
        ..plain
    };
    let staged = vec![(
        "bicepconfig.json".to_owned(),
        "exec/bicepconfig.json".to_owned(),
    )];
    let backend = backend_for("bicep", tool, recorded);
    let known = BTreeSet::from([case.file.to_owned()]);
    let stage = split_stage(
        &backend,
        "bicep",
        "lint",
        vec![case.file.to_owned()],
        staged.clone(),
        &Surroundings {
            known: &known,
            resolves: &[],
            siblings: &[],
            sources: &[],
        },
    )
    .expect("split plan");
    for step in &stage.checks {
        assert!(
            step.command.make_files.is_empty(),
            "{:?}",
            step.command.make_files
        );
    }
    assert_eq!(stage.tool_files, staged);
}

/// The argv and working directory of every spawn of the tool's binary in the full runner and in the plan, with the plan's scratch token expanded to the scratch the full runner used.
fn widened_parity(
    case: &Case,
    make: &dyn Fn() -> RealTool,
    around: &Around<'_>,
) -> (Vec<Spawn2>, Vec<Spawn2>) {
    let _serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
    let tool = make();
    let tool_id = case.tool_id;
    let named = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|pair| (pair.0.to_owned(), pair.1.to_owned()))
            .collect()
    };
    *CLEAN_RUN.lock().unwrap_or_else(PoisonError::into_inner) = case.clean_run;
    let binary = tool.binary.clone();
    let backend = backend_for(tool_id, make(), recorded);
    backend
        .diagnose_with_resolve(
            tool_id,
            case.capability,
            &single(case.file, around.text),
            &named(around.siblings),
            &named(around.resolves),
        )
        .expect("clean check");
    let mut recorded_spawns = SPAWNED.lock().unwrap_or_else(PoisonError::into_inner);
    let (spawns, rest): (Vec<Spawned>, Vec<Spawned>) = recorded_spawns
        .drain(..)
        .partition(|run| Path::new(&run.0[0]).ends_with(&binary));
    *recorded_spawns = rest;
    drop(recorded_spawns);
    let ran = spawn_rows(&spawns);
    let names = |pairs: &[(&str, &str)]| -> Vec<String> {
        pairs.iter().map(|pair| pair.0.to_owned()).collect()
    };
    let (resolves, siblings) = (names(around.resolves), names(around.siblings));
    let known: BTreeSet<String> = resolves
        .iter()
        .chain(&siblings)
        .cloned()
        .chain([case.file.to_owned()])
        .collect();
    let staged = tool
        .tool_files
        .iter()
        .map(|pair| (pair.0.clone(), pair.0.clone()))
        .collect();
    let planned = split_stage(
        &backend_for(tool_id, make(), recorded),
        tool_id,
        case.capability,
        vec![case.file.to_owned()],
        staged,
        &Surroundings {
            known: &known,
            resolves: &resolves,
            siblings: &siblings,
            sources: &[FileInput {
                bytes: around.text.as_bytes().to_vec(),
                path: case.file.to_owned(),
            }],
        },
    )
    .expect("split plan");
    let exec_root_text = text_of(std::env::current_dir().expect("exec root").as_os_str());
    let expected = planned
        .checks
        .iter()
        .zip(&ran)
        .map(|(step, run)| {
            let cwd = &run.1;
            let scratch: PathBuf = cwd
                .ancestors()
                .find(|dir| dir.join(&step.command.cwd) == *cwd)
                .expect("cwd under the scratch root")
                .components()
                .collect();
            let scratch_text = text_of(scratch.as_os_str());
            let argv = step
                .command
                .argv
                .iter()
                .skip(1)
                .map(|arg| {
                    if arg == FILES {
                        text_of(staged_path(&scratch, case.file).as_os_str())
                    } else {
                        expanded(arg, &scratch_text, &exec_root_text)
                    }
                })
                .collect();
            (argv, cwd.clone())
        })
        .collect();
    assert_eq!(
        planned.checks.len(),
        ran.len(),
        "{tool_id} spawns one per step"
    );
    (ran, expected)
}

fn spawn_rows(spawns: &[Spawned]) -> Vec<Spawn2> {
    spawns
        .iter()
        .map(|row| {
            (
                row.0.iter().map(|arg| text_of(arg)).collect(),
                row.1.clone(),
            )
        })
        .collect()
}

fn without_program(spawns: Vec<Spawn2>) -> Vec<Spawn2> {
    spawns
        .into_iter()
        .map(|(argv, cwd)| (argv.into_iter().skip(1).collect(), cwd))
        .collect()
}

fn widened_case(tool_id: &str) -> &'static Case {
    CASES
        .iter()
        .find(|case| case.tool_id == tool_id && case.capability != "format")
        .expect("case")
}

#[test]
fn the_plan_and_the_full_runner_agree_on_taplo_stand_ins() {
    let case = widened_case("taplo");
    let root = dx_test_scratch::scratch("split-widened").expect("scratch");
    let schemas = br#"{"schemas":[{"schema":"s.json","url":"https://example.com/s.json"}]}"#;
    let make = || RealTool {
        tool_files: vec![
            ("dx-taplo-schemas/schemas.json".to_owned(), schemas.to_vec()),
            ("dx-taplo-schemas/s.json".to_owned(), b"{}".to_vec()),
        ],
        ..case_tool(case, root.path()).0
    };
    let around = Around {
        resolves: &[],
        siblings: &[],
        text: "#:schema https://example.com/s.json\na = 1\n",
    };
    let (ran, expected) = widened_parity(case, &make, &around);
    assert_eq!(without_program(ran.clone()), expected);
    assert!(
        ran.iter().any(|row| {
            let argv = &row.0;
            argv.iter()
                .any(|arg| arg.contains("dx-taplo-schemas") && arg.starts_with("file://"))
        }),
        "the stand-in is pinned: {ran:?}"
    );
}

#[test]
fn the_plan_and_the_full_runner_agree_on_cue_module_roots_from_resolves() {
    let case = widened_case("cue");
    let root = dx_test_scratch::scratch("split-widened").expect("scratch");
    let make = || case_tool(case, root.path()).0;
    let around = Around {
        resolves: &[("cue.mod/module.cue", "module: \"example.test\"\n")],
        siblings: &[],
        text: "package schema\n",
    };
    let (ran, expected) = widened_parity(case, &make, &around);
    assert_eq!(without_program(ran), expected);
    let bare = Around {
        resolves: &[],
        ..around
    };
    let (alone, _) = widened_parity(case, &make, &bare);
    assert_ne!(
        without_program(alone).first().map(|run| run.0.clone()),
        expected.first().map(|run| run.0.clone()),
        "the resolves decide the vet target"
    );
}

#[test]
fn the_plan_and_the_full_runner_agree_on_markdown_siblings() {
    let case = widened_case("markdown_check");
    let root = dx_test_scratch::scratch("split-widened").expect("scratch");
    let make = || case_tool(case, root.path()).0;
    let around = Around {
        resolves: &[],
        siblings: &[("docs/b.md", "# b\n")],
        text: "# a\n",
    };
    let (ran, expected) = widened_parity(case, &make, &around);
    assert_eq!(without_program(ran.clone()), expected);
    assert!(
        ran.iter()
            .any(|row| row.0.iter().any(|arg| arg.contains("b.md"))),
        "the sibling is named: {ran:?}"
    );
}

#[test]
fn staged_paths_join_one_component_at_a_time_as_the_scratch_does() {
    let scratch = dx_adapter_scratch();
    let placed = scratch
        .resolve(Path::new("lib/deep/a.ex"))
        .expect("resolve");
    assert_eq!(staged_path(scratch.root(), "lib/deep/a.ex"), placed);
    assert_eq!(
        staged_path(Path::new(""), "lib/deep/a.ex"),
        Path::new("lib").join("deep").join("a.ex"),
    );
}

fn dx_adapter_scratch() -> quality_commands::exec::Scratch {
    quality_commands::exec::Scratch::create(&std::env::temp_dir()).expect("scratch")
}
