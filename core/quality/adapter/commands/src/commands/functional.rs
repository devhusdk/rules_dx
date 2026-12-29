use super::{
    EMPTY_ARGS, Invocation, OsString, Path, SCALAFMT_EMPTY, assemble, fixed, optional_flag,
};

const SELENE_CHECK_ARGS: &[&str] = &[
    "--display-style=json2",
    "--no-summary",
    "--no-exclude",
    "--color=Never",
    "--num-threads=1",
];

const ZANUDA_CHECK_ARGS: &[&str] = &[
    "-no-top_file_license",
    "-no-check-filesystem",
    "-with-no_toplevel_eval",
];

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

const PKL_EVAL_ARGS: &[&str] = &[
    "eval",
    "--no-cache",
    "--no-project",
    "--allowed-modules",
    "pkl:,file:,repl:",
    "--allowed-resources",
    "prop:,env:,file:",
];

// Why: `pkl eval` stops at the first property without a value, which a template leaves to the modules that amend it. This renders every other module as `pkl eval` does, and in a template it checks all that has a value.
pub const PKL_CHECK_EXPRESSION: &str = r##"let (reflect = import("pkl:reflect"))
let (failure = (get) -> import("pkl:test").catchOrNull(get))
let (unset = (message) ->
  message != null && message.matches(Regex(#"(?s)Tried to read property `[^`]+` but its value is undefined\..*"#)))
let (properties = (object) ->
  (if (object is Module) reflect.Module(object).moduleClass else reflect.Class(object.getClass()))
    .allProperties
    .filter((name, property) -> !property.allModifiers.contains("hidden") && !(object is Module && name == "output")))
let (check = (self, get) ->
  let (message = failure.apply(get))
    if (message == null || unset.apply(failure.apply(() -> get.apply() is Null))) true
    else
      let (value = get.apply())
        if (value is Typed) properties.apply(value).keys.every((name) -> self.apply(self, () -> value.getProperty(name)))
        else if (value is Mapping) value.keys.every((key) -> self.apply(self, () -> value[key]))
        else if (value is Listing) IntSeq(0, value.length - 1).toList().every((at) -> self.apply(self, () -> value[at]))
        else if (value is Map) value.values.every((item) -> self.apply(self, () -> item))
        else if (value is Collection) value.every((item) -> self.apply(self, () -> item))
        else unset.apply(message) || new PcfRenderer {}.renderValue(value) != null)
let (template =
  !reflect.Module(module).isAmend
    && properties.apply(module).any((name, property) ->
      property.type != reflect.unknownType && unset.apply(failure.apply(() -> module.getProperty(name)))))
if (unset.apply(failure.apply(() -> module.output.bytes)) && template) check.apply(check, () -> module)
else module.output.bytes != null"##;

const PKL_FIX_ARGS: &[&str] = &["format", "-w"];

const OPA_FMT_CHECK_ARGS: &[&str] = &["fmt"];

const OPA_FMT_FIX_ARGS: &[&str] = &["fmt", "-w"];

const OPA_CHECK_ARGS: &[&str] = &["check", "--strict", "--format", "json", "--max-errors=-1"];

const ERLFMT_CHECK_ARGS: &[&str] = &["--check"];

const ERLFMT_FIX_ARGS: &[&str] = &["--write"];

const MIX_FORMAT_CHECK_ARGS: &[&str] = &["--check-formatted"];

const MIX_DOT_FORMATTER: &str = "--dot-formatter";

const MODFMT_CHECK_ARGS: &[&str] = &["-c", "-l"];

const MODFMT_FIX_ARGS: &[&str] = &["-w"];

const GERSEMI_CHECK_PREFIX: &[&str] = &["--check", "--diff", "--no-cache", "--no-color", "-w", "1"];

const GERSEMI_FIX_PREFIX: &[&str] = &["-i", "--no-cache", "--no-color", "-w", "1"];

const GERSEMI_TAIL: &[&str] = &["--"];

const MBAKE_CHECK_PREFIX: &[&str] = &["format", "--check"];

const MBAKE_FIX_PREFIX: &[&str] = &["format"];

const DOCSTRFMT_CHECK_PREFIX: &[&str] = &["--check", "--ignore-cache", "--exclude", "**/.dx-never"];

const DOCSTRFMT_FIX_PREFIX: &[&str] = &["--ignore-cache", "--exclude", "**/.dx-never"];

const ELVIS_TAIL: &[&str] = &["--output-format", "parsable", "rock"];

#[must_use]
pub fn erlfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ERLFMT_CHECK_ARGS, files, "")
}

#[must_use]
pub fn erlfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ERLFMT_FIX_ARGS, files, "")
}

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

#[must_use]
pub fn mix_format_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    mix_format(binary, MIX_FORMAT_CHECK_ARGS, files, config)
}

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

#[must_use]
pub fn nixfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, NIXFMT_CHECK_ARGS, files, "")
}

#[must_use]
pub fn nixfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, &[], files, "")
}

#[must_use]
pub fn ormolu_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ORMOLU_CHECK_ARGS, files, "")
}

#[must_use]
pub fn ormolu_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, ORMOLU_FIX_ARGS, files, "")
}

#[must_use]
pub fn pkl_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, PKL_CHECK_ARGS, files, "")
}

#[must_use]
pub fn pkl_eval(binary: &Path, module: &Path, root: &Path) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned()];
    head.extend(PKL_EVAL_ARGS.iter().map(OsString::from));
    head.push(OsString::from("--root-dir"));
    head.push(root.as_os_str().to_owned());
    head.push(OsString::from("-x"));
    head.push(OsString::from(PKL_CHECK_EXPRESSION));
    assemble(binary, head, &[module], "")
}

#[must_use]
pub fn pkl_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, PKL_FIX_ARGS, files, "")
}

fn with_tool_args(binary: &Path, prefix: &[&str], args: &[String], files: &[&Path]) -> Invocation {
    let flags: Vec<&str> = prefix
        .iter()
        .copied()
        .chain(args.iter().map(String::as_str))
        .collect();
    fixed(binary, &flags, files, "")
}

#[must_use]
pub fn opa_fmt_check(binary: &Path, args: &[String], file: &Path) -> Invocation {
    with_tool_args(binary, OPA_FMT_CHECK_ARGS, args, &[file])
}

#[must_use]
pub fn opa_fmt_fix(binary: &Path, args: &[String], file: &Path) -> Invocation {
    with_tool_args(binary, OPA_FMT_FIX_ARGS, args, &[file])
}

#[must_use]
pub fn opa_check(binary: &Path, args: &[String], files: &[&Path]) -> Invocation {
    with_tool_args(binary, OPA_CHECK_ARGS, args, files)
}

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

#[must_use]
pub fn modfmt_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, MODFMT_CHECK_ARGS, files, "")
}

#[must_use]
pub fn modfmt_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, MODFMT_FIX_ARGS, files, "")
}
