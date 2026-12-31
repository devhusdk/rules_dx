use super::{
    EMPTY_ARGS, Invocation, LaunchError, OsString, Path, ResolvedTool, SCALAFMT_EMPTY, fixed,
    optional_flag,
};

const PSSCRIPTANALYZER_FORMAT_CHECK_ARGS: &[&str] = &["--format-check"];

const PSSCRIPTANALYZER_FORMAT_WRITE_ARGS: &[&str] = &["--format-write"];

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

// Why: without scan_folded_as_literal, yamlfmt adds a newline to a folded block with indented lines on every run, which changes the value.
const YAMLFMT_CONFIG_ARGS: &[&str] = &["-formatter", "scan_folded_as_literal=true", "--"];

const YAMLFMT_DEFAULT_ARGS: &[&str] = &[
    "-formatter",
    "scan_folded_as_literal=true",
    "-formatter",
    "line_ending=lf",
    "--",
];

const YAMLFMT_DEFAULT_DOCUMENT_START_ARGS: &[&str] = &[
    "-formatter",
    "scan_folded_as_literal=true",
    "-formatter",
    "line_ending=lf",
    "-formatter",
    "include_document_start=true",
    "--",
];

const YAMLFMT_DOCUMENT_START_ARGS: &[&str] = &[
    "-formatter",
    "scan_folded_as_literal=true",
    "-formatter",
    "include_document_start=true",
    "--",
];

// Why: shfmt ignores every EditorConfig when it gets a parser or printer flag such as -s.
const SHFMT_CHECK_ARGS: &[&str] = &["-d"];

const SHFMT_FIX_ARGS: &[&str] = &["-w"];

const DJLINT_FORMAT_CHECK_ARGS: &[&str] = &["--check"];

const DJLINT_FORMAT_FIX_ARGS: &[&str] = &["--reformat", "--quiet"];

const DJLINT_CHECK_PREFIX: &[&str] = &[
    "--lint",
    "--quiet",
    "--linter-output-format",
    "{filename}:{line}: {code} {message}",
];

const DJLINT_PREFER_CONFIG: &[&str] = &["--prefer-configuration"];

const GPLINT_PREFIX: &[&str] = &["-f", "json", "-i", "dx-gplint-no-ignore"];

const STYLELINT_PREFIX: &[&str] = &["--formatter", "json"];

pub(super) const RUBOCOP_ARGS: &[&str] = &[
    "--force-exclusion",
    "--format",
    "json",
    "--cache",
    "false",
    "--except",
    "Layout,Lint/ScriptPermission",
];

const RUBOCOP_FORMAT_CHECK_ARGS: &[&str] = &[
    "--force-exclusion",
    "--format",
    "json",
    "--cache",
    "false",
    "--only",
    "Layout",
    "--display-only-correctable",
];

const RUBOCOP_FORMAT_FIX_ARGS: &[&str] = &["--force-exclusion", "--fix-layout", "--cache", "false"];

const RUBOCOP_SAFE_FIX_ARGS: &[&str] = &[
    "--force-exclusion",
    "--autocorrect",
    "--cache",
    "false",
    "--except",
    "Layout,Lint/ScriptPermission,Style/ArgumentsForwarding",
];

const RUBOCOP_UNSAFE_FIX_ARGS: &[&str] = &[
    "--force-exclusion",
    "--autocorrect-all",
    "--cache",
    "false",
    "--except",
    "Layout,Lint/ScriptPermission",
];

pub const REDOCLY_MAX_PROBLEMS: &str = "1000000";

#[must_use]
pub fn terraform_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, TERRAFORM_CHECK_ARGS, files, "")
}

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

#[must_use]
pub fn terraform_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, TERRAFORM_FIX_ARGS, files, "")
}

#[derive(Clone, Copy, Debug)]
pub struct YamlfmtDefaults {
    pub line_ending: bool,
    pub document_start: bool,
}

fn yamlfmt_defaults(defaults: YamlfmtDefaults) -> &'static [&'static str] {
    match (defaults.line_ending, defaults.document_start) {
        (false, false) => YAMLFMT_CONFIG_ARGS,
        (false, true) => YAMLFMT_DOCUMENT_START_ARGS,
        (true, false) => YAMLFMT_DEFAULT_ARGS,
        (true, true) => YAMLFMT_DEFAULT_DOCUMENT_START_ARGS,
    }
}

#[must_use]
pub fn yamlfmt_check(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    defaults: YamlfmtDefaults,
) -> Invocation {
    optional_flag(
        binary,
        YAMLFMT_CHECK_ARGS,
        "-conf",
        config,
        yamlfmt_defaults(defaults),
        files,
        "",
    )
}

#[must_use]
pub fn yamlfmt_fix(
    binary: &Path,
    files: &[&Path],
    config: Option<&Path>,
    defaults: YamlfmtDefaults,
) -> Invocation {
    optional_flag(
        binary,
        YAMLFMT_FIX_ARGS,
        "-conf",
        config,
        yamlfmt_defaults(defaults),
        files,
        "",
    )
}

#[must_use]
pub fn shfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, SHFMT_CHECK_ARGS, files, "")
}

#[must_use]
pub fn shfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, SHFMT_FIX_ARGS, files, "")
}

#[must_use]
pub fn djlint_format_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    djlint(binary, DJLINT_FORMAT_CHECK_ARGS, files, config)
}

#[must_use]
pub fn djlint_format_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    djlint(binary, DJLINT_FORMAT_FIX_ARGS, files, config)
}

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
