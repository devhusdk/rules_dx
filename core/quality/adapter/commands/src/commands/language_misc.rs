use super::{
    CHKTEX_FORMAT, DSCANNER_FORMAT, Invocation, OsString, PERLCRITIC_FORMAT, Path, assemble, fixed,
    optional_flag,
};

const FORTITUDE_CHECK_TAIL: &[&str] = &[
    "--no-fix",
    "--no-fix-only",
    "--no-respect-gitignore",
    "--progress-bar",
    "off",
    "--output-format",
    "json",
];

const DSCANNER_CHECK_ARGS: &[&str] = &["--styleCheck", "--errorFormat", DSCANNER_FORMAT];

const ASCIIDOCTOR_CHECK_ARGS: &[&str] =
    &["--out-file=-", "--failure-level=WARN", "--safe-mode=secure"];

const TOPIARY_FIX_ARGS: &[&str] = &["--write"];

const XML_CHECK_ARGS: &[&str] = &[];

const JSONNETFMT_CHECK_ARGS: &[&str] = &["--test"];

const JSONNETFMT_FIX_ARGS: &[&str] = &["-i"];

const TINYMIST_LINT_ARGS: &[&str] = &["lint"];

const TINYMIST_LINT_TAIL: &[&str] = &["--ignore-system-fonts", "--diagnostic-format", "short"];

const TYPSTYLE_CHECK_ARGS: &[&str] = &["--check"];

const TYPSTYLE_FIX_ARGS: &[&str] = &["-i"];

const LATEXINDENT_CHECK_ARGS: &[&str] = &["-k"];

const LATEXINDENT_FIX_ARGS: &[&str] = &["-w"];

const SWIFTLINT_ARGS: &[&str] = &[
    "lint",
    "--strict",
    "--quiet",
    "--no-cache",
    "--disable-sourcekit",
    "--reporter",
    "json",
];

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
    "-nst",
    "-b",
    "-bext=/",
    "--standard-error-output",
    "--output-line-ending=unix",
];

const PERLCRITIC_OUTPUT_ARGS: &[&str] = &["--nocolor", "--quiet", "--verbose", PERLCRITIC_FORMAT];

const CHKTEX_CHECK_ARGS: &[&str] = &["-q", "-I0", "-n44", "-S", "TabSize=1", "-f", CHKTEX_FORMAT];

const SWIFT_FORMAT_CHECK_ARGS: &[&str] = &["format"];

const SWIFT_FORMAT_FIX_ARGS: &[&str] = &["format", "--in-place"];

const SWIFT_LINT_ARGS: &[&str] = &["lint", "--strict"];

const SWIFT_CONFIG_FLAG: &str = "--configuration";

const ZIG_FMT_FIX_ARGS: &[&str] = &["fmt", "--color", "off"];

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

#[must_use]
pub fn dscanner_check(binary: &Path, files: &[&Path], config: &Path) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(DSCANNER_CHECK_ARGS.iter().map(OsString::from));
    head.push(OsString::from("--config"));
    head.push(config.as_os_str().to_owned());
    assemble(binary, head, files, "")
}

#[must_use]
pub fn xml_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, XML_CHECK_ARGS, files, "")
}

#[must_use]
pub fn topiary_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, &[], files, "")
}

#[must_use]
pub fn topiary_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, TOPIARY_FIX_ARGS, files, "")
}

pub fn pkl_lsp_check(
    dx: &Path,
    java: &Path,
    jar: &Path,
    natives: &Path,
    home: &Path,
    files: &[&Path],
) -> Result<Invocation, std::env::JoinPathsError> {
    let mut user_home = OsString::from("-Duser.home=");
    user_home.push(home);
    let classpath = std::env::join_paths([jar, natives])?;
    let mut argv = vec![
        dx.as_os_str().to_owned(),
        OsString::from("lsp_check"),
        OsString::from("--language-id"),
        OsString::from("pkl"),
        OsString::from("--"),
        java.as_os_str().to_owned(),
        user_home,
        OsString::from("-XX:+UseSerialGC"),
        OsString::from("-XX:TieredStopAtLevel=1"),
        OsString::from("--enable-native-access=ALL-UNNAMED"),
        OsString::from("-cp"),
        classpath,
        OsString::from("org.pkl.lsp.cli.Main"),
        OsString::from("--"),
    ];
    argv.extend(files.iter().map(|path| path.as_os_str().to_owned()));
    Ok(Invocation {
        argv,
        cwd_rel: String::new(),
    })
}

#[must_use]
pub fn jsonnetfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, JSONNETFMT_CHECK_ARGS, files, "")
}

#[must_use]
pub fn jsonnetfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, JSONNETFMT_FIX_ARGS, files, "")
}

pub fn tinymist_lint(binary: &Path, root: &Path, file: &Path) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(TINYMIST_LINT_ARGS.iter().map(OsString::from));
    head.push(OsString::from("--root"));
    head.push(root.as_os_str().to_owned());
    head.extend(TINYMIST_LINT_TAIL.iter().map(OsString::from));
    assemble(binary, head, &[file], "")
}

#[must_use]
pub fn asciidoctor_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ASCIIDOCTOR_CHECK_ARGS, files, "")
}

#[must_use]
pub fn typstyle_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, TYPSTYLE_CHECK_ARGS, files, "")
}

#[must_use]
pub fn typstyle_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, TYPSTYLE_FIX_ARGS, files, "")
}

#[must_use]
pub fn chktex_check(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, CHKTEX_CHECK_ARGS, &[file], "")
}

#[must_use]
pub fn latexindent_check(
    binary: &Path,
    file: &Path,
    cruft: &Path,
    config: Option<&Path>,
) -> Invocation {
    latexindent_invocation(binary, LATEXINDENT_CHECK_ARGS, file, cruft, config)
}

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

#[must_use]
pub fn zig_ast_check(binary: &Path, file: &Path) -> Invocation {
    fixed(binary, ZIG_AST_CHECK_ARGS, &[file], "")
}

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

#[must_use]
pub fn swiftlint(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(binary, SWIFTLINT_ARGS, "--config", config, &[], files, "")
}

#[must_use]
pub fn zig_fmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ZIG_FMT_CHECK_ARGS, files, "")
}

#[must_use]
pub fn zig_fmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ZIG_FMT_FIX_ARGS, files, "")
}

#[must_use]
pub fn dart_format_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, DART_FORMAT_CHECK_ARGS, files, "")
}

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

#[must_use]
pub fn dart_summary_analyze(
    binary: &Path,
    project: &Path,
    summaries: &Path,
    report: &Path,
    options: &Path,
    files: &[&Path],
) -> Invocation {
    let mut argv = vec![
        binary.as_os_str().to_owned(),
        OsString::from("analyze"),
        OsString::from("--project"),
        project.as_os_str().to_owned(),
        OsString::from(format!("@{}", summaries.display())),
        OsString::from("--json"),
        report.as_os_str().to_owned(),
        OsString::from("--no-plugins"),
        OsString::from("--"),
        options.as_os_str().to_owned(),
    ];
    argv.extend(files.iter().map(|file| file.as_os_str().to_owned()));
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

#[must_use]
pub fn dart_format_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, DART_FORMAT_FIX_ARGS, files, "")
}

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

#[must_use]
pub fn julialint_check(
    binary: &Path,
    root: &Path,
    scratch: &Path,
    report: &Path,
    config: &Path,
    files: &[&Path],
) -> Invocation {
    let mut argv = vec![binary.as_os_str().to_owned()];
    argv.push(OsString::from("--root"));
    argv.push(root.as_os_str().to_owned());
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

#[must_use]
pub fn julia_format_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, JULIA_FORMAT_CHECK_ARGS, files, "")
}

#[must_use]
pub fn julia_format_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, JULIA_FORMAT_FIX_ARGS, files, "")
}

#[must_use]
pub fn perltidy_check(binary: &Path, file: &Path, config: Option<&Path>) -> Invocation {
    perltidy(binary, PERLTIDY_CHECK_ARGS, &[file], config)
}

#[must_use]
pub fn perltidy_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    perltidy(binary, PERLTIDY_FIX_ARGS, files, config)
}

fn perltidy(binary: &Path, args: &[&str], files: &[&Path], config: Option<&Path>) -> Invocation {
    let profile = match config {
        Some(path) => OsString::from(format!("{PERLTIDY_PROFILE}{}", path.to_string_lossy())),
        None => OsString::from(PERLTIDY_NO_PROFILE),
    };
    let mut head = vec![binary.as_os_str().to_owned(), profile];
    head.extend(args.iter().map(OsString::from));
    assemble(binary, head, files, "")
}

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
