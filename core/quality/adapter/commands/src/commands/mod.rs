use dx_path_core::host::Os;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::launch::{LaunchError, ResolvedTool};

mod config_files;
mod functional;
mod infra_formats;
mod infra_lint;
mod jvm_native;
mod kubernetes;
mod language_misc;
mod python_web;
mod schemas;
mod text_tools;

pub use config_files::*;
pub use functional::*;
pub use infra_formats::*;
pub use infra_lint::*;
pub use jvm_native::*;
pub use kubernetes::*;
pub use language_misc::*;
pub use python_web::*;
pub use schemas::*;
pub use text_tools::*;

pub const DSCANNER_FORMAT: &str =
    "dx\t{filepath}\t{line}\t{column}\t{endLine}\t{endColumn}\t{type}\t{name}\t{message}";

const SCALAFMT_EMPTY: &[&str] = &[];

const EMPTY_ARGS: &[&str] = &[];

pub const PERLCRITIC_FORMAT: &str = r"dx\t%g\t%L\t%c\t%s\t%p\t%m\n";

pub const CHKTEX_FORMAT: &str = "%f:%l:%c:%d:%k:%n:%m\n";

pub const TRIVY_IMAGE_IGNORE_BODY: &str = "DS-0026\n";

pub const ARGV_BATCH_BUDGET: usize = 24_000;

pub const LAUNCHER_BATCH_BUDGET: usize = 6_000;

pub const LAUNCHER_COMMAND_LINE_LIMIT: usize = 8_000;

pub const WINDOWS_COMMAND_LINE_LIMIT: usize = 32_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub argv: Vec<OsString>,
    pub cwd_rel: String,
}

#[derive(Debug)]
pub struct ScalafixContext<'a> {
    pub classpath: &'a [&'a Path],
    pub config: &'a Path,
    pub sourceroot: &'a Path,
}

#[derive(Debug)]
pub struct FsharplintContext<'a> {
    pub compile: &'a [&'a Path],
    pub defines: &'a [String],
    pub langversion: &'a str,
    pub refs: &'a [&'a Path],
}

#[derive(Debug)]
pub struct AnsibleLintContext<'a> {
    pub collections: &'a [&'a Path],
    pub config: Option<&'a Path>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KubeconformConfig {
    pub core_dir: PathBuf,
    pub crd_dir: PathBuf,
    pub kubernetes_version: String,
    pub skip_kinds: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgTransport {
    Batched,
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

pub fn is_batch_launcher(program: &OsStr) -> bool {
    Path::new(program)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("bat") || ext.eq_ignore_ascii_case("cmd"))
}

#[must_use]
pub fn argv_budget(program: &OsStr) -> usize {
    if is_batch_launcher(program) {
        LAUNCHER_BATCH_BUDGET
    } else {
        ARGV_BATCH_BUDGET
    }
}

#[must_use]
pub fn windows_argv_limit(program: &OsStr) -> Option<usize> {
    if is_batch_launcher(program) {
        Some(LAUNCHER_COMMAND_LINE_LIMIT)
    } else {
        Some(WINDOWS_COMMAND_LINE_LIMIT)
    }
}

#[must_use]
pub fn native_argv_limit(program: &OsStr) -> Option<usize> {
    argv_limit_for(program, Os::host())
}

#[must_use]
pub fn argv_limit_for(program: &OsStr, os: Os) -> Option<usize> {
    match os {
        Os::Windows => windows_argv_limit(program),
        _ => None,
    }
}

#[must_use]
pub fn argv_sizes(arg: &OsStr) -> (usize, usize) {
    let bytes = arg.as_encoded_bytes().len();
    let units = arg.to_string_lossy().encode_utf16().count();
    (bytes, units)
}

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

#[must_use]
pub fn plan_batches<'a>(head: &[OsString], files: &[&'a Path]) -> Vec<Vec<&'a Path>> {
    let budget = head
        .first()
        .map_or(ARGV_BATCH_BUDGET, |program| argv_budget(program));
    plan_batches_with_budget(head, files, budget)
}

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

#[path = "../commands_tests/mod.rs"]
#[cfg(test)]
mod commands_tests;

#[path = "../config_discovery_tests.rs"]
#[cfg(test)]
mod config_discovery_tests;
