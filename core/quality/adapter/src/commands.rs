use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::launch::{LaunchError, ResolvedTool};

const BUILDIFIER_CHECK_ARGS: &[&str] = &["--mode=check", "--format=json", "--lint=warn"];
const BUILDIFIER_CHECK_BARE_ARGS: &[&str] = &[
    "--mode=check",
    "--format=json",
    "--lint=warn",
    "--config=off",
];
const BUILDIFIER_FIX_ARGS: &[&str] = &["--mode=fix", "--lint=fix"];
const BUILDIFIER_FIX_BARE_ARGS: &[&str] = &["--mode=fix", "--lint=fix", "--config=off"];
const RUSTFMT_PREFIX: &str = "--edition";
const RUSTFMT_MIDDLE: &[&str] = &[
    "--color=never",
    "--config",
    "skip_children=true",
    "--config-path",
];
const RUSTFMT_CHECK_FLAG: &str = "--check";
const TAPLO_LINT_BASE: &[&str] = &["lint", "--colors=never", "--no-auto-config"];
const TAPLO_FORMAT_BASE: &[&str] = &["format", "--colors=never", "--no-auto-config"];
const TAPLO_FORMAT_CHECK_FLAG: &[&str] = &["--check"];
const TAPLO_CONFIG_FLAG: &str = "-c";
const TAPLO_SCHEMA_FLAG: &str = "--schema";
const TOMBI_REPORT_ARGS: &[&str] = &[
    "--offline",
    "--diagnostics-format",
    "json",
    "--diagnostics-file",
];
const TOMBI_FIX_ARGS: &[&str] = &["format", "--offline"];
const VALE_FIXED: &[&str] = &["--output=JSON", "--no-color", "--no-global", "--no-wrap"];
const LYCHEE_FIXED: &[&str] = &[
    "--offline",
    "--format",
    "json",
    "--no-progress",
    "--include-fragments",
    "--no-ignore",
];
const RUFF_CHECK_SUBCOMMAND: &str = "check";
const RUFF_FORMAT_SUBCOMMAND: &str = "format";
const RUFF_HERMETIC_TAIL: &[&str] = &["--no-cache", "--no-respect-gitignore"];
const RUFF_CHECK_TAIL: &[&str] = &["--output-format", "json"];
const RUFF_FIX_TAIL: &[&str] = &["--fix"];
/// Ruff marks some fixes unsafe because they can change behavior; they apply only with this flag.
const RUFF_UNSAFE_FIX_TAIL: &[&str] = &["--unsafe-fixes"];
const ANSIBLE_LINT_SAFE_FIX: &str = "--fix=yaml,key-order,jinja";
const ANSIBLE_LINT_UNSAFE_FIX: &str = "--fix=all";
const RUFF_FORMAT_CHECK_TAIL: &[&str] = &["--check", "--output-format", "json"];
/// Config discovery, the git ignore rules and the default excludes are all off, and
/// `--force-exclude` stays off: with it an explicit file under a directory such as `build/` is
/// skipped and reported clean.
const FORTITUDE_CHECK_TAIL: &[&str] = &[
    "--no-respect-gitignore",
    "--progress-bar",
    "off",
    "--output-format",
    "json",
];
/// The sentinel, then tab-separated fields; the message is last because upstream substitutes it
/// before `{type}` and `{name}`.
pub const DSCANNER_FORMAT: &str =
    "dx\t{filepath}\t{line}\t{column}\t{endLine}\t{endColumn}\t{type}\t{name}\t{message}";
const DSCANNER_CHECK_ARGS: &[&str] = &["--styleCheck", "--errorFormat", DSCANNER_FORMAT];
// dx_topiary takes only file arguments.
const TOPIARY_FIX_ARGS: &[&str] = &["--write"];
const TY_BASE: &[&str] = &[
    "check",
    "--output-format",
    "concise",
    "--no-progress",
    "--no-respect-ignore-files",
];
const PYDOCLINT_ARGS: &[&str] = &["--quiet"];
const BIOME_LINT_SUBCOMMAND: &str = "lint";
const BIOME_FORMAT_SUBCOMMAND: &str = "format";
const BIOME_BASE_TAIL: &[&str] = &["--reporter=json", "--colors=off"];
const BIOME_CONFIG_PATH_FLAG: &str = "--config-path";
const BIOME_LINT_TAIL: &[&str] = &["--error-on-warnings", "--vcs-enabled=false"];
const BIOME_FORMAT_FIX_TAIL: &[&str] = &["--write"];
const BIOME_LINT_FIX_TAIL: &[&str] = &["--write", "--vcs-enabled=false"];
const BIOME_UNSAFE_FIX_TAIL: &[&str] = &["--unsafe"];
const ESLINT_MIDDLE: &[&str] = &["-f", "json"];
const ESLINT_FIX_SUFFIX: &[&str] = &["-f", "json", "--fix"];
const PRETTIER_NO_EDITORCONFIG: &str = "--no-editorconfig";
const PRETTIER_CHECK_TAIL: &[&str] = &["--check"];
const PRETTIER_FIX_TAIL: &[&str] = &["--write"];
const REMARK_CHECK_TAIL: &[&str] = &["--check"];
const REMARK_FIX_TAIL: &[&str] = &["--write"];
const SCALAFMT_CHECK_PREFIX: &[&str] = &["--list"];
const SCALAFMT_EMPTY: &[&str] = &[];
const CSHARPIER_CHECK_PREFIX: &[&str] = &["check"];
const CSHARPIER_FIX_PREFIX: &[&str] = &["format", "--no-cache"];
const FANTOMAS_CHECK_ARGS: &[&str] = &["check", "--json"];
const FANTOMAS_FIX_ARGS: &[&str] = &[];
const GOFUMPT_CHECK_ARGS: &[&str] = &["-d"];
const GOFUMPT_FIX_ARGS: &[&str] = &["-w"];
const STATICCHECK_ARGS: &[&str] = &["-f", "json"];
const EMPTY_ARGS: &[&str] = &[];
const PSSCRIPTANALYZER_FORMAT_CHECK_ARGS: &[&str] = &["--format-check"];
const PSSCRIPTANALYZER_FORMAT_WRITE_ARGS: &[&str] = &["--format-write"];
const GOOGLE_JAVA_FORMAT_CHECK_ARGS: &[&str] = &["--dry-run", "--set-exit-if-changed"];
const GOOGLE_JAVA_FORMAT_FIX_ARGS: &[&str] = &["--replace"];
const KTFMT_CHECK_ARGS: &[&str] = &["--kotlinlang-style", "--dry-run", "--set-exit-if-changed"];
const KTFMT_FIX_ARGS: &[&str] = &["--kotlinlang-style"];
const PMD_PREFIX: &[&str] = &["check"];
const PMD_MIDDLE: &[&str] = &["--format", "sarif", "--rulesets"];
const DIALYZER_ARGS: &[&str] = &[
    "--no_check_plt",
    "--no_indentation",
    "--error_location",
    "column",
    "--fullpath",
    "-Wunmatched_returns",
    "-Wmissing_return",
    "-Wextra_return",
    "-Werror_handling",
    "-Wunderspecs",
];

const PHPCS_ARGS: &[&str] = &["--report=json", "-q", "--no-colors", "--no-cache"];
const LUALS_ARGS: &[&str] = &["--checklevel=Warning", "--check_format=json"];
/// `--no-config` keeps `sorbet/config` of the source tree out; no `--cache-dir` is given, so
/// nothing is written outside the work directory.
const SORBET_ARGS: &[&str] = &[
    "--no-config",
    "--color=never",
    "--no-error-sections",
    "--silence-dev-message",
];
const PHPSTAN_ARGS: &[&str] = &[
    "analyse",
    "--no-progress",
    "--no-interaction",
    "--error-format=json",
];
const BUF_LINT_ARGS: &[&str] = &["lint", "--error-format=json"];
const BUF_BUILD_ARGS: &[&str] = &["build", "--error-format=json", "-o"];
const BUF_BREAKING_ARGS: &[&str] = &["breaking", "--error-format=json"];
const BUF_AGAINST_FLAG: &str = "--against";
const BUF_FORMAT_CHECK_ARGS: &[&str] = &["format"];
const BUF_FORMAT_FIX_ARGS: &[&str] = &["format", "--write"];
const BUF_PATH_FLAG: &str = "--path";
const BUF_CONFIG_FLAG: &str = "--config";
const QMLFORMAT_CHECK_ARGS: &[&str] = &[];
const QMLFORMAT_FIX_ARGS: &[&str] = &["-i"];
const QMLLINT_ARGS: &[&str] = &["-W", "0", "--json", "-"];
const QMLLINT_IGNORE_SETTINGS: &str = "--ignore-settings";
const CUE_CHECK_ARGS: &[&str] = &["fmt", "--check", "--diff"];
const CUE_VET_ARGS: &[&str] = &["vet", "-c=false", "-E"];
const CUE_FIX_ARGS: &[&str] = &["fmt"];
const JSONNETFMT_CHECK_ARGS: &[&str] = &["--test"];
const JSONNETFMT_FIX_ARGS: &[&str] = &["-i"];
const TINYMIST_LINT_ARGS: &[&str] = &["lint"];
const TINYMIST_LINT_TAIL: &[&str] = &["--ignore-system-fonts", "--diagnostic-format", "short"];
const TYPSTYLE_CHECK_ARGS: &[&str] = &["--check"];
const TYPSTYLE_FIX_ARGS: &[&str] = &["-i"];
const LATEXINDENT_CHECK_ARGS: &[&str] = &["-k"];
const LATEXINDENT_FIX_ARGS: &[&str] = &["-w"];
const SELENE_CHECK_ARGS: &[&str] = &[
    "--display-style=json2",
    "--no-summary",
    "--no-exclude",
    "--color=Never",
    "--num-threads=1",
];
/// `top_file_license` wants an SPDX header on every file, which says nothing about the code.
const ZANUDA_CHECK_ARGS: &[&str] = &["-no-top_file_license", "-no-check-filesystem"];
const STYLUA_CHECK_ARGS: &[&str] = &["--no-editorconfig", "--check", "--output-format=json"];
const STYLUA_FIX_ARGS: &[&str] = &["--no-editorconfig"];
const STYLUA_CONFIG_FLAG: &str = "--config-path";
const NIXFMT_CHECK_ARGS: &[&str] = &["--check"];
const ORMOLU_CHECK_ARGS: &[&str] = &[
    "--mode",
    "check",
    "--no-cabal",
    "--no-dot-ormolu",
    "--color",
    "never",
];
const ORMOLU_FIX_ARGS: &[&str] = &[
    "--mode",
    "inplace",
    "--no-cabal",
    "--no-dot-ormolu",
    "--color",
    "never",
];
const PKL_CHECK_ARGS: &[&str] = &["format", "--diff-name-only"];
/// Offline, cache-free evaluation: only `pkl:` and `file:` modules load, so `package:` and
/// `https:` imports fail instead of reaching the network, and `--no-project` ignores any `PklProject`.
const PKL_EVAL_ARGS: &[&str] = &[
    "eval",
    "--no-cache",
    "--no-project",
    "--allowed-modules",
    "pkl:,file:",
    "--allowed-resources",
    "prop:,env:,file:",
];
/// Load-only evaluation of abstract modules: `-x 1` links imports and checks type names without
/// forcing values, which an abstract module leaves unset by design.
const PKL_LOAD_ONLY_ARGS: &[&str] = &[
    "eval",
    "--no-cache",
    "--no-project",
    "--allowed-modules",
    "pkl:,file:,repl:",
    "--allowed-resources",
    "prop:,env:,file:",
];
const PKL_FIX_ARGS: &[&str] = &["format", "-w"];
const BICEP_FORMAT_CHECK_ARGS: &[&str] = &["format", "--newline-kind", "LF", "--stdout"];
const BICEP_FORMAT_FIX_ARGS: &[&str] = &["format", "--newline-kind", "LF"];
const BICEP_BUILD_ARGS: &[&str] = &["build", "--no-restore", "--stdout"];
const BICEP_LINT_ARGS: &[&str] = &["lint", "--no-restore", "--diagnostics-format", "sarif"];
const OPA_FMT_CHECK_ARGS: &[&str] = &["fmt"];
const OPA_FMT_FIX_ARGS: &[&str] = &["fmt", "-w"];
const OPA_CHECK_ARGS: &[&str] = &["check", "--format", "json", "--max-errors=-1"];
const ZIG_AST_CHECK_ARGS: &[&str] = &["ast-check", "--color", "off"];
const ZIG_FMT_CHECK_ARGS: &[&str] = &["fmt", "--check", "--color", "off"];
const DART_FORMAT_CHECK_ARGS: &[&str] = &[
    "--suppress-analytics",
    "format",
    "--output=none",
    "--set-exit-if-changed",
];
const DART_FORMAT_FIX_ARGS: &[&str] = &["--suppress-analytics", "format", "--output=write"];
const JET_ARGS: &[&str] = &["--config"];
const JULIA_FORMAT_CHECK_ARGS: &[&str] = &["--check"];
const JULIA_FORMAT_FIX_ARGS: &[&str] = &["--apply"];
const PERLTIDY_NO_PROFILE: &str = "--noprofile";
const PERLTIDY_PROFILE: &str = "--profile=";
const PERLTIDY_CHECK_ARGS: &[&str] = &[
    "--standard-output",
    "--standard-error-output",
    "--output-line-ending=unix",
];
const PERLTIDY_FIX_ARGS: &[&str] = &[
    "-b",
    "-bext=/",
    "--standard-error-output",
    "--output-line-ending=unix",
];
/// The sentinel, then tab-separated fields; the message is last. `%g` and `%L` are the physical
/// file and line, so a `#line` directive cannot redirect a finding; `%c` is the visual column.
/// `Perl::Critic` expands the `\t` and `\n` escapes itself.
pub const PERLCRITIC_FORMAT: &str = r"dx\t%g\t%L\t%c\t%s\t%p\t%m\n";
const PERLCRITIC_OUTPUT_ARGS: &[&str] = &["--nocolor", "--quiet", "--verbose", PERLCRITIC_FORMAT];
/// Colon-separated fields: file, line, column, length, kind, number, message (last). `%c` is a
/// 1-based byte offset.
pub const CHKTEX_FORMAT: &str = "%f:%l:%c:%d:%k:%n:%m\n";
const CHKTEX_CHECK_ARGS: &[&str] = &["-q", "-I0", "-f", CHKTEX_FORMAT];
const SWIFT_FORMAT_CHECK_ARGS: &[&str] = &["format"];
const SWIFT_FORMAT_FIX_ARGS: &[&str] = &["format", "--in-place"];
const SWIFT_LINT_ARGS: &[&str] = &["lint", "--strict"];
const SWIFT_CONFIG_FLAG: &str = "--configuration";
const ERLFMT_CHECK_ARGS: &[&str] = &["--check"];
const ERLFMT_FIX_ARGS: &[&str] = &["--write"];
const MIX_FORMAT_CHECK_ARGS: &[&str] = &["--check-formatted"];
const MIX_DOT_FORMATTER: &str = "--dot-formatter";
const ZIG_FMT_FIX_ARGS: &[&str] = &["fmt", "--color", "off"];
const MODFMT_CHECK_ARGS: &[&str] = &["-c", "-l"];
const MODFMT_FIX_ARGS: &[&str] = &["-w"];
const TERRAFORM_CHECK_ARGS: &[&str] = &["fmt", "-check", "-no-color"];
const TERRAFORM_FIX_ARGS: &[&str] = &["fmt", "-no-color"];
const TERRAFORM_INIT_ARGS: &[&str] = &[
    "init",
    "-backend=false",
    "-input=false",
    "-no-color",
    "-json",
];
const TERRAFORM_VALIDATE_ARGS: &[&str] = &["validate", "-json", "-no-color"];
const YAMLFMT_CHECK_ARGS: &[&str] = &["-lint", "-q"];
const YAMLFMT_FIX_ARGS: &[&str] = &[];
const YAMLFMT_DEFAULT_ARGS: &[&str] = &["-formatter", "line_ending=lf"];
const YAMLFMT_DEFAULT_DOCUMENT_START_ARGS: &[&str] = &[
    "-formatter",
    "line_ending=lf",
    "-formatter",
    "include_document_start=true",
];
const YAMLFMT_DOCUMENT_START_ARGS: &[&str] = &["-formatter", "include_document_start=true"];
const SHFMT_CHECK_ARGS: &[&str] = &["-s", "-d"];
const SHFMT_FIX_ARGS: &[&str] = &["-s", "-w"];
const DJLINT_FORMAT_CHECK_ARGS: &[&str] = &["--check"];
const DJLINT_FORMAT_FIX_ARGS: &[&str] = &["--reformat", "--quiet"];
const DJLINT_CHECK_PREFIX: &[&str] = &[
    "--lint",
    "--quiet",
    "--linter-output-format",
    "{filename}:{line}: {code} {message}",
];
const DJLINT_PREFER_CONFIG: &[&str] = &["--prefer-configuration"];
/// The `-i` value names no real path, so gplint never reads a `.gplintignore` from its cwd.
const GPLINT_PREFIX: &[&str] = &["-f", "json", "-i", "dx-gplint-no-ignore"];
const STYLELINT_PREFIX: &[&str] = &["--formatter", "json"];
const RUBOCOP_ARGS: &[&str] = &["--format", "json", "--cache", "false"];
const RUBOCOP_FORMAT_CHECK_ARGS: &[&str] = &[
    "--format",
    "json",
    "--cache",
    "false",
    "--only",
    "Layout",
    "--display-only-correctable",
];
const RUBOCOP_FORMAT_FIX_ARGS: &[&str] = &["--fix-layout", "--cache", "false"];
const RUBOCOP_SAFE_FIX_ARGS: &[&str] = &["--autocorrect", "--cache", "false"];
const RUBOCOP_UNSAFE_FIX_ARGS: &[&str] = &["--autocorrect-all", "--cache", "false"];
const YAMLLINT_PREFIX: &[&str] = &["-f", "parsable"];
const SHELLCHECK_ARGS: &[&str] = &["--format=gcc"];
const SHELLCHECK_NORC: &[&str] = &["--norc"];
const CHECKMAKE_PREFIX: &[&str] = &["--debug", "--output", "json"];
const CHECKMAKE_TAIL: &[&str] = &["--"];
const CMAKELINT_TAIL: &[&str] = &["--"];
// `--no-cache`: gersemi otherwise keeps a cache under the home directory.
const GERSEMI_CHECK_PREFIX: &[&str] = &["--check", "--diff", "--no-cache", "--no-color", "-w", "1"];
const GERSEMI_FIX_PREFIX: &[&str] = &["-i", "--no-cache", "--no-color", "-w", "1"];
const GERSEMI_TAIL: &[&str] = &["--"];
// No `--diff`, no `--validate`, never `update`.
const MBAKE_CHECK_PREFIX: &[&str] = &["format", "--check"];
const MBAKE_FIX_PREFIX: &[&str] = &["format"];
// `--ignore-cache` and `--exclude` keep docstrfmt off the home directory and default globs.
const DOCSTRFMT_CHECK_PREFIX: &[&str] = &["--check", "--ignore-cache", "--exclude", "**/.dx-never"];
const DOCSTRFMT_FIX_PREFIX: &[&str] = &["--ignore-cache", "--exclude", "**/.dx-never"];
const REGAL_LINT_PREFIX: &[&str] = &[
    "lint",
    "--format",
    "json",
    "--no-color",
    "--fail-level",
    "warning",
];
const ACTIONLINT_PREFIX: &[&str] = &["-no-color", "-format", "{{json .}}", "--"];
const ZIZMOR_PREFIX: &[&str] = &[
    "--format",
    "json",
    "--offline",
    "--no-progress",
    "--no-config",
];
const HADOLINT_TAIL: &[&str] = &["--no-color", "-f", "json", "--"];
const ELVIS_TAIL: &[&str] = &["--output-format", "parsable", "rock"];
const TRIVY_CONFIG_PREFIX: &[&str] = &[
    "config",
    "--format",
    "json",
    "--exit-code",
    "0",
    "--quiet",
    "--skip-check-update",
    "--disable-telemetry",
    "--skip-version-check",
];
const TRIVY_IMAGE_CONFIG_PREFIX: &[&str] = &[
    "image",
    "--format",
    "json",
    "--exit-code",
    "0",
    "--quiet",
    "--skip-db-update",
    "--skip-check-update",
    "--offline-scan",
    "--disable-telemetry",
    "--skip-version-check",
    "--scanners",
    "secret",
    "--image-config-scanners",
    "misconfig,secret",
];
const CONTAINER_STRUCTURE_TEST_PREFIX: &[&str] =
    &["test", "--driver", "tar", "--output", "json", "--no-color"];
const END_OF_FLAGS: &[&str] = &["--"];
const DEADNIX_CHECK_ARGS: &[&str] = &["--fail", "-o", "json"];
const DEADNIX_FIX_ARGS: &[&str] = &["--edit", "--"];
const KEEP_SORTED_CHECK_ARGS: &[&str] = &["--mode", "lint"];
const KEEP_SORTED_FIX_ARGS: &[&str] = &["--mode", "fix"];
const TYPOS_CHECK_ARGS: &[&str] = &["--isolated", "--format", "json", "--"];
const TYPOS_FIX_ARGS: &[&str] = &[
    "--isolated",
    "--write-changes",
    "--no-check-filenames",
    "--format",
    "silent",
    "--",
];
const NOTEBOOK_OUTPUTS_CHECK_ARGS: &[&str] = &["outputs"];
const NOTEBOOK_OUTPUTS_FIX_ARGS: &[&str] = &["outputs", "--fix"];
const CLANG_FORMAT_CHECK_PREFIX: &[&str] = &["--dry-run", "--Werror"];
const CLANG_FORMAT_FIX_PREFIX: &[&str] = &["-i"];
const CLANG_TIDY_PREFIX: &[&str] = &["--quiet"];
const FSHARPLINT_CONFIG_FLAG: &[&str] = &["--config"];
const SCALAFIX_CHECK_FLAGS: &[&str] = &["--check", "--no-stale-semanticdb"];

const TAPLO_LINT_SCHEMA_REL: &str = "dx-taplo-lint/schema.json";

/// dx-private flag the Prettier shim strips: a bound config replaces dx's default options.
/// The shim owns `--config`, `--no-config` and `--ignore-path`, so dx never sends those.
pub const PRETTIER_DX_CONFIG: &str = "--dx-config=";

/// The problem cap passed to Redocly, far above any real report so totals stay comparable.
pub const REDOCLY_MAX_PROBLEMS: &str = "1000000";

/// The rules `sqlfluff format` applies; the format check lints with exactly these.
pub const SQLFLUFF_FORMAT_RULES: &str = "capitalisation,layout,ambiguous.union,convention.not_equal,convention.coalesce,convention.select_trailing_comma,convention.is_null,jinja.padding,structure.distinct";

/// The suffix of a kubeconform config file.
pub const KUBECONFORM_CONFIG_SUFFIX: &str = ".kubeconform.json";
const KUBECONFORM_CORE_TEMPLATE: &str = "{{.ResourceKind}}{{.KindSuffix}}.json";
const KUBECONFORM_CRD_TEMPLATE: &str = "{{.Group}}/{{.ResourceKind}}_{{.ResourceAPIVersion}}.json";

/// Maximum argv length one tool spawn may carry, in bytes and UTF-16 code units.
///
/// Windows refuses command lines past 32,767 characters while Linux allows megabytes, so
/// one conservative budget keeps every platform below its native limit.
pub const ARGV_BATCH_BUDGET: usize = 24_000;

/// Batch budget for a `.bat` or `.cmd` launcher, which cmd.exe re-parses under its 8,191 limit.
pub const LAUNCHER_BATCH_BUDGET: usize = 6_000;

/// cmd.exe command-line limit of 8,191 characters, less room for quoting.
pub const LAUNCHER_COMMAND_LINE_LIMIT: usize = 8_000;

/// `CreateProcess` command-line limit of 32,767 characters, less room for quoting.
pub const WINDOWS_COMMAND_LINE_LIMIT: usize = 32_000;

/// A command to run: its arguments and the directory it runs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// Program and arguments.
    pub argv: Vec<OsString>,
    /// Directory to run in, relative to the workspace.
    pub cwd_rel: String,
}

/// Scalafix inputs besides the binary and the files.
pub struct ScalafixContext<'a> {
    /// Compiled classes the semantic rules read.
    pub classpath: &'a [&'a Path],
    /// Scalafix config file.
    pub config: &'a Path,
    /// Root the scalafix paths are relative to.
    pub sourceroot: &'a Path,
}

/// F# compile inputs that fsharplint needs besides the binary and the files.
pub struct FsharplintContext<'a> {
    /// Source files the project compiles.
    pub compile: &'a [&'a Path],
    /// Compiler defines.
    pub defines: &'a [String],
    /// F# language version.
    pub langversion: &'a str,
    /// Assemblies the project references.
    pub refs: &'a [&'a Path],
}

/// Everything an ansible-lint invocation needs besides the binary and the files.
pub struct AnsibleLintContext<'a> {
    /// Collection roots staged for ansible-lint.
    pub collections: &'a [&'a Path],
    /// Ansible-lint config file.
    pub config: Option<&'a Path>,
    /// Project directory ansible-lint runs in.
    pub project_dir: &'a Path,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct KubeconformConfigFile {
    core_dir: String,
    crd_dir: String,
    kubernetes_version: String,
    #[serde(default)]
    skip_kinds: Vec<String>,
}

/// A parsed `<name>.kubeconform.json` with its schema directories resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KubeconformConfig {
    /// Directory of the core API schemas.
    pub core_dir: PathBuf,
    /// Directory of the CRD schemas.
    pub crd_dir: PathBuf,
    /// Kubernetes version to validate against.
    pub kubernetes_version: String,
    /// Resource kinds kubeconform skips.
    pub skip_kinds: Vec<String>,
}

/// How a tool carries its input files across the process boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgTransport {
    /// The files go on the command line, many to an invocation.
    Batched,
    /// The files go on the command line, one invocation per file.
    Single,
}

fn invocation(binary: &Path, args: &[&str], files: &[&Path], cwd_rel: &str) -> Invocation {
    let mut command_line = Vec::with_capacity(1 + args.len() + files.len());
    command_line.push(binary.as_os_str().to_owned());
    command_line.extend(args.iter().map(OsString::from));
    command_line.extend(files.iter().map(|path| path.as_os_str().to_owned()));
    Invocation {
        argv: command_line,
        cwd_rel: cwd_rel.to_owned(),
    }
}

fn assemble(_binary: &Path, head: Vec<OsString>, files: &[&Path], cwd_rel: &str) -> Invocation {
    let mut argv = head;
    argv.reserve(files.len());
    argv.extend(files.iter().map(|path| path.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: cwd_rel.to_owned(),
    }
}

fn fixed(binary: &Path, args: &[&str], files: &[&Path], cwd_rel: &str) -> Invocation {
    invocation(binary, args, files, cwd_rel)
}

fn optional_flag(
    binary: &Path,
    prefix: &[&str],
    flag: &str,
    config: Option<&Path>,
    suffix: &[&str],
    files: &[&Path],
    cwd_rel: &str,
) -> Invocation {
    let mut head = Vec::with_capacity(1 + prefix.len() + suffix.len() + 2);
    head.push(binary.as_os_str().to_owned());
    head.extend(prefix.iter().map(OsString::from));
    if let Some(path) = config {
        head.push(OsString::from(flag));
        head.push(path.as_os_str().to_owned());
    }
    head.extend(suffix.iter().map(OsString::from));
    assemble(binary, head, files, cwd_rel)
}

fn optional_joined(
    binary: &Path,
    prefix: &[&str],
    joined: &str,
    config: Option<&Path>,
    suffix: &[&str],
    files: &[&Path],
    cwd_rel: &str,
) -> Invocation {
    let mut head = Vec::with_capacity(1 + prefix.len() + suffix.len() + 1);
    head.push(binary.as_os_str().to_owned());
    head.extend(prefix.iter().map(OsString::from));
    if let Some(path) = config {
        head.push(OsString::from(format!(
            "{joined}{}",
            path.to_string_lossy()
        )));
    }
    head.extend(suffix.iter().map(OsString::from));
    assemble(binary, head, files, cwd_rel)
}

fn required_flag(
    binary: &Path,
    prefix: &[&str],
    flag: &str,
    config: &Path,
    suffix: &[&str],
    files: &[&Path],
    cwd_rel: &str,
) -> Invocation {
    let mut head = Vec::with_capacity(1 + prefix.len() + suffix.len() + 2);
    head.push(binary.as_os_str().to_owned());
    head.extend(prefix.iter().map(OsString::from));
    head.push(OsString::from(flag));
    head.push(config.as_os_str().to_owned());
    head.extend(suffix.iter().map(OsString::from));
    assemble(binary, head, files, cwd_rel)
}

fn cwd_invocation(
    binary: &Path,
    hinted: &[&str],
    bare: &[&str],
    files: &[&Path],
    config_dir_rel: Option<&str>,
) -> Invocation {
    match config_dir_rel {
        Some(dir) => invocation(binary, hinted, files, dir),
        None => invocation(binary, bare, files, ""),
    }
}

/// Returns the command that checks files with buildifier.
#[must_use]
pub fn buildifier_check(
    binary: &Path,
    files: &[&Path],
    config_dir_rel: Option<&str>,
) -> Invocation {
    cwd_invocation(
        binary,
        BUILDIFIER_CHECK_ARGS,
        BUILDIFIER_CHECK_BARE_ARGS,
        files,
        config_dir_rel,
    )
}

/// Returns the command that fixes files with buildifier.
#[must_use]
pub fn buildifier_fix(binary: &Path, files: &[&Path], config_dir_rel: Option<&str>) -> Invocation {
    cwd_invocation(
        binary,
        BUILDIFIER_FIX_ARGS,
        BUILDIFIER_FIX_BARE_ARGS,
        files,
        config_dir_rel,
    )
}

/// Returns the command that formats Rust files with rustfmt, or only checks them when `check` is set.
pub fn rustfmt(
    binary: &Path,
    files: &[&Path],
    config: &Path,
    edition: &str,
    check: bool,
) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from(RUSTFMT_PREFIX),
        OsString::from(edition),
    ];
    head.extend(RUSTFMT_MIDDLE.iter().map(OsString::from));
    head.push(config.as_os_str().to_owned());
    if check {
        head.push(OsString::from(RUSTFMT_CHECK_FLAG));
    }
    assemble(binary, head, files, "")
}

/// Checks TOML syntax with `--schema` naming the staged accept-all schema:
/// taplo 0.10 still fetches a `#:schema` directive under `--no-schema`, and
/// `--schema` is the only flag that replaces it.
#[must_use]
pub fn taplo_lint(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    scratch_root: &Path,
) -> Invocation {
    let schema = taplo_lint_schema_url(scratch_root);
    optional_flag(
        binary,
        TAPLO_LINT_BASE,
        TAPLO_CONFIG_FLAG,
        config,
        &[TAPLO_SCHEMA_FLAG, &schema],
        files,
        "",
    )
}

/// Keeps `scratch_root` verbatim so split plans can swap it for their
/// scratch token; URL parsing reads a drive path's `\` as `/`.
fn taplo_lint_schema_url(scratch_root: &Path) -> String {
    let path = scratch_root.join(TAPLO_LINT_SCHEMA_REL);
    let path = path.to_string_lossy();
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

/// Validates TOML against the schema each file names with `#:schema` or the
/// config's `[[rule]]` tables; no catalog is consulted.
#[must_use]
pub fn taplo_typecheck(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    schema: Option<&str>,
) -> Invocation {
    let pinned: Vec<&str> = schema
        .map(|url| vec![TAPLO_SCHEMA_FLAG, url])
        .unwrap_or_default();
    optional_flag(
        binary,
        TAPLO_LINT_BASE,
        TAPLO_CONFIG_FLAG,
        config,
        &pinned,
        files,
        "",
    )
}

/// Returns the command that formats TOML files with taplo, or only checks them when `check` is set.
pub fn taplo_format(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    check: bool,
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(TAPLO_FORMAT_BASE.iter().map(OsString::from));
    if check {
        head.extend(TAPLO_FORMAT_CHECK_FLAG.iter().map(OsString::from));
    }
    if let Some(path) = config {
        head.push(OsString::from(TAPLO_CONFIG_FLAG));
        head.push(path.as_os_str().to_owned());
    }
    assemble(binary, head, files, "")
}

/// Returns the command that lints TOML files with tombi.
#[must_use]
pub fn tombi_lint(
    binary: &Path,
    files: &[&Path],
    report: &Path,
    config_dir_rel: &str,
) -> Invocation {
    tombi_report(binary, &["lint"], files, report, config_dir_rel)
}

/// Returns the command that checks the format of files with tombi.
#[must_use]
pub fn tombi_format_check(
    binary: &Path,
    files: &[&Path],
    report: &Path,
    config_dir_rel: &str,
) -> Invocation {
    tombi_report(
        binary,
        &["format", "--check"],
        files,
        report,
        config_dir_rel,
    )
}

fn tombi_report(
    binary: &Path,
    command: &[&str],
    files: &[&Path],
    report: &Path,
    config_dir_rel: &str,
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(command.iter().map(OsString::from));
    head.extend(TOMBI_REPORT_ARGS.iter().map(OsString::from));
    head.push(report.as_os_str().to_owned());
    assemble(binary, head, files, config_dir_rel)
}

/// Returns the command that fixes files with tombi.
#[must_use]
pub fn tombi_fix(binary: &Path, files: &[&Path], config_dir_rel: &str) -> Invocation {
    fixed(binary, TOMBI_FIX_ARGS, files, config_dir_rel)
}

/// Returns the command that checks files with vale.
pub fn vale_check(binary: &Path, ini: &Path, files: &[&Path], ini_dir_rel: &str) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--config"),
        ini.as_os_str().to_owned(),
    ];
    head.extend(VALE_FIXED.iter().map(OsString::from));
    assemble(binary, head, files, ini_dir_rel)
}

/// Offline checks local paths and `#anchors`; online checks only `http` and `https` links.
/// Root-relative links resolve against `root`.
pub fn lychee_check(
    binary: &Path,
    files: &[&Path],
    root: &Path,
    online: bool,
    config: Option<&Path>,
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    if let Some(path) = config {
        head.push(OsString::from("--config"));
        head.push(path.as_os_str().to_owned());
    }
    head.extend(
        LYCHEE_FIXED
            .iter()
            .filter(|flag| !online || **flag != "--offline")
            .map(OsString::from),
    );
    if online {
        for scheme in ["http", "https"] {
            head.push(OsString::from("--scheme"));
            head.push(OsString::from(scheme));
        }
    }
    head.push(OsString::from("--root-dir"));
    head.push(root.as_os_str().to_owned());
    assemble(binary, head, files, "")
}

fn ruff_base(
    binary: &Path,
    subcommand: &str,
    config: Option<&Path>,
    files: &[&Path],
    dirs: Option<&str>,
) -> Vec<OsString> {
    let mut argv = vec![binary.as_os_str().to_owned(), OsString::from(subcommand)];
    if let Some(path) = config {
        argv.push(OsString::from("--config"));
        argv.push(path.as_os_str().to_owned());
    } else {
        argv.push(OsString::from("--isolated"));
        if let Some(list) = dirs
            .map(str::to_owned)
            .or_else(|| quality_exec::quoted_parent_dirs(files.iter().copied()))
        {
            argv.push(OsString::from("--config"));
            argv.push(OsString::from(format!("src = [{list}]")));
        }
    }
    argv.extend(RUFF_HERMETIC_TAIL.iter().map(OsString::from));
    argv
}

/// Returns the command that checks files with ruff.
pub fn ruff_check(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    dirs: Option<&str>,
    cwd_rel: &str,
) -> Invocation {
    let mut head = ruff_base(binary, RUFF_CHECK_SUBCOMMAND, config, files, dirs);
    head.extend(RUFF_CHECK_TAIL.iter().map(OsString::from));
    assemble(binary, head, files, cwd_rel)
}

/// Returns the command that fixes files with ruff.
pub fn ruff_fix(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    dirs: Option<&str>,
    cwd_rel: &str,
    unsafe_fixes: bool,
) -> Invocation {
    let mut head = ruff_base(binary, RUFF_CHECK_SUBCOMMAND, config, files, dirs);
    head.extend(RUFF_FIX_TAIL.iter().map(OsString::from));
    if unsafe_fixes {
        head.extend(RUFF_UNSAFE_FIX_TAIL.iter().map(OsString::from));
    }
    assemble(binary, head, files, cwd_rel)
}

/// Returns the command that checks the format of files with ruff.
pub fn ruff_format_check(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    dirs: Option<&str>,
    cwd_rel: &str,
) -> Invocation {
    let mut head = ruff_base(binary, RUFF_FORMAT_SUBCOMMAND, config, files, dirs);
    head.extend(RUFF_FORMAT_CHECK_TAIL.iter().map(OsString::from));
    assemble(binary, head, files, cwd_rel)
}

/// Returns the command that formats files with ruff.
#[must_use]
pub fn ruff_format_fix(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    dirs: Option<&str>,
    cwd_rel: &str,
) -> Invocation {
    let head = ruff_base(binary, RUFF_FORMAT_SUBCOMMAND, config, files, dirs);
    assemble(binary, head, files, cwd_rel)
}

/// Returns the command that checks files with ty.
pub fn ty_check(
    binary: &Path,
    files: &[&Path],
    search_paths: &[&Path],
    config: Option<&Path>,
) -> Invocation {
    let mut head = Vec::with_capacity(3 + TY_BASE.len() + 2 * search_paths.len());
    head.push(binary.as_os_str().to_owned());
    head.extend(TY_BASE.iter().map(OsString::from));
    if let Some(config) = config {
        head.push(OsString::from("--config-file"));
        head.push(config.as_os_str().to_owned());
    }
    for dir in search_paths {
        head.push(OsString::from("--extra-search-path"));
        head.push(dir.as_os_str().to_owned());
    }
    assemble(binary, head, files, "")
}

/// Returns the command that checks files with pydoclint.
#[must_use]
pub fn pydoclint_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        PYDOCLINT_ARGS,
        "--config",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Weeder reads every `.hie` file under the directory and reports unused declarations. Naming the
/// config keeps it from searching the cwd for `weeder.toml`.
#[must_use]
pub fn weeder_check(binary: &Path, config: &Path, hie_dir: &Path) -> Invocation {
    Invocation {
        argv: vec![
            binary.as_os_str().to_owned(),
            OsString::from("--config"),
            config.as_os_str().to_owned(),
            OsString::from("--hie-directory"),
            hie_dir.as_os_str().to_owned(),
        ],
        cwd_rel: String::new(),
    }
}

fn biome_base(binary: &Path, subcommand: &str, config_dir: &Path) -> Vec<OsString> {
    let mut head = vec![binary.as_os_str().to_owned(), OsString::from(subcommand)];
    head.extend(BIOME_BASE_TAIL.iter().map(OsString::from));
    head.push(OsString::from(BIOME_CONFIG_PATH_FLAG));
    head.push(config_dir.as_os_str().to_owned());
    head
}

/// Returns the command that lints files with biome.
pub fn biome_lint_check(binary: &Path, files: &[&Path], config_dir: &Path) -> Invocation {
    let mut head = biome_base(binary, BIOME_LINT_SUBCOMMAND, config_dir);
    head.extend(BIOME_LINT_TAIL.iter().map(OsString::from));
    assemble(binary, head, files, "")
}

/// Returns the command that checks the format of files with biome.
#[must_use]
pub fn biome_format_check(binary: &Path, files: &[&Path], config_dir: &Path) -> Invocation {
    let head = biome_base(binary, BIOME_FORMAT_SUBCOMMAND, config_dir);
    assemble(binary, head, files, "")
}

/// Returns the command that formats files with biome.
pub fn biome_format_fix(binary: &Path, files: &[&Path], config_dir: &Path) -> Invocation {
    let mut head = biome_base(binary, BIOME_FORMAT_SUBCOMMAND, config_dir);
    head.extend(BIOME_FORMAT_FIX_TAIL.iter().map(OsString::from));
    assemble(binary, head, files, "")
}

/// Returns the command that applies biome lint fixes to files.
pub fn biome_lint_fix(
    binary: &Path,
    files: &[&Path],
    config_dir: &Path,
    unsafe_fixes: bool,
) -> Invocation {
    let mut head = biome_base(binary, BIOME_LINT_SUBCOMMAND, config_dir);
    head.extend(BIOME_LINT_FIX_TAIL.iter().map(OsString::from));
    if unsafe_fixes {
        head.extend(BIOME_UNSAFE_FIX_TAIL.iter().map(OsString::from));
    }
    assemble(binary, head, files, "")
}

/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn eslint_check(
    launch: &ResolvedTool,
    files: &[&Path],
    config: &Path,
) -> Result<Invocation, LaunchError> {
    let mut args = vec![OsString::from("-c"), config.as_os_str().to_owned()];
    args.extend(ESLINT_MIDDLE.iter().map(OsString::from));
    launch.resolve(&args, files)
}

/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn eslint_fix(
    launch: &ResolvedTool,
    files: &[&Path],
    config: &Path,
) -> Result<Invocation, LaunchError> {
    let mut args = vec![OsString::from("-c"), config.as_os_str().to_owned()];
    args.extend(ESLINT_FIX_SUFFIX.iter().map(OsString::from));
    launch.resolve(&args, files)
}

fn prettier_args(config: Option<&Path>, tail: &[&str]) -> Vec<OsString> {
    let mut args = Vec::with_capacity(tail.len() + 2);
    if let Some(cfg) = config {
        let mut flag = OsString::from(PRETTIER_DX_CONFIG);
        flag.push(cfg.as_os_str());
        args.push(flag);
    }
    args.push(OsString::from(PRETTIER_NO_EDITORCONFIG));
    args.extend(tail.iter().map(OsString::from));
    args
}

/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn prettier_check(
    launch: &ResolvedTool,
    files: &[&Path],
    config: Option<&Path>,
) -> Result<Invocation, LaunchError> {
    launch.resolve(&prettier_args(config, PRETTIER_CHECK_TAIL), files)
}

/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn prettier_fix(
    launch: &ResolvedTool,
    files: &[&Path],
    config: Option<&Path>,
) -> Result<Invocation, LaunchError> {
    launch.resolve(&prettier_args(config, PRETTIER_FIX_TAIL), files)
}

fn remark_args(tail: &[&str], settings: Option<&Path>) -> Vec<OsString> {
    let mut args = Vec::with_capacity(2 + tail.len());
    if let Some(settings) = settings {
        args.push(OsString::from("--settings"));
        args.push(settings.as_os_str().to_owned());
    }
    args.extend(tail.iter().map(OsString::from));
    args
}

/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn remark_check(
    launch: &ResolvedTool,
    files: &[&Path],
    settings: Option<&Path>,
) -> Result<Invocation, LaunchError> {
    launch.resolve(&remark_args(REMARK_CHECK_TAIL, settings), files)
}

/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn remark_fix(
    launch: &ResolvedTool,
    files: &[&Path],
    settings: Option<&Path>,
) -> Result<Invocation, LaunchError> {
    launch.resolve(&remark_args(REMARK_FIX_TAIL, settings), files)
}

/// Returns the command that checks files with markdown.
#[must_use]
pub fn markdown_check(
    binary: &Path,
    sources: &[(&str, &Path)],
    siblings: &[(&str, &Path)],
    kinds: &[&str],
) -> Invocation {
    let mut argv = Vec::with_capacity(1 + 2 * (sources.len() + siblings.len() + kinds.len()));
    argv.push(binary.as_os_str().to_owned());
    for kind in kinds {
        argv.push(OsString::from("--kind"));
        argv.push(OsString::from(kind));
    }
    for pair in sources {
        let workspace = &pair.0;
        let absolute = &pair.1;
        argv.push(OsString::from("--source"));
        let mut mapping = OsString::from(workspace);
        mapping.push(OsString::from("="));
        mapping.push(absolute.as_os_str());
        argv.push(mapping);
    }
    for pair in siblings {
        let workspace = &pair.0;
        let absolute = &pair.1;
        argv.push(OsString::from("--sibling"));
        let mut mapping = OsString::from(workspace);
        mapping.push(OsString::from("="));
        mapping.push(absolute.as_os_str());
        argv.push(mapping);
    }
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// The scalafmt config with the dialect of the target's Scala version last, so it wins over
/// the dialect the shipped config sets for the default Scala version.
#[must_use]
pub fn scalafmt_dialect_config(bound: &[u8], dialect: &str) -> Vec<u8> {
    let mut out = bound.to_vec();
    if out.last().is_some_and(|byte| *byte != b'\n') {
        out.push(b'\n');
    }
    out.extend_from_slice(format!("runner.dialect = {dialect}\n").as_bytes());
    out
}

/// Returns the command that checks files with scalafmt.
#[must_use]
pub fn scalafmt_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        SCALAFMT_CHECK_PREFIX,
        "--config",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Returns the command that fixes files with scalafmt.
#[must_use]
pub fn scalafmt_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        SCALAFMT_EMPTY,
        "--config",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

fn scalafix_invocation(
    binary: &Path,
    files: &[&Path],
    context: &ScalafixContext<'_>,
    check: bool,
) -> Result<Invocation, std::env::JoinPathsError> {
    let mut head = vec![binary.as_os_str().to_owned()];
    if check {
        head.extend(SCALAFIX_CHECK_FLAGS.iter().map(OsString::from));
    }
    head.push(OsString::from("--config"));
    head.push(context.config.as_os_str().to_owned());
    head.push(OsString::from("--sourceroot"));
    head.push(context.sourceroot.as_os_str().to_owned());
    head.push(OsString::from("--classpath"));
    head.push(std::env::join_paths(context.classpath)?);
    // RemoveUnused refuses to run without a scalac option naming the unused warnings.
    head.push(OsString::from("--scalac-options"));
    head.push(OsString::from("-Wunused"));
    Ok(assemble(binary, head, files, ""))
}

/// # Errors
///
/// Returns an error when a path entry cannot be joined into the search path.
pub fn scalafix_check(
    binary: &Path,
    files: &[&Path],
    context: &ScalafixContext<'_>,
) -> Result<Invocation, std::env::JoinPathsError> {
    scalafix_invocation(binary, files, context, true)
}

/// # Errors
///
/// Returns an error when a path entry cannot be joined into the search path.
pub fn scalafix_fix(
    binary: &Path,
    files: &[&Path],
    context: &ScalafixContext<'_>,
) -> Result<Invocation, std::env::JoinPathsError> {
    scalafix_invocation(binary, files, context, false)
}

/// Returns the command that checks files with csharpier.
#[must_use]
pub fn csharpier_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        CSHARPIER_CHECK_PREFIX,
        "--config-path",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Returns the command that fixes files with csharpier.
#[must_use]
pub fn csharpier_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        CSHARPIER_FIX_PREFIX,
        "--config-path",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Returns the command that checks files with fantomas.
#[must_use]
pub fn fantomas_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, FANTOMAS_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with fantomas.
#[must_use]
pub fn fantomas_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, FANTOMAS_FIX_ARGS, files, "")
}

/// Returns the command that checks files with fsharplint.
pub fn fsharplint_check(
    binary: &Path,
    files: &[&Path],
    context: &FsharplintContext<'_>,
    config: Option<&Path>,
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    for source in context.compile {
        head.push(OsString::from("--compile"));
        head.push(source.as_os_str().to_owned());
    }
    for reference in context.refs {
        head.push(OsString::from("--ref"));
        head.push(reference.as_os_str().to_owned());
    }
    for define in context.defines {
        head.push(OsString::from("--define"));
        head.push(OsString::from(define));
    }
    if !context.langversion.is_empty() {
        head.push(OsString::from("--langversion"));
        head.push(OsString::from(context.langversion));
    }
    if let Some(cfg) = config {
        head.extend(FSHARPLINT_CONFIG_FLAG.iter().map(OsString::from));
        head.push(cfg.as_os_str().to_owned());
    }
    assemble(binary, head, files, "")
}

/// Returns the command that checks files with clang-format.
#[must_use]
pub fn clang_format_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_joined(
        binary,
        CLANG_FORMAT_CHECK_PREFIX,
        "--style=file:",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Returns the command that fixes files with clang-format.
#[must_use]
pub fn clang_format_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_joined(
        binary,
        CLANG_FORMAT_FIX_PREFIX,
        "--style=file:",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Returns the command that checks files with gofumpt.
#[must_use]
pub fn gofumpt_check(binary: &Path, files: &[&Path], lang: &str) -> Invocation {
    gofumpt(binary, GOFUMPT_CHECK_ARGS, files, lang)
}

/// Returns the command that fixes files with gofumpt.
#[must_use]
pub fn gofumpt_fix(binary: &Path, files: &[&Path], lang: &str) -> Invocation {
    gofumpt(binary, GOFUMPT_FIX_ARGS, files, lang)
}

/// Pins `-lang` so the sandboxed check and the in-place fix never fall back to Go module file discovery.
fn gofumpt(binary: &Path, args: &[&str], files: &[&Path], lang: &str) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from(format!("-lang={lang}")),
    ];
    head.extend(args.iter().map(OsString::from));
    assemble(binary, head, files, "")
}

/// Returns the command that checks files with clang-tidy.
pub fn clang_tidy_check(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    compile_commands_dir: Option<&Path>,
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(CLANG_TIDY_PREFIX.iter().map(OsString::from));
    if let Some(cfg) = config {
        head.push(OsString::from("--config-file"));
        head.push(cfg.as_os_str().to_owned());
    }
    if let Some(dir) = compile_commands_dir {
        head.push(OsString::from("-p"));
        head.push(dir.as_os_str().to_owned());
    }
    assemble(binary, head, files, "")
}

/// Returns the command that checks files with staticcheck.
#[must_use]
pub fn staticcheck_check(
    binary: &Path,
    files: &[&Path],
    config_dir_rel: Option<&str>,
) -> Invocation {
    cwd_invocation(
        binary,
        STATICCHECK_ARGS,
        STATICCHECK_ARGS,
        files,
        config_dir_rel,
    )
}

/// Returns the command that checks files with google-java-format.
#[must_use]
pub fn google_java_format_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, GOOGLE_JAVA_FORMAT_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with google-java-format.
#[must_use]
pub fn google_java_format_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, GOOGLE_JAVA_FORMAT_FIX_ARGS, files, "")
}

/// Returns the command that checks files with ktfmt.
#[must_use]
pub fn ktfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, KTFMT_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with ktfmt.
#[must_use]
pub fn ktfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, KTFMT_FIX_ARGS, files, "")
}

/// Returns the command that checks files with pmd.
pub fn pmd_check(binary: &Path, files: &[&Path], ruleset: &Path) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(PMD_PREFIX.iter().map(OsString::from));
    for file in files {
        head.push(OsString::from("--dir"));
        head.push(file.as_os_str().to_owned());
    }
    head.extend(PMD_MIDDLE.iter().map(OsString::from));
    head.push(ruleset.as_os_str().to_owned());
    Invocation {
        argv: head,
        cwd_rel: String::new(),
    }
}

/// # Errors
///
/// Returns an error when a path entry cannot be joined into the search path.
pub fn spotbugs_check(
    binary: &Path,
    files: &[&Path],
    auxiliary: &[&Path],
    plugins: &[&Path],
    effort: &str,
    exclude_filter: Option<&Path>,
) -> Result<Invocation, std::env::JoinPathsError> {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.push(OsString::from("-textui"));
    if !plugins.is_empty() {
        argv.push(OsString::from("-pluginList"));
        argv.push(std::env::join_paths(plugins)?);
    }
    argv.push(OsString::from(format!("-effort:{effort}")));
    if let Some(filter) = exclude_filter {
        argv.push(OsString::from("-low"));
        argv.push(OsString::from("-exclude"));
        argv.push(filter.as_os_str().to_owned());
    }
    argv.push(OsString::from("-sarif"));
    if !auxiliary.is_empty() {
        let joined = std::env::join_paths(auxiliary)?;
        argv.push(OsString::from("-auxclasspath"));
        argv.push(joined);
    }
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Ok(Invocation {
        argv,
        cwd_rel: String::new(),
    })
}

/// `dialyzer` over compiled beams against pre-built PLTs. The PLT is trusted as is
/// (`--no_check_plt`), and every beam listed in `input_list`, owned or auxiliary, is
/// analysed.
pub fn dialyzer_check(
    binary: &Path,
    code_dirs: &[&Path],
    plts: &[&Path],
    input_list: &Path,
) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    for dir in code_dirs {
        argv.push(OsString::from("-pa"));
        argv.push(dir.as_os_str().to_owned());
    }
    if !plts.is_empty() {
        argv.push(OsString::from("--plts"));
        argv.extend(plts.iter().map(|path| path.as_os_str().to_owned()));
    }
    argv.extend(DIALYZER_ARGS.iter().map(OsString::from));
    argv.push(OsString::from("--input_list_file"));
    argv.push(input_list.as_os_str().to_owned());
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// The `--input_list_file` contents for `dialyzer_check`: one beam path per line.
#[must_use]
pub fn dialyzer_input_list(beams: &[&Path]) -> String {
    let mut out = String::new();
    for beam in beams {
        out.push_str(&beam.display().to_string());
        out.push('\n');
    }
    out
}

/// `phpcs` over the owned sources, JSON on stdout. `standard` is a ruleset file or a bundled
/// standard name; it is always passed, so phpcs never searches the working directory for a
/// `phpcs.xml`.
pub fn phpcs_check(binary: &Path, standard: &OsStr, paths: &[&Path]) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.extend(PHPCS_ARGS.iter().map(OsString::from));
    let mut flag = OsString::from("--standard=");
    flag.push(standard);
    argv.push(flag);
    argv.push(OsString::from("--"));
    argv.extend(paths.iter().map(|path| path.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// `lua-language-server --check` over a workspace root; the JSON report goes to `report`.
/// The log and the generated meta files go below `work`, never into the install tree.
pub fn luals_check(
    binary: &Path,
    root: &Path,
    work: &Path,
    report: &Path,
    luarc: &Path,
) -> Invocation {
    let flag = |name: &str, path: &Path| {
        let mut arg = OsString::from(name);
        arg.push(path.as_os_str());
        arg
    };
    let mut argv = vec![binary.as_os_str().to_owned(), flag("--check=", root)];
    argv.extend(LUALS_ARGS.iter().map(OsString::from));
    argv.push(flag("--check_out_path=", report));
    argv.push(flag("--logpath=", &work.join("log")));
    argv.push(flag("--metapath=", &work.join("meta")));
    argv.push(flag("--configpath=", luarc));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// The generated `LuaLS` config. The bound settings (a flat `.luarc.json` object) come
/// first; the keys below always win: the Lua version, the library directory, no diagnostics
/// in libraries and the ignored staging directories.
#[must_use]
pub fn luals_luarc(
    consumer: &serde_json::Value,
    library: Option<&Path>,
    ignore_dirs: &[&str],
) -> String {
    let mut object = match *consumer {
        serde_json::Value::Object(ref map) => map.clone(),
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_)
        | serde_json::Value::Array(_) => serde_json::Map::new(),
    };
    object.remove("$schema");
    object.insert("runtime.version".to_owned(), "Lua 5.4".into());
    let libraries: Vec<serde_json::Value> = library
        .map(|dir| vec![dir.to_string_lossy().into_owned().into()])
        .unwrap_or_default();
    object.insert("workspace.library".to_owned(), libraries.into());
    object.insert("workspace.checkThirdParty".to_owned(), false.into());
    object.insert("diagnostics.libraryFiles".to_owned(), "Disable".into());
    object.insert("workspace.ignoreDir".to_owned(), ignore_dirs.into());
    object.insert(
        "runtime.path".to_owned(),
        vec!["?.lua", "?/init.lua"].into(),
    );
    serde_json::Value::Object(object).to_string()
}

/// `sorbet` over the owned sources and the staged dependency sources; the errors go to stderr.
pub fn sorbet_check(binary: &Path, paths: &[&Path]) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.extend(SORBET_ARGS.iter().map(OsString::from));
    argv.push(OsString::from("--"));
    argv.extend(paths.iter().map(|path| path.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// `phpstan analyse` over the owned sources with a generated config, JSON on stdout.
pub fn phpstan_check(
    binary: &Path,
    neon: &Path,
    autoload: Option<&Path>,
    paths: &[&Path],
) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.extend(PHPSTAN_ARGS.iter().map(OsString::from));
    argv.push(OsString::from("-c"));
    argv.push(neon.as_os_str().to_owned());
    if let Some(autoload) = autoload {
        argv.push(OsString::from("-a"));
        argv.push(autoload.as_os_str().to_owned());
    }
    argv.push(OsString::from("--"));
    argv.extend(paths.iter().map(|path| path.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// The generated `PHPStan` config, with single-quoted paths so a Windows path needs no escaping.
/// The consumer's, when there is one, is included first so the values below (the cache directory, the scan directories, one process) always win.
/// Without a consumer config the analysis runs at `level`, with the unused-public extension from
/// `extension` when it is staged.
#[must_use]
pub fn phpstan_neon(
    consumer: Option<&Path>,
    level: u8,
    tmp_dir: &Path,
    scan_dirs: &[&Path],
    extension: Option<&Path>,
) -> String {
    let quote = |path: &Path| {
        let text = path.to_string_lossy().replace('\'', "''");
        format!("'{text}'")
    };
    let extension = extension.filter(|_| consumer.is_none());
    let mut out = String::new();
    if let Some(consumer) = consumer {
        out.push_str("includes:\n    - ");
        out.push_str(&quote(consumer));
        out.push('\n');
    } else if let Some(dir) = extension {
        out.push_str("includes:\n    - ");
        out.push_str(&quote(
            &dir.join("unused-public")
                .join("config")
                .join("extension.neon"),
        ));
        out.push('\n');
    }
    out.push_str("parameters:\n");
    if extension.is_some() {
        out.push_str("    unused_public:\n        methods: true\n        constants: true\n        properties: true\n");
    }
    if consumer.is_none() {
        out.push_str("    level: ");
        out.push_str(&level.to_string());
        out.push('\n');
    }
    out.push_str("    tmpDir: ");
    out.push_str(&quote(tmp_dir));
    out.push('\n');
    if !scan_dirs.is_empty() {
        out.push_str("    scanDirectories:\n");
        for dir in scan_dirs {
            out.push_str("        - ");
            out.push_str(&quote(dir));
            out.push('\n');
        }
    }
    out.push_str("    parallel:\n        maximumNumberOfProcesses: 1\n");
    out
}

/// `--config` replaces detekt's own defaults; the XML report is the only write. Rules that
/// need type resolution only run when `--classpath` is given, so a target's compile classpath
/// and `--jvm-target` are passed whenever the caller knows them.
///
/// # Errors
///
/// Returns an error when a classpath entry cannot be joined into the search path.
pub fn detekt_check(
    binary: &Path,
    files: &[&Path],
    config: &Path,
    report: &Path,
    classpath: &[&Path],
    jvm_target: Option<&str>,
) -> Result<Invocation, std::env::JoinPathsError> {
    let mut report_arg = OsString::from("xml:");
    report_arg.push(report);
    let mut input = OsString::new();
    for (index, file) in files.iter().enumerate() {
        if index > 0 {
            input.push(",");
        }
        input.push(file);
    }
    let mut argv = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--config"),
        config.as_os_str().to_owned(),
        OsString::from("--report"),
        report_arg,
        OsString::from("--input"),
        input,
    ];
    if !classpath.is_empty() {
        argv.push(OsString::from("--classpath"));
        argv.push(std::env::join_paths(classpath)?);
    }
    if let Some(target) = jvm_target {
        argv.push(OsString::from("--jvm-target"));
        argv.push(OsString::from(target));
    }
    Ok(Invocation {
        argv,
        cwd_rel: String::new(),
    })
}

fn buf(
    binary: &Path,
    args: &[&str],
    config: Option<&Path>,
    root: &Path,
    files: &[&Path],
) -> Invocation {
    let mut command_line = Vec::with_capacity(4 + args.len() + 2 * files.len());
    command_line.push(binary.as_os_str().to_owned());
    command_line.extend(args.iter().map(OsString::from));
    if let Some(config) = config {
        command_line.push(OsString::from(BUF_CONFIG_FLAG));
        command_line.push(config.as_os_str().to_owned());
    }
    for file in files {
        command_line.push(OsString::from(BUF_PATH_FLAG));
        command_line.push(file.as_os_str().to_owned());
    }
    command_line.push(root.as_os_str().to_owned());
    Invocation {
        argv: command_line,
        cwd_rel: String::new(),
    }
}

/// Validates one schema with `capnp compile -o-`, which parses it and its
/// imports and writes a `CodeGeneratorRequest` to stdout only on success.
/// `rel_file` is relative to `root` and the run starts there, so the standard
/// import path is off and `root` is the only import root (`..` and absolute
/// imports cannot leave it).
#[must_use]
pub fn capnp_check(binary: &Path, rel_file: &Path, root: &Path) -> Invocation {
    Invocation {
        argv: vec![
            binary.as_os_str().to_owned(),
            OsString::from("compile"),
            OsString::from("--no-standard-import"),
            OsString::from("-I"),
            root.as_os_str().to_owned(),
            OsString::from("--src-prefix"),
            root.as_os_str().to_owned(),
            OsString::from("-o-"),
            rel_file.as_os_str().to_owned(),
        ],
        cwd_rel: String::new(),
    }
}

/// Validates one schema with `flatc -M --cpp --warnings-as-errors`, which parses
/// it, prints its dependency list and writes nothing. Includes resolve next to the schema
/// first, then under `root`.
#[must_use]
pub fn flatc_check(binary: &Path, file: &Path, root: &Path, out: &Path) -> Invocation {
    Invocation {
        argv: vec![
            binary.as_os_str().to_owned(),
            OsString::from("-M"),
            OsString::from("--cpp"),
            OsString::from("--warnings-as-errors"),
            OsString::from("-o"),
            out.as_os_str().to_owned(),
            OsString::from("-I"),
            root.as_os_str().to_owned(),
            file.as_os_str().to_owned(),
        ],
        cwd_rel: String::new(),
    }
}

/// Validates one schema with `thrift --gen json`, which parses it and its
/// includes and writes only under `out`. `-strict` is required: without it a
/// missing include is only a warning and the run would pass. `-v` makes the
/// compiler list every file it scans, which the runner checks against the
/// declared inputs, and `root` is the only include search path.
#[must_use]
pub fn thrift_check(binary: &Path, file: &Path, root: &Path, out: &Path) -> Invocation {
    Invocation {
        argv: vec![
            binary.as_os_str().to_owned(),
            OsString::from("-strict"),
            OsString::from("-v"),
            OsString::from("-I"),
            root.as_os_str().to_owned(),
            OsString::from("-out"),
            out.as_os_str().to_owned(),
            OsString::from("--gen"),
            OsString::from("json"),
            file.as_os_str().to_owned(),
        ],
        cwd_rel: String::new(),
    }
}

/// Checks one schema with avro-tools and writes only under `out`. An `.avdl`
/// runs `idl2schemata`. An `.avsc` runs `compile schema` over `deps` and then
/// the file; avro-tools needs absolute paths for both.
#[must_use]
pub fn avro_check(binary: &Path, file: &Path, deps: &[&Path], out: &Path) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    if file.extension().is_some_and(|ext| ext == "avdl") {
        argv.push(OsString::from("idl2schemata"));
    } else {
        argv.push(OsString::from("compile"));
        argv.push(OsString::from("schema"));
        argv.extend(deps.iter().map(|dep| dep.as_os_str().to_owned()));
    }
    argv.push(file.as_os_str().to_owned());
    argv.push(out.as_os_str().to_owned());
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// Returns the command that lints files with buf.
#[must_use]
pub fn buf_lint_check(
    binary: &Path,
    files: &[&Path],
    root: &Path,
    config: Option<&Path>,
) -> Invocation {
    buf(binary, BUF_LINT_ARGS, config, root, files)
}

/// Compiles the checked protos with `buf build`, which writes the image to
/// `out` and reports compile errors as JSON records.
pub fn buf_build_check(
    binary: &Path,
    files: &[&Path],
    root: &Path,
    config: Option<&Path>,
    out: &Path,
) -> Invocation {
    let mut args: Vec<OsString> = BUF_BUILD_ARGS.iter().map(OsString::from).collect();
    args.push(out.as_os_str().to_owned());
    let mut invocation = buf(binary, &[], config, root, files);
    invocation.argv.splice(1..1, args);
    invocation
}

/// Runs `buf breaking` on `root` against a base image built with
/// `buf build '.git#ref=<sha>' -o <image>`.
#[must_use]
pub fn buf_breaking_check(
    binary: &Path,
    against: &Path,
    root: &Path,
    config: Option<&Path>,
) -> Invocation {
    let mut invocation = buf(binary, BUF_BREAKING_ARGS, config, root, &[]);
    let at = invocation.argv.len() - 1;
    invocation.argv.insert(at, OsString::from(BUF_AGAINST_FLAG));
    invocation
        .argv
        .insert(at + 1, against.as_os_str().to_owned());
    invocation
}

/// Returns the command that checks the format of files with buf.
#[must_use]
pub fn buf_format_check(
    binary: &Path,
    files: &[&Path],
    root: &Path,
    config: Option<&Path>,
) -> Invocation {
    buf(binary, BUF_FORMAT_CHECK_ARGS, config, root, files)
}

/// Returns the command that formats files with buf.
#[must_use]
pub fn buf_format_fix(binary: &Path, files: &[&Path], root: &Path) -> Invocation {
    buf(binary, BUF_FORMAT_FIX_ARGS, None, root, files)
}

/// Returns the command that checks files with qmlformat.
#[must_use]
pub fn qmlformat_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(binary, QMLFORMAT_CHECK_ARGS, "-s", config, &[], files, "")
}

/// Returns the command that fixes files with qmlformat.
#[must_use]
pub fn qmlformat_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(binary, QMLFORMAT_FIX_ARGS, "-s", config, &[], files, "")
}

/// Returns the command that checks files with qmllint.
pub fn qmllint_check(
    binary: &Path,
    files: &[&Path],
    import_dirs: &[&Path],
    use_settings: bool,
) -> Invocation {
    let mut head = Vec::with_capacity(2 + QMLLINT_ARGS.len() + 2 * import_dirs.len());
    head.push(binary.as_os_str().to_owned());
    head.extend(QMLLINT_ARGS.iter().map(OsString::from));
    if !use_settings {
        head.push(OsString::from(QMLLINT_IGNORE_SETTINGS));
    }
    for dir in import_dirs {
        head.push(OsString::from("-I"));
        head.push(dir.as_os_str().to_owned());
    }
    assemble(binary, head, files, "")
}

/// Returns the command that checks files with cue.
#[must_use]
pub fn cue_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, CUE_CHECK_ARGS, files, "")
}

/// One vet of the files of a single package. Imports resolve from the module at `cwd_rel`.
/// `-c=false` keeps schema-only (non-concrete) packages from failing as incomplete.
#[must_use]
pub fn cue_vet(binary: &Path, files: &[&Path], cwd_rel: &str) -> Invocation {
    fixed(binary, CUE_VET_ARGS, files, cwd_rel)
}

/// Returns the command that fixes files with cue.
#[must_use]
pub fn cue_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, CUE_FIX_ARGS, files, "")
}

/// One batched lint. It prints nothing when every file is clean.
#[must_use]
pub fn jsonnet_lint_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, &[], files, "")
}

/// One batched lint over explicit free-form files. It prints `[]` when every file is clean.
/// Without a bound config `--isolated` keeps fortitude from reading any; fortitude rejects the
/// two flags together.
#[must_use]
pub fn fortitude_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    let prefix: &[&str] = if config.is_some() {
        &["check"]
    } else {
        &["check", "--isolated"]
    };
    optional_flag(
        binary,
        prefix,
        "--config",
        config,
        FORTITUDE_CHECK_TAIL,
        files,
        "",
    )
}

/// One batched style check over explicit files. Always `--config <config>`: without it D-Scanner
/// searches upward from the cwd for `dscanner.ini` and then needs `$HOME`, which the hermetic env
/// never sets.
#[must_use]
pub fn dscanner_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(DSCANNER_CHECK_ARGS.iter().map(OsString::from));
    head.push(OsString::from("--config"));
    head.push(config.as_os_str().to_owned());
    assemble(binary, head, files, "")
}

/// One batched well-formedness check. It prints nothing when every file is clean.
#[must_use]
pub fn xml_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, &[], files, "")
}

/// `dx_topiary` prints one unformatted path per line and exits 1.
#[must_use]
pub fn topiary_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, &[], files, "")
}

/// Returns the command that fixes files with topiary.
#[must_use]
pub fn topiary_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, TOPIARY_FIX_ARGS, files, "")
}

/// One batched run of the pkl-lsp server under `lsp_check`. `home` is a scratch directory the
/// server may write its caches to.
#[must_use]
pub fn pkl_lsp_check(
    lsp_check: &Path,
    java: &Path,
    jar: &Path,
    natives: &Path,
    home: &Path,
    files: &[&Path],
) -> Invocation {
    let mut user_home = OsString::from("-Duser.home=");
    user_home.push(home);
    let mut classpath = jar.as_os_str().to_owned();
    classpath.push(if cfg!(windows) { ";" } else { ":" });
    classpath.push(natives);
    let mut argv = vec![
        lsp_check.as_os_str().to_owned(),
        OsString::from("--language-id"),
        OsString::from("pkl"),
        OsString::from("--"),
        java.as_os_str().to_owned(),
        user_home,
        OsString::from("--enable-native-access=ALL-UNNAMED"),
        OsString::from("-cp"),
        classpath,
        OsString::from("org.pkl.lsp.cli.Main"),
        OsString::from("--"),
    ];
    argv.extend(files.iter().map(|path| path.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// Returns the command that checks files with jsonnetfmt.
#[must_use]
pub fn jsonnetfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, JSONNETFMT_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with jsonnetfmt.
#[must_use]
pub fn jsonnetfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, JSONNETFMT_FIX_ARGS, files, "")
}

/// `tinymist lint` takes one file; `root` is where it resolves imports and includes.
pub fn tinymist_lint(binary: &Path, root: &Path, file: &Path) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(TINYMIST_LINT_ARGS.iter().map(OsString::from));
    head.push(OsString::from("--root"));
    head.push(root.as_os_str().to_owned());
    head.extend(TINYMIST_LINT_TAIL.iter().map(OsString::from));
    assemble(binary, head, &[file], "")
}

/// `typstyle --check`; no `-q`, which would hide the `Would reformat` lines.
#[must_use]
pub fn typstyle_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, TYPSTYLE_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with typstyle.
#[must_use]
pub fn typstyle_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, TYPSTYLE_FIX_ARGS, files, "")
}

/// `chktex` on one file in the fixed colon-separated format. It never writes.
#[must_use]
pub fn chktex_check(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, CHKTEX_CHECK_ARGS, &[file], "")
}

/// `latexindent -k` on one file. The log and the backups go to `cruft` (an absolute directory in
/// the scratch tree) so nothing lands next to the source. The config is passed as `-l=<file>`
/// only when bound: a bare `-l` would auto-load a `localSettings.yaml` from the source directory.
#[must_use]
pub fn latexindent_check(
    binary: &Path,
    file: &Path,
    cruft: &Path,
    config: Option<&Path>,
) -> Invocation {
    latexindent_invocation(binary, LATEXINDENT_CHECK_ARGS, file, cruft, config)
}

/// `latexindent -w` on one file; the backup `.bak` goes to `cruft`.
#[must_use]
pub fn latexindent_fix(
    binary: &Path,
    file: &Path,
    cruft: &Path,
    config: Option<&Path>,
) -> Invocation {
    latexindent_invocation(binary, LATEXINDENT_FIX_ARGS, file, cruft, config)
}

fn latexindent_invocation(
    binary: &Path,
    mode: &[&str],
    file: &Path,
    cruft: &Path,
    config: Option<&Path>,
) -> Invocation {
    let mut argv: Vec<OsString> = vec![binary.as_os_str().to_owned()];
    argv.extend(mode.iter().map(OsString::from));
    argv.push(flag_value("-g=", &cruft.join("indent.log")));
    let mut dir = cruft.as_os_str().to_owned();
    dir.push("/");
    let mut cruft_flag = OsString::from("-c=");
    cruft_flag.push(dir);
    argv.push(cruft_flag);
    if let Some(path) = config {
        argv.push(flag_value("-l=", path));
    }
    argv.push(file.as_os_str().to_owned());
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

fn flag_value(flag: &str, path: &Path) -> OsString {
    let mut value = OsString::from(flag);
    value.push(path.as_os_str());
    value
}

/// `zig ast-check` takes exactly one file per process.
#[must_use]
pub fn zig_ast_check(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, ZIG_AST_CHECK_ARGS, &[file], "")
}

/// `swift-format format` takes one file here and writes the formatted text to stdout.
#[must_use]
pub fn swift_format_check(binary: &Path, file: &Path, config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        SWIFT_FORMAT_CHECK_ARGS,
        SWIFT_CONFIG_FLAG,
        config,
        &[],
        &[file],
        "",
    )
}

/// Returns the command that fixes files with swift-format.
#[must_use]
pub fn swift_format_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        SWIFT_FORMAT_FIX_ARGS,
        SWIFT_CONFIG_FLAG,
        config,
        &[],
        files,
        "",
    )
}

/// One batched lint; `--strict` makes every finding exit 1.
#[must_use]
pub fn swift_lint(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        SWIFT_LINT_ARGS,
        SWIFT_CONFIG_FLAG,
        config,
        &[],
        files,
        "",
    )
}

/// Returns the command that checks files with zig-fmt.
#[must_use]
pub fn zig_fmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ZIG_FMT_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with zig-fmt.
#[must_use]
pub fn zig_fmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ZIG_FMT_FIX_ARGS, files, "")
}

/// `dart format` reads each file's language version from the `.dart_tool/package_config.json`
/// staged at the scratch root, and `formatter:` options from the `analysis_options.yaml` beside it.
#[must_use]
pub fn dart_format_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, DART_FORMAT_CHECK_ARGS, files, "")
}

/// One analyzer run over the options file and the sources, all absolute. The options file is
/// listed so a broken `include:` or unknown lint surfaces, and `--cache` keeps the analyzer off
/// the (unset) HOME.
#[must_use]
pub fn dart_analyze(
    binary: &Path,
    cache_dir: &Path,
    options: &Path,
    files: &[&Path],
) -> Invocation {
    let mut argv = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--suppress-analytics"),
        OsString::from("analyze"),
        OsString::from("--format=json"),
        OsString::from(format!("--cache={}", cache_dir.display())),
        options.as_os_str().to_owned(),
    ];
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// Returns the command that fixes files with dart format.
#[must_use]
pub fn dart_format_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, DART_FORMAT_FIX_ARGS, files, "")
}

/// `jet.jl --config CONFIG --scratch DIR --report OUT`; the report is the only write.
pub fn jet_check(binary: &Path, config: &Path, scratch: &Path, report: &Path) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.extend(JET_ARGS.iter().map(OsString::from));
    argv.push(config.as_os_str().to_owned());
    argv.push(OsString::from("--scratch"));
    argv.push(scratch.as_os_str().to_owned());
    argv.push(OsString::from("--report"));
    argv.push(report.as_os_str().to_owned());
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// `lint.jl --scratch DIR --report OUT --config JuliaLint.toml FILE...`; the report is the only write.
#[must_use]
pub fn julialint_check(
    binary: &Path,
    scratch: &Path,
    report: &Path,
    config: &Path,
    files: &[&Path],
) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.push(OsString::from("--scratch"));
    argv.push(scratch.as_os_str().to_owned());
    argv.push(OsString::from("--report"));
    argv.push(report.as_os_str().to_owned());
    argv.push(OsString::from("--config"));
    argv.push(config.as_os_str().to_owned());
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// Returns the command that checks files with julia format.
#[must_use]
pub fn julia_format_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, JULIA_FORMAT_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with julia format.
#[must_use]
pub fn julia_format_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, JULIA_FORMAT_FIX_ARGS, files, "")
}

/// perltidy `--standard-output` takes one file and writes the formatted text to stdout.
#[must_use]
pub fn perltidy_check(binary: &Path, file: &Path, config: Option<&Path>) -> Invocation {
    perltidy(binary, PERLTIDY_CHECK_ARGS, &[file], config)
}

/// `-b -bext=/` rewrites in place without a backup; `-se` keeps `.ERR` files from appearing.
#[must_use]
pub fn perltidy_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    perltidy(binary, PERLTIDY_FIX_ARGS, files, config)
}

/// The bound profile, or `--noprofile`, comes first: perltidy otherwise reads `~/.perltidyrc`,
/// `./.perltidyrc` and `$PERLTIDY`.
fn perltidy(binary: &Path, args: &[&str], files: &[&Path], config: Option<&Path>) -> Invocation {
    let profile = match config {
        Some(path) => OsString::from(format!("{PERLTIDY_PROFILE}{}", path.to_string_lossy())),
        None => OsString::from(PERLTIDY_NO_PROFILE),
    };
    let mut head = vec![binary.as_os_str().to_owned(), profile];
    head.extend(args.iter().map(OsString::from));
    assemble(binary, head, files, "")
}

/// One batched check under the bound profile, which also stops user profiles loading.
#[must_use]
pub fn perlcritic_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--profile"),
        config.as_os_str().to_owned(),
    ];
    head.extend(PERLCRITIC_OUTPUT_ARGS.iter().map(OsString::from));
    assemble(binary, head, files, "")
}

/// Returns the command that checks files with erlfmt.
#[must_use]
pub fn erlfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ERLFMT_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with erlfmt.
#[must_use]
pub fn erlfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ERLFMT_FIX_ARGS, files, "")
}

/// Always `--config-file <config>`: Credo otherwise reads `.credo.exs` from every parent
/// directory. The dx driver adds `--format json` and picks the exit code.
#[must_use]
pub fn credo_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    let mut argv = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--config-file"),
        config.as_os_str().to_owned(),
    ];
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// Always `--config <config>`: elvis checks only the files its config globs match, from the cwd.
#[must_use]
pub fn elvis_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        EMPTY_ARGS,
        "--config",
        Some(config),
        ELVIS_TAIL,
        files,
        "",
    )
}

/// `--dot-formatter` names the bound file, so mix never reads a `.formatter.exs` of its own.
#[must_use]
pub fn mix_format_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    mix_format(binary, MIX_FORMAT_CHECK_ARGS, files, config)
}

/// Returns the command that fixes files with mix format.
#[must_use]
pub fn mix_format_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    mix_format(binary, &[], files, config)
}

fn mix_format(binary: &Path, args: &[&str], files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        args,
        MIX_DOT_FORMATTER,
        config,
        EMPTY_ARGS,
        files,
        "",
    )
}

/// Explicit owned `.nix` paths only: the default RFC style at width 100, no `--follow-symlinks`
/// (which would write through a link into the source tree) and no style flags.
#[must_use]
pub fn nixfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, NIXFMT_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with nixfmt.
#[must_use]
pub fn nixfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, &[], files, "")
}

/// Returns the command that checks files with ormolu.
#[must_use]
pub fn ormolu_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ORMOLU_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with ormolu.
#[must_use]
pub fn ormolu_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ORMOLU_FIX_ARGS, files, "")
}

/// Returns the command that checks files with pkl.
#[must_use]
pub fn pkl_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, PKL_CHECK_ARGS, files, "")
}

/// One evaluation of a single module with file access limited to `root`. Only stderr carries
/// findings. `load_only` evaluates the constant `1` instead of rendering the module.
pub fn pkl_eval(binary: &Path, module: &Path, root: &Path, load_only: bool) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    let args = if load_only {
        PKL_LOAD_ONLY_ARGS
    } else {
        PKL_EVAL_ARGS
    };
    head.extend(args.iter().map(OsString::from));
    head.push(OsString::from("--root-dir"));
    head.push(root.as_os_str().to_owned());
    if load_only {
        head.push(OsString::from("-x"));
        head.push(OsString::from("1"));
    }
    assemble(binary, head, &[module], "")
}

/// Returns the command that fixes files with pkl.
#[must_use]
pub fn pkl_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, PKL_FIX_ARGS, files, "")
}

/// Returns the command that checks files with opa-fmt.
#[must_use]
pub fn opa_fmt_check(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, OPA_FMT_CHECK_ARGS, &[file], "")
}

/// Returns the command that fixes files with opa-fmt.
#[must_use]
pub fn opa_fmt_fix(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, OPA_FMT_FIX_ARGS, &[file], "")
}

/// Returns the command that checks files with opa.
#[must_use]
pub fn opa_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, OPA_CHECK_ARGS, files, "")
}

/// Check-only: selene has no autofix. `--no-exclude` because the runner stages only files it
/// means to lint; `--config` is optional so selene otherwise looks in the scratch root.
#[must_use]
pub fn selene_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        SELENE_CHECK_ARGS,
        "--config",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Check-only: zanuda reads the typed trees (`.cmt`/`.cmti`) named by `list`, one
/// `impl|intf<TAB>source<TAB>cmt` line each, and writes its findings to `out` as rdjsonl.
pub fn zanuda_check(binary: &Path, list: &Path, out: &Path, disabled: &[&str]) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.push(OsString::from("-cmt-list"));
    argv.push(list.as_os_str().to_owned());
    argv.extend(ZANUDA_CHECK_ARGS.iter().map(OsString::from));
    argv.extend(
        disabled
            .iter()
            .map(|lint| OsString::from(format!("-no-{lint}"))),
    );
    argv.push(OsString::from("-ordjsonl"));
    argv.push(out.as_os_str().to_owned());
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// Returns the command that checks files with stylua.
#[must_use]
pub fn stylua_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        STYLUA_CHECK_ARGS,
        STYLUA_CONFIG_FLAG,
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Always `--config <config>`: gersemi otherwise searches upward from each file for a `.gersemirc`.
#[must_use]
pub fn gersemi_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        GERSEMI_CHECK_PREFIX,
        "--config",
        Some(config),
        GERSEMI_TAIL,
        files,
        "",
    )
}

/// Returns the command that fixes files with gersemi.
#[must_use]
pub fn gersemi_fix(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        GERSEMI_FIX_PREFIX,
        "--config",
        Some(config),
        GERSEMI_TAIL,
        files,
        "",
    )
}

/// Always `--config <config>`: mbake otherwise reads `~/.bake.toml` or the working directory's
/// `.bake.toml`.
#[must_use]
pub fn mbake_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        MBAKE_CHECK_PREFIX,
        "--config",
        Some(config),
        &[],
        files,
        "",
    )
}

/// Returns the command that fixes files with mbake.
#[must_use]
pub fn mbake_fix(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        MBAKE_FIX_PREFIX,
        "--config",
        Some(config),
        &[],
        files,
        "",
    )
}

/// Always `--pyproject-config <config>`: docstrfmt otherwise searches upward for a Python project file.
#[must_use]
pub fn docstrfmt_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        DOCSTRFMT_CHECK_PREFIX,
        "--pyproject-config",
        Some(config),
        &[],
        files,
        "",
    )
}

/// Returns the command that fixes files with docstrfmt.
#[must_use]
pub fn docstrfmt_fix(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        DOCSTRFMT_FIX_PREFIX,
        "--pyproject-config",
        Some(config),
        &[],
        files,
        "",
    )
}

/// Returns the command that fixes files with stylua.
#[must_use]
pub fn stylua_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        STYLUA_FIX_ARGS,
        STYLUA_CONFIG_FLAG,
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Returns the command that checks files with modfmt.
#[must_use]
pub fn modfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, MODFMT_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with modfmt.
#[must_use]
pub fn modfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, MODFMT_FIX_ARGS, files, "")
}

/// Returns the command that checks files with terraform.
#[must_use]
pub fn terraform_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, TERRAFORM_CHECK_ARGS, files, "")
}

/// `terraform init` for one module directory, offline: every provider comes from a
/// `-plugin-dir` mirror, so the registry is never queried. `-chdir` precedes the subcommand.
/// The caller passes at least one directory (an empty one when the module has no providers).
pub fn terraform_init(binary: &Path, dir: &Path, plugin_dirs: &[&Path]) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned(), chdir_flag(dir)];
    argv.extend(TERRAFORM_INIT_ARGS.iter().map(OsString::from));
    for plugin_dir in plugin_dirs {
        let mut flag = OsString::from("-plugin-dir=");
        flag.push(plugin_dir.as_os_str());
        argv.push(flag);
    }
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// `terraform validate -json` for one initialised module directory.
pub fn terraform_validate(binary: &Path, dir: &Path) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned(), chdir_flag(dir)];
    argv.extend(TERRAFORM_VALIDATE_ARGS.iter().map(OsString::from));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

fn chdir_flag(dir: &Path) -> OsString {
    let mut flag = OsString::from("-chdir=");
    flag.push(dir.as_os_str());
    flag
}

/// One tflint spawn for one module directory, run from the mirror root.
///
/// `--chdir` makes tflint report workspace-relative paths, `--filter` (relative to
/// `--chdir`) narrows the report to the owned files, and `--config` is always passed so
/// `./.tflint.hcl` and `~/.tflint.hcl` never load. `--call-module-type=none` stops it
/// reading local module sources outside the mirror. Exit codes (v0.66.0 `cmd/cli.go`):
/// 0 clean, 1 failure (JSON `errors`), 2 issues found.
#[must_use]
pub fn tflint_check(binary: &Path, dir_rel: &str, files: &[&Path], config: &Path) -> Invocation {
    let mut argv = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--config"),
        config.as_os_str().to_owned(),
        OsString::from(format!("--chdir={dir_rel}")),
        OsString::from("--format=json"),
        OsString::from("--no-color"),
        OsString::from("--call-module-type=none"),
    ];
    for file in files {
        let mut flag = OsString::from("--filter=");
        flag.push(file.as_os_str());
        argv.push(flag);
    }
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// Returns the command that fixes files with terraform.
#[must_use]
pub fn terraform_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, TERRAFORM_FIX_ARGS, files, "")
}

/// The yamlfmt flags after the config: LF line endings without a config, and a kept
/// `---` when `document_start` is set, since ansible-lint rejects a playbook without it.
fn yamlfmt_defaults(config: Option<&Path>, document_start: bool) -> &'static [&'static str] {
    match (config.is_some(), document_start) {
        (true, false) => SCALAFMT_EMPTY,
        (true, true) => YAMLFMT_DOCUMENT_START_ARGS,
        (false, false) => YAMLFMT_DEFAULT_ARGS,
        (false, true) => YAMLFMT_DEFAULT_DOCUMENT_START_ARGS,
    }
}

/// Returns the command that checks files with yamlfmt.
#[must_use]
pub fn yamlfmt_check(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    document_start: bool,
) -> Invocation {
    optional_flag(
        binary,
        YAMLFMT_CHECK_ARGS,
        "-conf",
        config,
        yamlfmt_defaults(config, document_start),
        files,
        "",
    )
}

/// Returns the command that fixes files with yamlfmt.
#[must_use]
pub fn yamlfmt_fix(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    document_start: bool,
) -> Invocation {
    optional_flag(
        binary,
        YAMLFMT_FIX_ARGS,
        "-conf",
        config,
        yamlfmt_defaults(config, document_start),
        files,
        "",
    )
}

/// Returns the command that checks files with shfmt.
#[must_use]
pub fn shfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, SHFMT_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with shfmt.
#[must_use]
pub fn shfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, SHFMT_FIX_ARGS, files, "")
}

/// Returns the command that checks the format of files with djlint.
#[must_use]
pub fn djlint_format_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    djlint(binary, DJLINT_FORMAT_CHECK_ARGS, files, config)
}

/// Returns the command that formats files with djlint.
#[must_use]
pub fn djlint_format_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    djlint(binary, DJLINT_FORMAT_FIX_ARGS, files, config)
}

/// Returns the command that checks files with djlint.
#[must_use]
pub fn djlint_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    djlint(binary, DJLINT_CHECK_PREFIX, files, config)
}

fn djlint(binary: &Path, prefix: &[&str], files: &[&Path], config: Option<&Path>) -> Invocation {
    let suffix = if config.is_some() {
        DJLINT_PREFER_CONFIG
    } else {
        SCALAFMT_EMPTY
    };
    optional_flag(binary, prefix, "--configuration", config, suffix, files, "")
}

/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn gplint_check(
    launch: &ResolvedTool,
    files: &[&Path],
    config: &Path,
) -> Result<Invocation, LaunchError> {
    let mut args: Vec<OsString> = GPLINT_PREFIX.iter().map(OsString::from).collect();
    args.push(OsString::from("-c"));
    args.push(config.as_os_str().to_owned());
    launch.resolve(&args, files)
}

/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn stylelint_check(
    launch: &ResolvedTool,
    files: &[&Path],
    config: &Path,
) -> Result<Invocation, LaunchError> {
    let mut args: Vec<OsString> = STYLELINT_PREFIX.iter().map(OsString::from).collect();
    args.push(OsString::from("--config"));
    args.push(config.as_os_str().to_owned());
    launch.resolve(&args, files)
}

/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn graphql_eslint_check(
    launch: &ResolvedTool,
    files: &[&Path],
    config: &Path,
    root: &Path,
) -> Result<Invocation, LaunchError> {
    let args = vec![
        OsString::from("--config"),
        config.as_os_str().to_owned(),
        OsString::from("--root"),
        root.as_os_str().to_owned(),
        OsString::from("--"),
    ];
    launch.resolve(&args, files)
}

/// One `graphql_eslint --typecheck` run: schema validity and operation validation through graphql-js.
///
/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn graphql_typecheck(
    launch: &ResolvedTool,
    files: &[&Path],
    config: &Path,
    root: &Path,
) -> Result<Invocation, LaunchError> {
    let args = vec![
        OsString::from("--typecheck"),
        OsString::from("--config"),
        config.as_os_str().to_owned(),
        OsString::from("--root"),
        root.as_os_str().to_owned(),
        OsString::from("--"),
    ];
    launch.resolve(&args, files)
}

/// One `redocly lint` over a single API root, with a JSON report on stdout.
///
/// # Errors
///
/// Returns [`LaunchError`] when the tool cannot be launched.
pub fn redocly_check(
    launch: &ResolvedTool,
    root: &Path,
    config: &Path,
) -> Result<Invocation, LaunchError> {
    let args = vec![
        OsString::from("lint"),
        OsString::from("--format=json"),
        OsString::from(format!("--max-problems={REDOCLY_MAX_PROBLEMS}")),
        OsString::from("--lint-config=error"),
        OsString::from("--config"),
        config.as_os_str().to_owned(),
    ];
    launch.resolve(&args, &[root])
}

/// Returns the command that checks files with rubocop.
#[must_use]
pub fn rubocop_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        RUBOCOP_ARGS,
        "--config",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Returns the command that checks the format of files with rubocop.
#[must_use]
pub fn rubocop_format_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        RUBOCOP_FORMAT_CHECK_ARGS,
        "--config",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// Returns the command that formats files with rubocop.
#[must_use]
pub fn rubocop_format_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(
        binary,
        RUBOCOP_FORMAT_FIX_ARGS,
        "--config",
        config,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// `--autocorrect` applies only the cops rubocop marks safe; `--autocorrect-all` adds the unsafe ones.
#[must_use]
pub fn rubocop_lint_fix(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    unsafe_fixes: bool,
) -> Invocation {
    let args = if unsafe_fixes {
        RUBOCOP_UNSAFE_FIX_ARGS
    } else {
        RUBOCOP_SAFE_FIX_ARGS
    };
    optional_flag(binary, args, "--config", config, SCALAFMT_EMPTY, files, "")
}

/// Returns the command that checks files with psscriptanalyzer.
#[must_use]
pub fn psscriptanalyzer_check(
    binary: &Path,
    files: &[&Path],
    settings: Option<&Path>,
) -> Invocation {
    optional_flag(
        binary,
        EMPTY_ARGS,
        "--settings",
        settings,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// `Invoke-Formatter` in report mode: one JSON entry per file, never a write.
#[must_use]
pub fn psscriptanalyzer_format_check(
    binary: &Path,
    files: &[&Path],
    settings: Option<&Path>,
) -> Invocation {
    optional_flag(
        binary,
        PSSCRIPTANALYZER_FORMAT_CHECK_ARGS,
        "--settings",
        settings,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// `Invoke-Formatter` in write mode: rewrites changed files and exits non-zero on any unparsed file.
#[must_use]
pub fn psscriptanalyzer_format_fix(
    binary: &Path,
    files: &[&Path],
    settings: Option<&Path>,
) -> Invocation {
    optional_flag(
        binary,
        PSSCRIPTANALYZER_FORMAT_WRITE_ARGS,
        "--settings",
        settings,
        SCALAFMT_EMPTY,
        files,
        "",
    )
}

/// `--offline --nocolor -f sarif --project-dir <dir>`, an optional `-c <config>`, and a leading `--dx-collections-path` when collection roots are staged.
pub fn ansible_lint_check(
    binary: &Path,
    files: &[&Path],
    context: &AnsibleLintContext<'_>,
) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    if !context.collections.is_empty() {
        let joined = std::env::join_paths(context.collections.iter().copied())
            .unwrap_or_else(|_| OsString::new());
        argv.push(OsString::from("--dx-collections-path"));
        argv.push(joined);
    }
    argv.extend(
        ["--offline", "--nocolor", "-f", "sarif", "--project-dir"]
            .iter()
            .map(OsString::from),
    );
    argv.push(context.project_dir.as_os_str().to_owned());
    if let Some(config) = context.config {
        argv.push(OsString::from("-c"));
        argv.push(config.as_os_str().to_owned());
    }
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// `--offline --nocolor --fix=<rules> --project-dir <dir>`, an optional `-c <config>`, and a leading `--dx-collections-path` when collection roots are staged.
///
/// The safe rules only reformat YAML, reorder keys and tidy Jinja spacing; `unsafe_fixes` runs every transform.
pub fn ansible_lint_fix(
    binary: &Path,
    files: &[&Path],
    context: &AnsibleLintContext<'_>,
    unsafe_fixes: bool,
) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    if !context.collections.is_empty() {
        let joined = std::env::join_paths(context.collections.iter().copied())
            .unwrap_or_else(|_| OsString::new());
        argv.push(OsString::from("--dx-collections-path"));
        argv.push(joined);
    }
    let fix = if unsafe_fixes {
        ANSIBLE_LINT_UNSAFE_FIX
    } else {
        ANSIBLE_LINT_SAFE_FIX
    };
    argv.extend(
        ["--offline", "--nocolor", fix, "--project-dir"]
            .iter()
            .map(OsString::from),
    );
    argv.push(context.project_dir.as_os_str().to_owned());
    if let Some(config) = context.config {
        argv.push(OsString::from("-c"));
        argv.push(config.as_os_str().to_owned());
    }
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// `format --newline-kind LF --stdout FILE`: prints the formatted file; Bicep has no check mode.
#[must_use]
pub fn bicep_format_check(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, BICEP_FORMAT_CHECK_ARGS, &[file], "")
}

/// `format --newline-kind LF FILE` rewrites the file in place.
#[must_use]
pub fn bicep_format_fix(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, BICEP_FORMAT_FIX_ARGS, &[file], "")
}

/// `build --no-restore --stdout FILE`: prints the ARM JSON template for one Bicep file.
#[must_use]
pub fn bicep_build_stdout(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, BICEP_BUILD_ARGS, &[file], "")
}

/// `lint --no-restore --diagnostics-format sarif FILE`; `--no-restore` keeps a `br:` module
/// from being fetched, so an unrestored reference is an error diagnostic.
#[must_use]
pub fn bicep_lint_check(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, BICEP_LINT_ARGS, &[file], "")
}

/// `--format json --non-zero-exit-code informational --config-file <config> --` before the files; the config is mandatory so no ambient `.cfnlintrc` is read.
pub fn cfn_lint_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.extend(
        [
            "--format",
            "json",
            "--non-zero-exit-code",
            "informational",
            "--config-file",
        ]
        .iter()
        .map(OsString::from),
    );
    argv.push(config.as_os_str().to_owned());
    argv.push(OsString::from("--"));
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// `<verb-args> --config <config> --ignore-local-config ... --` before the files.
///
/// The dialect always comes from `--dialect`, never from a config, and no ambient `.sqlfluff`, home
/// or app-dir config is read. Ignore files are disregarded because dx already owns the file set, and
/// one process keeps the batched run deterministic. Lint, format check and format fix share this
/// so they cannot drift apart.
fn sqlfluff_invocation(
    binary: &Path,
    verb: &[&str],
    files: &[&Path],
    config: &Path,
    dialect: &str,
) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.extend(verb.iter().map(OsString::from));
    argv.push(OsString::from("--config"));
    argv.push(config.as_os_str().to_owned());
    argv.push(OsString::from("--dialect"));
    argv.push(OsString::from(dialect));
    argv.extend(
        [
            "--ignore-local-config",
            "--disregard-sqlfluffignores",
            "--nocolor",
            "--disable-progress-bar",
            "--processes",
            "1",
            "--",
        ]
        .iter()
        .map(OsString::from),
    );
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// `sqlfluff lint --format json` with every rule.
#[must_use]
pub fn sqlfluff_check(binary: &Path, files: &[&Path], config: &Path, dialect: &str) -> Invocation {
    sqlfluff_invocation(
        binary,
        &["lint", "--format", "json"],
        files,
        config,
        dialect,
    )
}

/// `sqlfluff lint --format json` limited to the rules `sqlfluff format` applies.
#[must_use]
pub fn sqlfluff_format_check(
    binary: &Path,
    files: &[&Path],
    config: &Path,
    dialect: &str,
) -> Invocation {
    sqlfluff_invocation(
        binary,
        &["lint", "--format", "json", "--rules", SQLFLUFF_FORMAT_RULES],
        files,
        config,
        dialect,
    )
}

/// `sqlfluff format` in place.
#[must_use]
pub fn sqlfluff_format_fix(
    binary: &Path,
    files: &[&Path],
    config: &Path,
    dialect: &str,
) -> Invocation {
    sqlfluff_invocation(binary, &["format"], files, config, dialect)
}

/// `check-jsonschema` for one (schema, filetype) group, offline.
///
/// `--dx-ref-map` is read by dx's wrapper, which serves pinned `$ref` targets from disk and
/// refuses every other download. `-vv` makes the JSON report list every checked file.
#[must_use]
pub fn check_jsonschema_check(
    binary: &Path,
    ref_map: &Path,
    schema: &Path,
    filetype: &str,
    files: &[&Path],
) -> Invocation {
    let head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--dx-ref-map"),
        ref_map.as_os_str().to_owned(),
        OsString::from("--schemafile"),
        schema.as_os_str().to_owned(),
        OsString::from("--no-cache"),
        OsString::from("--output-format"),
        OsString::from("json"),
        OsString::from("--verbose"),
        OsString::from("--verbose"),
        OsString::from("--force-filetype"),
        OsString::from(filetype),
        OsString::from("--"),
    ];
    assemble(binary, head, files, "")
}

/// Returns the command that checks files with yamllint.
#[must_use]
pub fn yamllint_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    match config {
        Some(_) => optional_flag(
            binary,
            YAMLLINT_PREFIX,
            "-c",
            config,
            SCALAFMT_EMPTY,
            files,
            "",
        ),
        None => optional_flag(
            binary,
            YAMLLINT_PREFIX,
            "-d",
            Some(Path::new("default")),
            SCALAFMT_EMPTY,
            files,
            "",
        ),
    }
}

/// `--rcfile=<config>` when one is declared, else `--norc`; never both, as `--norc` drops an explicit rcfile.
#[must_use]
pub fn shellcheck_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    let suffix = if config.is_some() {
        &[][..]
    } else {
        SHELLCHECK_NORC
    };
    optional_joined(
        binary,
        SHELLCHECK_ARGS,
        "--rcfile=",
        config,
        suffix,
        files,
        "",
    )
}

/// Always `--config-file <config>`: without it regal searches upward for `.regal/`, which is not hermetic.
#[must_use]
pub fn regal_lint(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    required_flag(
        binary,
        REGAL_LINT_PREFIX,
        "--config-file",
        config,
        END_OF_FLAGS,
        files,
        "",
    )
}

/// Always `--hint=<config>`: without it hlint searches the cwd and its parents for `.hlint.yaml`.
/// A config holding `[]` keeps the built-in hints.
#[must_use]
pub fn hlint_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    let mut flag = OsString::from("--hint=");
    flag.push(config.as_os_str());
    let head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--json"),
        flag,
        OsString::from("--"),
    ];
    assemble(binary, head, files, "")
}

/// Returns the command that checks files with actionlint.
#[must_use]
pub fn actionlint_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ACTIONLINT_PREFIX, files, "")
}

/// `--offline` keeps the audits that would call the GitHub API out of the run.
pub fn zizmor_check(binary: &Path, files: &[&Path], persona: &str) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(ZIZMOR_PREFIX.iter().map(OsString::from));
    head.push(OsString::from("--persona"));
    head.push(OsString::from(persona));
    head.push(OsString::from("--"));
    assemble(binary, head, files, "")
}

/// Always `--config <config>`: without it hadolint reads the cwd, XDG and HOME configs.
#[must_use]
pub fn hadolint_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        EMPTY_ARGS,
        "--config",
        Some(config),
        HADOLINT_TAIL,
        files,
        "",
    )
}

/// Reads the checks bundle from `--cache-dir <cache>` and never touches the network.
/// trivy config scans one target per call, reporting only the given severities.
pub fn trivy_config_check(
    binary: &Path,
    file: &Path,
    cache_dir: &Path,
    severities: &[&str],
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(TRIVY_CONFIG_PREFIX.iter().map(OsString::from));
    head.push(OsString::from("--severity"));
    head.push(OsString::from(severities.join(",")));
    head.push(OsString::from("--cache-dir"));
    head.push(cache_dir.as_os_str().to_owned());
    head.extend(END_OF_FLAGS.iter().map(OsString::from));
    assemble(binary, head, &[file], "")
}

/// Scans the image config of one OCI layout directory with the embedded checks.
pub fn trivy_image_config_check(binary: &Path, layout: &Path, cache_dir: &Path) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(TRIVY_IMAGE_CONFIG_PREFIX.iter().map(OsString::from));
    head.push(OsString::from("--cache-dir"));
    head.push(cache_dir.as_os_str().to_owned());
    head.push(OsString::from("--input"));
    head.push(layout.as_os_str().to_owned());
    Invocation {
        argv: head,
        cwd_rel: String::new(),
    }
}

/// Runs every config against one docker archive with the tar driver, so no container runtime is used.
pub fn container_structure_test_check(
    binary: &Path,
    archive: &Path,
    configs: &[&Path],
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(CONTAINER_STRUCTURE_TEST_PREFIX.iter().map(OsString::from));
    head.push(OsString::from("--image"));
    head.push(archive.as_os_str().to_owned());
    for config in configs {
        head.push(OsString::from("--config"));
        head.push(config.as_os_str().to_owned());
    }
    Invocation {
        argv: head,
        cwd_rel: String::new(),
    }
}

/// Always `--config <config>`: checkmake otherwise falls back to `$HOME/checkmake.ini`.
/// `--debug` makes it log the config it loaded, which the parser requires.
#[must_use]
pub fn checkmake_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    optional_flag(
        binary,
        CHECKMAKE_PREFIX,
        "--config",
        Some(config),
        CHECKMAKE_TAIL,
        files,
        "",
    )
}

/// Always `--config=<config>`: cmakelint otherwise reads `$HOME/.cmakelintrc`. No `--spaces`,
/// `--linelength` or `--filter` flag is passed, because flags override the user's config.
pub fn cmakelint_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    let mut flag = OsString::from("--config=");
    flag.push(config.as_os_str());
    let mut argv = vec![binary.as_os_str().to_owned(), flag];
    argv.extend(CMAKELINT_TAIL.iter().map(OsString::from));
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

/// `lambda_arg` and `lambda_pattern_names` report unused lambda arguments and pattern names.
pub fn deadnix_check(
    binary: &Path,
    files: &[&Path],
    lambda_arg: bool,
    lambda_pattern_names: bool,
) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(DEADNIX_CHECK_ARGS.iter().map(OsString::from));
    if !lambda_arg {
        head.push(OsString::from("--no-lambda-arg"));
    }
    if !lambda_pattern_names {
        head.push(OsString::from("--no-lambda-pattern-names"));
    }
    head.push(OsString::from("--"));
    assemble(binary, head, files, "")
}

/// Returns the command that fixes files with deadnix.
#[must_use]
pub fn deadnix_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, DEADNIX_FIX_ARGS, files, "")
}

fn remote_location(location: &str) -> bool {
    location == "default" || location.contains("://")
}

/// A non-empty forward-slash relative path with no drive, empty, `.` or `..` segment.
#[must_use]
pub fn plain_relative(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.contains('\\')
        && !rel.contains(':')
        && rel
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn schema_dir(base: &Path, key: &str, rel: &str) -> Result<PathBuf, String> {
    if remote_location(rel) {
        return Err(format!(
            "kubeconform {key} must be a local directory, got {rel:?}"
        ));
    }
    if !plain_relative(rel) {
        return Err(format!(
            "kubeconform {key} must be a relative forward-slash path below the config, got {rel:?}"
        ));
    }
    Ok(rel
        .split('/')
        .fold(base.to_path_buf(), |dir, part| dir.join(part)))
}

/// Parses a kubeconform config; its schema directories resolve against the config's directory.
///
/// # Errors
///
/// Returns a message describing why the input was rejected.
pub fn kubeconform_config(config: &Path, bytes: &[u8]) -> Result<KubeconformConfig, String> {
    let name = config
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if !name.ends_with(KUBECONFORM_CONFIG_SUFFIX) {
        return Err(format!(
            "kubeconform config {} must end with {KUBECONFORM_CONFIG_SUFFIX}",
            config.display()
        ));
    }
    let raw: KubeconformConfigFile = serde_json::from_slice(bytes)
        .map_err(|err| format!("kubeconform config {}: {err}", config.display()))?;
    let version = &raw.kubernetes_version;
    if version.is_empty()
        || !version
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-'))
    {
        return Err(format!(
            "kubeconform kubernetes_version is not a version: {version:?}"
        ));
    }
    for kind in &raw.skip_kinds {
        if kind.is_empty() || kind.contains(',') || kind.chars().any(char::is_whitespace) {
            return Err(format!(
                "kubeconform skip_kinds entry is not a kind: {kind:?}"
            ));
        }
    }
    let base = config.parent().unwrap_or(Path::new(""));
    Ok(KubeconformConfig {
        core_dir: schema_dir(base, "core_dir", &raw.core_dir)?,
        crd_dir: schema_dir(base, "crd_dir", &raw.crd_dir)?,
        kubernetes_version: raw.kubernetes_version,
        skip_kinds: raw.skip_kinds,
    })
}

fn schema_location(dir: &Path, template: &str) -> Result<String, String> {
    let dir = dir
        .to_str()
        .ok_or_else(|| format!("kubeconform schema dir is not UTF-8: {}", dir.display()))?;
    let location = format!("{}/{template}", dir.trim_end_matches(['/', '\\']));
    if dir.is_empty() || remote_location(dir) {
        return Err(format!(
            "kubeconform schema location must be local, got {location:?}"
        ));
    }
    Ok(location)
}

/// Exactly two local schema locations, always `-strict`; never `-ignore-missing-schemas`.
///
/// # Errors
///
/// Returns a message describing why the input was rejected.
pub fn kubeconform_check(
    binary: &Path,
    config: &KubeconformConfig,
    files: &[&Path],
) -> Result<Invocation, String> {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("-output"),
        OsString::from("json"),
        OsString::from("-summary=false"),
        OsString::from("-kubernetes-version"),
        OsString::from(&config.kubernetes_version),
        OsString::from("-strict"),
    ];
    if !config.skip_kinds.is_empty() {
        head.push(OsString::from("-skip"));
        head.push(OsString::from(config.skip_kinds.join(",")));
    }
    for (dir, template) in [
        (&config.core_dir, KUBECONFORM_CORE_TEMPLATE),
        (&config.crd_dir, KUBECONFORM_CRD_TEMPLATE),
    ] {
        head.push(OsString::from("-schema-location"));
        head.push(OsString::from(schema_location(dir, template)?));
    }
    Ok(assemble(binary, head, files, ""))
}

/// `helm lint <chart> --quiet --kube-version V -f <values>...`; never fetches dependencies.
#[must_use]
pub fn helm_lint(
    binary: &Path,
    chart_dir: &Path,
    values: &[&Path],
    kube_version: &str,
) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("lint"),
        chart_dir.as_os_str().to_owned(),
        OsString::from("--quiet"),
        OsString::from("--kube-version"),
        OsString::from(kube_version),
    ];
    helm_values(&mut head, values);
    assemble(binary, head, &[], "")
}

/// `helm template <release> <chart> --namespace NS --kube-version V -f <values>...`.
#[must_use]
pub fn helm_template(
    binary: &Path,
    release: &str,
    namespace: &str,
    chart_dir: &Path,
    values: &[&Path],
    kube_version: &str,
) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("template"),
        OsString::from(release),
        chart_dir.as_os_str().to_owned(),
        OsString::from("--namespace"),
        OsString::from(namespace),
        OsString::from("--kube-version"),
        OsString::from(kube_version),
    ];
    helm_values(&mut head, values);
    assemble(binary, head, &[], "")
}

/// Values files in declared order; later files override earlier ones.
fn helm_values(head: &mut Vec<OsString>, values: &[&Path]) {
    for path in values {
        head.push(OsString::from("-f"));
        head.push(path.as_os_str().to_owned());
    }
}

/// Returns the command that checks files with keep-sorted.
#[must_use]
pub fn keep_sorted_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, KEEP_SORTED_CHECK_ARGS, files, "")
}

/// Returns the command that checks files with typos.
#[must_use]
pub fn typos_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(binary, &[], "--config", config, TYPOS_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with typos.
#[must_use]
pub fn typos_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(binary, &[], "--config", config, TYPOS_FIX_ARGS, files, "")
}

/// Returns the command that checks files with notebook-outputs.
#[must_use]
pub fn notebook_outputs_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, NOTEBOOK_OUTPUTS_CHECK_ARGS, files, "")
}

/// Returns the command that fixes files with notebook-outputs.
#[must_use]
pub fn notebook_outputs_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, NOTEBOOK_OUTPUTS_FIX_ARGS, files, "")
}

/// Returns the command that fixes files with keep-sorted.
#[must_use]
pub fn keep_sorted_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, KEEP_SORTED_FIX_ARGS, files, "")
}

/// The transport a tool proved: Batched tools report each file independently of the others.
#[must_use]
pub fn transport_for(tool_id: &str) -> ArgTransport {
    match tool_id {
        "actionlint" | "keep_sorted" | "typos" | "lychee" | "notebook_outputs" | "ruff"
        | "pydoclint" | "buildifier" | "deadnix" | "check_jsonschema" | "xml_check" | "selene" => {
            ArgTransport::Batched
        }
        _ => ArgTransport::Single,
    }
}

/// Whether a program is a `.bat` or `.cmd` launcher that runs through cmd.exe.
pub fn is_batch_launcher(program: &OsStr) -> bool {
    Path::new(program)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("bat") || ext.eq_ignore_ascii_case("cmd"))
}

/// The batch budget for spawns of one program.
#[must_use]
pub fn argv_budget(program: &OsStr) -> usize {
    if is_batch_launcher(program) {
        LAUNCHER_BATCH_BUDGET
    } else {
        ARGV_BATCH_BUDGET
    }
}

/// The Windows command-line limit for spawns of one program.
#[must_use]
pub fn windows_argv_limit(program: &OsStr) -> Option<usize> {
    if is_batch_launcher(program) {
        Some(LAUNCHER_COMMAND_LINE_LIMIT)
    } else {
        Some(WINDOWS_COMMAND_LINE_LIMIT)
    }
}

/// The host's command-line limit for one program: the Windows rule on Windows, none elsewhere.
#[must_use]
pub fn native_argv_limit(program: &OsStr) -> Option<usize> {
    if cfg!(windows) {
        windows_argv_limit(program)
    } else {
        None
    }
}

/// The argv cost of one argument in bytes and UTF-16 code units.
///
/// Byte length bounds Unix argv while UTF-16 units bound the Windows command line. Lossy
/// text keeps the estimate on the safe side for names outside Unicode.
#[must_use]
pub fn argv_sizes(arg: &OsStr) -> (usize, usize) {
    let bytes = arg.as_encoded_bytes().len();
    let units = arg.to_string_lossy().encode_utf16().count();
    (bytes, units)
}

/// The argv cost of a whole command line in bytes and UTF-16 code units, one separator each.
#[must_use]
pub fn argv_cost(argv: &[OsString]) -> (usize, usize) {
    let mut bytes = 0usize;
    let mut units = 0usize;
    for arg in argv {
        let (argument_bytes, argument_units) = argv_sizes(arg.as_os_str());
        bytes += argument_bytes + 1;
        units += argument_units + 1;
    }
    (bytes, units)
}

/// Splits input files into spawns that each fit the program's batch budget.
///
/// Batches keep input order, pass files as separate argv entries with no shell, and put an
/// oversized single file in a batch of its own. An empty selection keeps one empty batch so
/// callers spawn exactly as before.
#[must_use]
pub fn plan_batches<'a>(head: &[OsString], files: &[&'a Path]) -> Vec<Vec<&'a Path>> {
    let budget = head
        .first()
        .map_or(ARGV_BATCH_BUDGET, |program| argv_budget(program));
    plan_batches_with_budget(head, files, budget)
}

/// Splits input files against an explicit budget for tests.
#[must_use]
pub fn plan_batches_with_budget<'a>(
    head: &[OsString],
    files: &[&'a Path],
    budget: usize,
) -> Vec<Vec<&'a Path>> {
    let (head_bytes, head_units) = argv_cost(head);
    let mut batches: Vec<Vec<&Path>> = Vec::new();
    let mut current: Vec<&Path> = Vec::new();
    let mut current_bytes = head_bytes;
    let mut current_units = head_units;
    for file in files.iter().copied() {
        let (file_bytes, file_units) = argv_sizes(file.as_os_str());
        let fits = current.is_empty()
            || (current_bytes + file_bytes < budget && current_units + file_units < budget);
        if !fits {
            batches.push(core::mem::take(&mut current));
            current_bytes = head_bytes;
            current_units = head_units;
        }
        current.push(file);
        current_bytes += file_bytes + 1;
        current_units += file_units + 1;
    }
    if !current.is_empty() || batches.is_empty() {
        batches.push(current);
    }
    batches
}

/// Splits input files into spawns whose built invocations each fit the program's budget.
///
/// Each file costs what it adds to the built argv, so per-file flags count against the
/// budget. Batches keep input order, an oversized file runs alone, and an empty selection
/// keeps one empty batch.
///
/// # Errors
///
/// Returns the error produced by the callback.
pub fn plan_invocation_batches<'a, E>(
    files: &[&'a Path],
    build: impl Fn(&[&Path]) -> Result<Invocation, E>,
) -> Result<Vec<Vec<&'a Path>>, E> {
    let head = build(&[])?;
    let budget = head
        .argv
        .first()
        .map_or(ARGV_BATCH_BUDGET, |program| argv_budget(program));
    plan_invocation_batches_with_budget(files, build, budget)
}

/// Splits input files against an explicit budget for tests.
///
/// # Errors
///
/// Returns the error produced by the callback.
pub fn plan_invocation_batches_with_budget<'a, E>(
    files: &[&'a Path],
    build: impl Fn(&[&Path]) -> Result<Invocation, E>,
    budget: usize,
) -> Result<Vec<Vec<&'a Path>>, E> {
    let (head_bytes, head_units) = argv_cost(&build(&[])?.argv);
    let mut batches: Vec<Vec<&Path>> = Vec::new();
    let mut current: Vec<&Path> = Vec::new();
    let mut current_bytes = head_bytes;
    let mut current_units = head_units;
    for file in files.iter().copied() {
        let (one_bytes, one_units) = argv_cost(&build(&[file])?.argv);
        let file_bytes = one_bytes.saturating_sub(head_bytes);
        let file_units = one_units.saturating_sub(head_units);
        let fits = current.is_empty()
            || (current_bytes + file_bytes <= budget && current_units + file_units <= budget);
        if !fits {
            batches.push(core::mem::take(&mut current));
            current_bytes = head_bytes;
            current_units = head_units;
        }
        current.push(file);
        current_bytes += file_bytes;
        current_units += file_units;
    }
    if !current.is_empty() || batches.is_empty() {
        batches.push(current);
    }
    Ok(batches)
}

#[path = "commands_tests.rs"]
#[cfg(test)]
mod commands_tests;

#[path = "config_discovery_tests.rs"]
#[cfg(test)]
mod config_discovery_tests;
