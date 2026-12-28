use super::{
    FsharplintContext, Invocation, OsStr, OsString, Path, SCALAFMT_EMPTY, ScalafixContext,
    assemble, fixed, optional_flag, optional_joined,
};
use std::path::Component;

const SCALAFMT_CHECK_PREFIX: &[&str] = &["--list"];

const CSHARPIER_CHECK_PREFIX: &[&str] = &["check"];

const CSHARPIER_FIX_PREFIX: &[&str] = &["format", "--no-cache"];

const FANTOMAS_CHECK_ARGS: &[&str] = &["check", "--json"];

const FANTOMAS_FIX_ARGS: &[&str] = &[];

const GOFUMPT_CHECK_ARGS: &[&str] = &["-d"];

const GOFUMPT_FIX_ARGS: &[&str] = &["-w"];

pub(super) const GOOGLE_JAVA_FORMAT_CHECK_ARGS: &[&str] = &["--dry-run", "--set-exit-if-changed"];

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
    "-Wextra_return",
    "-Werror_handling",
];

const PHPCS_ARGS: &[&str] = &[
    "--report=json",
    "-q",
    "--no-colors",
    "--no-cache",
    "--basepath=",
];

type JsonObject = serde_json::Map<String, serde_json::Value>;

const LUALS_MODULE_PATHS: [&str; 2] = ["?.lua", "?/init.lua"];

const LUALS_ARGS: &[&str] = &["--quiet", "--checklevel=Warning", "--check_format=json"];

const SORBET_ARGS: &[&str] = &[
    "--no-config",
    "--color=never",
    "--no-error-sections",
    "--silence-dev-message",
    "--max-threads=1",
];

const PHPSTAN_ARGS: &[&str] = &[
    "analyse",
    "--no-progress",
    "--no-interaction",
    "--error-format=json",
];

const CLANG_FORMAT_CHECK_PREFIX: &[&str] = &["--dry-run", "--Werror"];

const CLANG_FORMAT_FIX_PREFIX: &[&str] = &["-i"];

const FSHARPLINT_CONFIG_FLAG: &[&str] = &["--config"];

const SCALAFIX_CHECK_FLAGS: &[&str] = &["--check", "--no-stale-semanticdb"];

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
    head.extend(context.args.iter().map(OsString::from));
    Ok(assemble(binary, head, files, ""))
}

pub fn scalafix_check(
    binary: &Path,
    files: &[&Path],
    context: &ScalafixContext<'_>,
) -> Result<Invocation, std::env::JoinPathsError> {
    scalafix_invocation(binary, files, context, true)
}

pub fn scalafix_fix(
    binary: &Path,
    files: &[&Path],
    context: &ScalafixContext<'_>,
) -> Result<Invocation, std::env::JoinPathsError> {
    scalafix_invocation(binary, files, context, false)
}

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

#[must_use]
pub fn fantomas_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, FANTOMAS_CHECK_ARGS, files, "")
}

#[must_use]
pub fn fantomas_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, FANTOMAS_FIX_ARGS, files, "")
}

pub fn fsharplint_check(
    binary: &Path,
    files: &[&Path],
    context: &FsharplintContext<'_>,
    config: Option<&Path>,
) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("--assembly"),
        OsString::from(context.assembly),
    ];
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

#[must_use]
pub fn gofumpt_check(binary: &Path, files: &[&Path], lang: &str) -> Invocation {
    gofumpt(binary, GOFUMPT_CHECK_ARGS, files, lang)
}

#[must_use]
pub fn gofumpt_fix(binary: &Path, files: &[&Path], lang: &str) -> Invocation {
    gofumpt(binary, GOFUMPT_FIX_ARGS, files, lang)
}

fn gofumpt(binary: &Path, args: &[&str], files: &[&Path], lang: &str) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from(format!("-lang={lang}")),
    ];
    head.extend(args.iter().map(OsString::from));
    assemble(binary, head, files, "")
}

#[must_use]
pub fn google_java_format_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, GOOGLE_JAVA_FORMAT_CHECK_ARGS, files, "")
}

#[must_use]
pub fn google_java_format_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, GOOGLE_JAVA_FORMAT_FIX_ARGS, files, "")
}

#[must_use]
pub fn ktfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, KTFMT_CHECK_ARGS, files, "")
}

#[must_use]
pub fn ktfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, KTFMT_FIX_ARGS, files, "")
}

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

pub fn spotbugs_check(
    binary: &Path,
    files: &[&Path],
    auxiliary: &[&Path],
    effort: &str,
    exclude_filter: Option<&Path>,
) -> Result<Invocation, std::env::JoinPathsError> {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.push(OsString::from("-textui"));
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

#[must_use]
pub fn dialyzer_input_list(beams: &[&Path]) -> String {
    let mut out = String::new();
    for beam in beams {
        out.push_str(&beam.display().to_string());
        out.push('\n');
    }
    out
}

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

fn luals_settings(from: &JsonObject, section: Option<&str>, out: &mut JsonObject) {
    for (key, value) in from {
        let full = section.map_or_else(|| key.clone(), |name| format!("{name}.{key}"));
        let name = full.strip_prefix("Lua.").unwrap_or(&full);
        match *value {
            serde_json::Value::Object(ref inner) if !name.contains('.') => {
                luals_settings(inner, Some(name).filter(|name| *name != "Lua"), out);
            }
            _ => {
                let _replaced = out.insert(name.to_owned(), value.clone());
            }
        }
    }
}

fn luals_list(settings: &JsonObject, key: &str) -> Result<Vec<String>, String> {
    match settings.get(key) {
        None | Some(&serde_json::Value::Null) => Ok(Vec::new()),
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|_err| format!("`{key}` must be a list of strings")),
    }
}

fn luals_library_is_staged(entry: &str) -> bool {
    let inside = entry.strip_prefix("${3rd}/").unwrap_or(entry);
    !inside.starts_with(['~', '$'])
        && !inside.contains([':', '\\'])
        && Path::new(inside)
            .components()
            .all(|part| matches!(part, Component::CurDir | Component::Normal(_)))
}

#[inline]
pub fn luals_luarc(
    consumer: &JsonObject,
    library: Option<&Path>,
    ignore_dirs: &[&str],
) -> Result<String, String> {
    let mut settings = JsonObject::new();
    luals_settings(consumer, None, &mut settings);
    let _schema = settings.remove("$schema");
    if settings
        .get("runtime.plugin")
        .is_some_and(|plugin| !matches!(plugin.as_str(), Some("")) && !plugin.is_null())
    {
        return Err("`runtime.plugin` is not supported: dx does not run luals plugins".to_owned());
    }
    let mut libraries = luals_list(&settings, "workspace.library")?;
    if let Some(entry) = libraries
        .iter()
        .find(|entry| !luals_library_is_staged(entry))
    {
        return Err(format!(
            "`workspace.library` names {entry}, which dx cannot read: use a folder in the workspace or one below ${{3rd}}/"
        ));
    }
    libraries.extend(library.map(|dir| dir.to_string_lossy().into_owned()));
    let mut ignored = luals_list(&settings, "workspace.ignoreDir")?;
    ignored.extend(ignore_dirs.iter().map(|&dir| dir.to_owned()));
    let mut paths = luals_list(&settings, "runtime.path")?;
    for path in LUALS_MODULE_PATHS {
        if !paths.iter().any(|known| known == path) {
            paths.push(path.to_owned());
        }
    }
    let _version = settings
        .entry("runtime.version")
        .or_insert_with(|| "Lua 5.4".into());
    for (key, value) in [
        ("workspace.library", libraries.into()),
        ("workspace.checkThirdParty", false.into()),
        ("diagnostics.libraryFiles", "Disable".into()),
        ("workspace.ignoreDir", ignored.into()),
        ("runtime.path", paths.into()),
    ] {
        let _replaced = settings.insert(key.to_owned(), value);
    }
    Ok(serde_json::Value::Object(settings).to_string())
}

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

#[must_use]
pub fn detekt_check(
    binary: &Path,
    files: &[&Path],
    config: &Path,
    baseline: Option<&Path>,
    report: &Path,
) -> Invocation {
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
    ];
    if let Some(path) = baseline {
        argv.extend([OsString::from("--baseline"), path.as_os_str().to_owned()]);
    }
    argv.extend([
        OsString::from("--report"),
        report_arg,
        OsString::from("--input"),
        input,
    ]);
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}
