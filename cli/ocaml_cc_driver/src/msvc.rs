use dx_process_core::lifecycle::run_command_streamed;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Error;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const COMPILER: &str = "DX_OCAML_MSVC_CL";

const COFF_TIMESTAMP: Range<usize> = 4..8;

const OBJECT_PATH_SECTION: &str = "--remove-section=.debug$S";

const LINK_FLAGS: [&str; 3] = [
    "/Brepro",
    "/NODEFAULTLIB:libcmt.lib",
    "/NODEFAULTLIB:libcmtd.lib",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    Assembler,
    Compiler,
    Linker,
    ObjectEditor,
}

impl Tool {
    const fn variable(self) -> &'static str {
        match self {
            Self::Assembler => "DX_OCAML_MSVC_ML64",
            Self::Compiler => COMPILER,
            Self::Linker => "DX_OCAML_MSVC_LINK",
            Self::ObjectEditor => "DX_OCAML_MSVC_OBJCOPY",
        }
    }

    pub(crate) fn missing(self) -> String {
        match self {
            Self::Assembler => "ml64.exe comes with the Visual Studio Build Tools, whose license is not accepted; add dx_licenses.accept(ids = [\"visual-studio-build-tools\"]) to the root MODULE.bazel".to_owned(),
            Self::Compiler | Self::Linker | Self::ObjectEditor => {
                format!("{} is not set", self.variable())
            }
        }
    }
}

pub(crate) fn tool_of(argv0: &OsStr) -> Option<Tool> {
    match Path::new(argv0).file_stem()?.to_str()? {
        "ml64" => Some(Tool::Assembler),
        "cl" => Some(Tool::Compiler),
        "link" => Some(Tool::Linker),
        _ => None,
    }
}

pub(crate) fn backslashes(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

pub(crate) fn search_path(cwd: &Path, dirs: &[&Path]) -> String {
    dirs.iter()
        .map(|dir| backslashes(&cwd.join(dir)))
        .collect::<Vec<_>>()
        .join(";")
}

pub(crate) fn command_interpreter() -> Result<String, String> {
    env::var("SYSTEMROOT")
        .map(|root| format!("{root}\\System32\\cmd.exe"))
        .map_err(|error| format!("SYSTEMROOT: {error}"))
}

pub(crate) fn link_args(args: Vec<OsString>) -> Vec<OsString> {
    let archives = args
        .first()
        .is_some_and(|first| first == "-lib" || first == "/lib");
    let flags: &[&str] = if archives { &[] } else { &LINK_FLAGS };
    args.into_iter()
        .chain(flags.iter().map(OsString::from))
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Assembly {
    pub args: Vec<OsString>,
    pub copy: PathBuf,
    pub object: PathBuf,
    pub source: PathBuf,
}

pub(crate) fn assembly(mut args: Vec<OsString>) -> Result<Assembly, String> {
    let object = args
        .iter()
        .filter_map(|arg| arg.to_str())
        .find_map(|arg| arg.strip_prefix("-Fo").or_else(|| arg.strip_prefix("/Fo")))
        .map(PathBuf::from)
        .ok_or("ml64: -Fo is required")?;
    let source = args.pop().map(PathBuf::from).unwrap_or_default();
    let copy = object.with_extension("dx.asm");
    args.push(copy.clone().into_os_string());
    Ok(Assembly {
        args,
        copy,
        object,
        source,
    })
}

pub(crate) fn without_timestamp(mut object: Vec<u8>) -> Result<Vec<u8>, String> {
    object
        .get_mut(COFF_TIMESTAMP)
        .ok_or("ml64: the object file has no COFF header")?
        .fill(0);
    Ok(object)
}

fn io(path: &Path, error: &Error) -> String {
    format!("ml64: {}: {error}", path.display())
}

fn call(tool: Tool, args: Vec<OsString>) -> Result<i32, String> {
    let value = env::var(tool.variable()).map_err(|_error| tool.missing())?;
    let mut words = value.split_whitespace();
    let cwd = env::current_dir().map_err(|error| format!("no working directory: {error}"))?;
    let program = cwd.join(words.next().unwrap_or_default());
    run_command_streamed(Command::new(&program).args(words).args(args))
        .map(|exit| exit.code().unwrap_or(1))
        .map_err(|error| format!("cannot run {}: {error}", program.display()))
}

pub(crate) fn object_edit(object: &Path) -> Vec<OsString> {
    vec![OBJECT_PATH_SECTION.into(), object.into()]
}

fn assemble(args: Vec<OsString>) -> Result<i32, String> {
    let planned = assembly(args)?;
    let _bytes =
        fs::copy(&planned.source, &planned.copy).map_err(|error| io(&planned.source, &error))?;
    let code = call(Tool::Assembler, planned.args);
    fs::remove_file(&planned.copy).map_err(|error| io(&planned.copy, &error))?;
    if code != Ok(0) {
        return code;
    }
    let edited = call(Tool::ObjectEditor, object_edit(&planned.object));
    if edited == Ok(0) {
        let object = fs::read(&planned.object).map_err(|error| io(&planned.object, &error))?;
        dx_atomic_fs::write_scratch(&planned.object, &without_timestamp(object)?)
            .map_err(|error| io(&planned.object, &error))?;
    }
    edited
}

pub(crate) fn run(tool: Tool, args: Vec<OsString>) -> Result<i32, String> {
    match tool {
        Tool::Assembler => assemble(args),
        Tool::Compiler => {
            let flags = [OsString::from("/Brepro")];
            call(tool, flags.into_iter().chain(args).collect())
        }
        Tool::Linker => call(tool, link_args(args)),
        Tool::ObjectEditor => call(tool, args),
    }
}
