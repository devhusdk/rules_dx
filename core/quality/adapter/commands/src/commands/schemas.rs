use super::{Invocation, OsString, Path, assemble, fixed, optional_flag};

const BUF_LINT_ARGS: &[&str] = &["lint", "--error-format=json"];

const BUF_BUILD_ARGS: &[&str] = &["build", "--error-format=json", "-o"];

const BUF_BREAKING_ARGS: &[&str] = &["breaking", "--error-format=json"];

const BUF_AGAINST_FLAG: &str = "--against";

const BUF_FORMAT_CHECK_ARGS: &[&str] = &["format"];

const BUF_FORMAT_FIX_ARGS: &[&str] = &["format", "--write"];

const BUF_PATH_FLAG: &str = "--path";

const BUF_EXCLUDE_PATH_FLAG: &str = "--exclude-path";

const BUF_CONFIG_FLAG: &str = "--config";

const QMLFORMAT_CHECK_ARGS: &[&str] = &["--newline", "unix"];

const QMLFORMAT_FIX_ARGS: &[&str] = &["--newline", "unix", "-i"];

const QMLLINT_ARGS: &[&str] = &["-W", "0", "--json", "-"];

const QMLLINT_IGNORE_SETTINGS: &str = "--ignore-settings";

const CUE_CHECK_ARGS: &[&str] = &["fmt", "--check", "--diff"];

const CUE_VET_ARGS: &[&str] = &["vet", "-c=false", "-E"];

const CUE_FIX_ARGS: &[&str] = &["fmt"];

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

#[must_use]
pub fn flatc_check(
    binary: &Path,
    file: &Path,
    root: &Path,
    out: &Path,
    warnings_as_errors: bool,
) -> Invocation {
    let mut argv = vec![
        binary.as_os_str().to_owned(),
        OsString::from("-M"),
        OsString::from("--cpp"),
    ];
    if warnings_as_errors {
        argv.push(OsString::from("--warnings-as-errors"));
    }
    argv.extend([
        OsString::from("-o"),
        out.as_os_str().to_owned(),
        OsString::from("-I"),
        root.as_os_str().to_owned(),
        file.as_os_str().to_owned(),
    ]);
    Invocation {
        argv,
        cwd_rel: String::new(),
    }
}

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

#[must_use]
pub fn buf_lint_check(
    binary: &Path,
    files: &[&Path],
    root: &Path,
    config: Option<&Path>,
) -> Invocation {
    buf(binary, BUF_LINT_ARGS, config, root, files)
}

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
    drop(invocation.argv.splice(1..1, args));
    invocation
}

#[must_use]
pub fn buf_breaking_check(
    binary: &Path,
    against: &Path,
    excluded: &[&Path],
    root: &Path,
    config: Option<&Path>,
) -> Invocation {
    let mut invocation = buf(binary, BUF_BREAKING_ARGS, config, root, &[]);
    let at = invocation.argv.len() - 1;
    invocation.argv.insert(at, OsString::from(BUF_AGAINST_FLAG));
    invocation
        .argv
        .insert(at + 1, against.as_os_str().to_owned());
    for path in excluded {
        let end = invocation.argv.len() - 1;
        invocation
            .argv
            .insert(end, OsString::from(BUF_EXCLUDE_PATH_FLAG));
        invocation.argv.insert(end + 1, path.as_os_str().to_owned());
    }
    invocation
}

#[must_use]
pub fn buf_format_check(
    binary: &Path,
    files: &[&Path],
    root: &Path,
    config: Option<&Path>,
) -> Invocation {
    buf(binary, BUF_FORMAT_CHECK_ARGS, config, root, files)
}

#[must_use]
pub fn buf_format_fix(binary: &Path, files: &[&Path], root: &Path) -> Invocation {
    buf(binary, BUF_FORMAT_FIX_ARGS, None, root, files)
}

#[must_use]
pub fn qmlformat_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(binary, QMLFORMAT_CHECK_ARGS, "-s", config, &[], files, "")
}

#[must_use]
pub fn qmlformat_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(binary, QMLFORMAT_FIX_ARGS, "-s", config, &[], files, "")
}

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

#[must_use]
pub fn cue_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, CUE_CHECK_ARGS, files, "")
}

#[must_use]
pub fn cue_vet(binary: &Path, files: &[&Path], cwd_rel: &str) -> Invocation {
    fixed(binary, CUE_VET_ARGS, files, cwd_rel)
}

#[must_use]
pub fn cue_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, CUE_FIX_ARGS, files, "")
}

#[must_use]
pub fn jsonnet_lint_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, &[], files, "")
}
