use dx_process_core::lifecycle::run_command_streamed;
use std::env;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;

pub(crate) const PREFIX: &str = "conda-ocaml-";

const COMPILE_ONLY: [&str; 5] = ["-c", "-E", "-S", "-r", "-shared"];

const LINKING: [&str; 3] = ["cc", "mkdll", "mkexe"];

pub(crate) const TOOLS: [&str; 7] = ["ar", "as", "cc", "ld", "mkdll", "mkexe", "ranlib"];

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    pub args: Vec<OsString>,
    pub program: String,
}

pub(crate) fn tool_of(program: &str) -> Result<&'static str, String> {
    let stem = Path::new(program)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    stem.strip_prefix(PREFIX)
        .and_then(|name| TOOLS.iter().find(|tool| **tool == name))
        .copied()
        .ok_or_else(|| format!("'{program}' is not one of {PREFIX}{{{}}}", TOOLS.join(",")))
}

fn set(env: &dyn Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    env(name).filter(|value| !value.trim().is_empty())
}

fn makes_program(args: &[OsString]) -> bool {
    args.iter().any(|arg| arg == "-o")
        && !args
            .iter()
            .any(|arg| COMPILE_ONLY.iter().any(|flag| arg == flag))
}

pub(crate) fn plan(
    tool: &str,
    env: &dyn Fn(&str) -> Option<String>,
    args: Vec<OsString>,
) -> Result<Plan, String> {
    if tool == "ar"
        && let Some(libtool) = set(env, "DX_OCAML_LIBTOOL")
    {
        let mut rest = args.into_iter().skip(1);
        let out = rest
            .next()
            .ok_or_else(|| format!("{PREFIX}ar: want MODE OUT OBJECTS..."))?;
        let mut planned = vec![OsString::from("-static"), OsString::from("-o"), out];
        planned.extend(rest);
        return Ok(Plan {
            args: planned,
            program: libtool,
        });
    }
    let variable = format!("CONDA_OCAML_{}", tool.to_uppercase());
    let value =
        set(env, &variable).ok_or_else(|| format!("{PREFIX}{tool}: {variable} is not set"))?;
    let mut words = value.split_whitespace().map(OsString::from);
    let program = words.next().unwrap_or_default();
    let mut planned: Vec<OsString> = words.collect();
    if tool == "cc"
        && makes_program(&args)
        && let Some(linker) = set(env, "CONDA_OCAML_MKEXE")
    {
        planned.extend(linker.split_whitespace().skip(1).map(OsString::from));
    }
    if LINKING.contains(&tool)
        && let Some(lib) = set(env, "DX_OCAML_LIB")
    {
        planned.push(OsString::from(format!("-L{lib}")));
    }
    if tool == "as" && set(env, "DX_OCAML_AS_CLANG_DEBUG_PREFIX_MAP").is_some() {
        let mut remaining = args.into_iter();
        while let Some(arg) = remaining.next() {
            if arg == "--debug-prefix-map" {
                let mut flag = OsString::from("-fdebug-prefix-map=");
                flag.push(remaining.next().unwrap_or_default());
                planned.push(flag);
            } else {
                planned.push(arg);
            }
        }
    } else {
        planned.extend(args);
    }
    Ok(Plan {
        args: planned,
        program: program.to_string_lossy().into_owned(),
    })
}

pub(crate) fn run(program: &OsStr, args: Vec<OsString>) -> Result<i32, String> {
    let tool = tool_of(&program.to_string_lossy())?;
    let planned = plan(tool, &|name| env::var(name).ok(), args)?;
    let exit = run_command_streamed(Command::new(&planned.program).args(&planned.args))
        .map_err(|error| format!("{PREFIX}{tool}: cannot run {}: {error}", planned.program))?;
    Ok(exit.code().unwrap_or(1))
}
