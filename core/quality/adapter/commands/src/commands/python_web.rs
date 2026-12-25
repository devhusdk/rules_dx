use super::{
    Invocation, LaunchError, OsString, Path, ResolvedTool, SCALAFMT_EMPTY, assemble, optional_flag,
};

const RUFF_CHECK_SUBCOMMAND: &str = "check";

const RUFF_FORMAT_SUBCOMMAND: &str = "format";

const RUFF_HERMETIC_TAIL: &[&str] = &["--no-cache", "--no-respect-gitignore"];

const RUFF_CHECK_TAIL: &[&str] = &["--output-format", "json"];

const RUFF_FIX_TAIL: &[&str] = &["--fix"];

const RUFF_UNSAFE_FIX_TAIL: &[&str] = &["--unsafe-fixes"];

const RUFF_FORMAT_CHECK_TAIL: &[&str] = &["--check", "--output-format", "json"];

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

pub(super) const PRETTIER_CHECK_TAIL: &[&str] = &["--check"];

const PRETTIER_FIX_TAIL: &[&str] = &["--write"];

const REMARK_CHECK_TAIL: &[&str] = &["--check"];

const REMARK_FIX_TAIL: &[&str] = &["--write"];

pub const PRETTIER_DX_CONFIG: &str = "--dx-config=";

#[derive(Debug, Clone, Copy)]
pub enum RuffConfig<'path> {
    File(&'path Path),
    Isolated,
    Nearest,
}

fn ruff_base(
    binary: &Path,
    subcommand: &str,
    config: RuffConfig<'_>,
    files: &[&Path],
    dirs: Option<&str>,
) -> Vec<OsString> {
    let mut argv = vec![binary.as_os_str().to_owned(), OsString::from(subcommand)];
    match config {
        RuffConfig::File(path) => {
            argv.push(OsString::from("--config"));
            argv.push(path.as_os_str().to_owned());
        }
        RuffConfig::Isolated => {
            argv.push(OsString::from("--isolated"));
            if let Some(list) = dirs
                .map(str::to_owned)
                .or_else(|| quality_exec_schema::quoted_parent_dirs(files.iter().copied()))
            {
                argv.push(OsString::from("--config"));
                argv.push(OsString::from(format!("src = [{list}]")));
            }
        }
        RuffConfig::Nearest => {}
    }
    argv.extend(RUFF_HERMETIC_TAIL.iter().map(OsString::from));
    argv
}

pub fn ruff_check(
    binary: &Path,
    files: &[&Path],
    config: RuffConfig<'_>,
    dirs: Option<&str>,
    cwd_rel: &str,
) -> Invocation {
    let mut head = ruff_base(binary, RUFF_CHECK_SUBCOMMAND, config, files, dirs);
    head.extend(RUFF_CHECK_TAIL.iter().map(OsString::from));
    assemble(binary, head, files, cwd_rel)
}

pub fn ruff_fix(
    binary: &Path,
    files: &[&Path],
    config: RuffConfig<'_>,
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

pub fn ruff_format_check(
    binary: &Path,
    files: &[&Path],
    config: RuffConfig<'_>,
    dirs: Option<&str>,
    cwd_rel: &str,
) -> Invocation {
    let mut head = ruff_base(binary, RUFF_FORMAT_SUBCOMMAND, config, files, dirs);
    head.extend(RUFF_FORMAT_CHECK_TAIL.iter().map(OsString::from));
    assemble(binary, head, files, cwd_rel)
}

#[must_use]
pub fn ruff_format_fix(
    binary: &Path,
    files: &[&Path],
    config: RuffConfig<'_>,
    dirs: Option<&str>,
    cwd_rel: &str,
) -> Invocation {
    let head = ruff_base(binary, RUFF_FORMAT_SUBCOMMAND, config, files, dirs);
    assemble(binary, head, files, cwd_rel)
}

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

pub fn biome_lint_check(binary: &Path, files: &[&Path], config_dir: &Path) -> Invocation {
    let mut head = biome_base(binary, BIOME_LINT_SUBCOMMAND, config_dir);
    head.extend(BIOME_LINT_TAIL.iter().map(OsString::from));
    assemble(binary, head, files, "")
}

#[must_use]
pub fn biome_format_check(binary: &Path, files: &[&Path], config_dir: &Path) -> Invocation {
    let head = biome_base(binary, BIOME_FORMAT_SUBCOMMAND, config_dir);
    assemble(binary, head, files, "")
}

pub fn biome_format_fix(binary: &Path, files: &[&Path], config_dir: &Path) -> Invocation {
    let mut head = biome_base(binary, BIOME_FORMAT_SUBCOMMAND, config_dir);
    head.extend(BIOME_FORMAT_FIX_TAIL.iter().map(OsString::from));
    assemble(binary, head, files, "")
}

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

fn eslint_config(config: Option<&Path>) -> Vec<OsString> {
    config.map_or_else(Vec::new, |path| {
        vec![OsString::from("-c"), path.as_os_str().to_owned()]
    })
}

pub fn eslint_check(
    launch: &ResolvedTool,
    files: &[&Path],
    config: Option<&Path>,
) -> Result<Invocation, LaunchError> {
    let mut args = eslint_config(config);
    args.extend(ESLINT_MIDDLE.iter().map(OsString::from));
    launch.resolve(&args, files)
}

pub fn eslint_fix(
    launch: &ResolvedTool,
    files: &[&Path],
    config: Option<&Path>,
) -> Result<Invocation, LaunchError> {
    let mut args = eslint_config(config);
    args.extend(ESLINT_FIX_SUFFIX.iter().map(OsString::from));
    launch.resolve(&args, files)
}

pub(super) fn prettier_args(config: Option<&Path>, tail: &[&str]) -> Vec<OsString> {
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

pub fn prettier_check(
    launch: &ResolvedTool,
    files: &[&Path],
    config: Option<&Path>,
) -> Result<Invocation, LaunchError> {
    launch.resolve(&prettier_args(config, PRETTIER_CHECK_TAIL), files)
}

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

#[must_use]
pub fn listed_files_check(binary: &Path, root: &Path, list: &Path, options: &[&str]) -> Invocation {
    let mut argv = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--root"),
        root.as_os_str().to_owned(),
        OsString::from("--files"),
        list.as_os_str().to_owned(),
    ];
    argv.extend(options.iter().map(OsString::from));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

pub fn remark_check(
    launch: &ResolvedTool,
    files: &[&Path],
    settings: Option<&Path>,
) -> Result<Invocation, LaunchError> {
    launch.resolve(&remark_args(REMARK_CHECK_TAIL, settings), files)
}

pub fn remark_fix(
    launch: &ResolvedTool,
    files: &[&Path],
    settings: Option<&Path>,
) -> Result<Invocation, LaunchError> {
    launch.resolve(&remark_args(REMARK_FIX_TAIL, settings), files)
}

#[must_use]
pub fn markdown_check(binary: &Path, sources: &[(&str, &Path)], kinds: &[&str]) -> Invocation {
    let mut argv = Vec::with_capacity(1 + 2 * (sources.len() + kinds.len()));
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
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}
