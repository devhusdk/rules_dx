use core::fmt;
use core::iter;
use core::mem;
use std::collections::BTreeMap;
use std::env::{args_os, current_dir, current_exe, join_paths, split_paths, var_os};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader, Read as _};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use dx_path_resolve::Resolver;

use crate::own_tree;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Arg(String),
    Cwd(String, String),
    EnvFlag(String, String),
    Path(String),
    Prefixed(String, String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct EnvPrepend {
    pub name: String,
    pub subdirectory: String,
    pub key: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Descriptor {
    pub copies: Vec<String>,
    pub default_args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub env_default: Vec<(String, String)>,
    pub env_dir: Vec<(String, String)>,
    pub env_path: Vec<(String, String)>,
    pub env_prepend: Vec<EnvPrepend>,
    pub env_save: Vec<(String, String)>,
    pub env_shell_dir: Vec<(String, String)>,
    pub fail: Option<String>,
    pub items: Vec<Item>,
    pub multicall: Vec<String>,
    pub path_dir: Option<String>,
    pub program: String,
    pub real_program: bool,
    pub script: Option<String>,
    pub unset: Vec<String>,
    pub verbs: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    pub args: Vec<OsString>,
    pub program: PathBuf,
}

fn bad<M: fmt::Display>(message: M) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

fn pair(line: &str, value: &str) -> io::Result<(String, String)> {
    let (first, second) = value
        .split_once('\t')
        .ok_or_else(|| bad(format!("line needs a tab: {line}")))?;
    if second.is_empty() || second.contains('\t') {
        return Err(bad(format!("line needs one tab and a key: {line}")));
    }
    Ok((first.to_owned(), second.to_owned()))
}

fn named(line: &str, value: &str, label: &str) -> io::Result<(String, String)> {
    let (name, setting) = pair(line, value)?;
    if name.is_empty() || name.contains('=') {
        return Err(bad(format!("{label} line has a bad name: {line}")));
    }
    Ok((name, setting))
}

fn env_prepend(line: &str, value: &str) -> io::Result<EnvPrepend> {
    let (name, rest) = value
        .split_once('\t')
        .ok_or_else(|| bad(format!("line needs a tab: {line}")))?;
    let (subdirectory, key) = pair(line, rest)?;
    if name.is_empty() || name.contains('=') || subdirectory.is_empty() {
        return Err(bad(format!("env_prepend line has a bad field: {line}")));
    }
    Ok(EnvPrepend {
        name: name.to_owned(),
        subdirectory,
        key,
    })
}

fn only_key(slot: &mut Option<String>, line: &str, key: &str) -> io::Result<()> {
    if key.is_empty() || slot.is_some() {
        return Err(bad(format!(
            "line needs one key and may appear once: {line}"
        )));
    }
    *slot = Some(key.to_owned());
    Ok(())
}

fn parse_line(descriptor: &mut Descriptor, line: &str) -> io::Result<()> {
    if let Some(value) = line
        .strip_prefix("program=")
        .or_else(|| line.strip_prefix("real_program="))
    {
        if value.is_empty() || !descriptor.program.is_empty() {
            return Err(bad("descriptor needs exactly one program line"));
        }
        descriptor.real_program = line.starts_with("real_program=");
        value.clone_into(&mut descriptor.program);
    } else if let Some(value) = line.strip_prefix("arg=") {
        descriptor.items.push(Item::Arg(value.to_owned()));
    } else if let Some(value) = line.strip_prefix("path=") {
        if value.is_empty() {
            return Err(bad(format!("path line has an empty key: {line}")));
        }
        descriptor.items.push(Item::Path(value.to_owned()));
    } else if let Some(value) = line.strip_prefix("copy=") {
        if value.is_empty() {
            return Err(bad(format!("copy line has an empty key: {line}")));
        }
        descriptor.copies.push(value.to_owned());
    } else if let Some(value) = line.strip_prefix("prefixed=") {
        let (prefix, key) = pair(line, value)?;
        descriptor.items.push(Item::Prefixed(prefix, key));
    } else if let Some(value) = line.strip_prefix("cwd=") {
        let (before, after) = pair(line, value)?;
        descriptor.items.push(Item::Cwd(before, after));
    } else if let Some(value) = line.strip_prefix("env_flag=") {
        let (flag, var) = pair(line, value)?;
        if flag.is_empty() {
            return Err(bad(format!("env_flag line has an empty flag: {line}")));
        }
        descriptor.items.push(Item::EnvFlag(flag, var));
    } else if let Some(value) = line.strip_prefix("script=") {
        only_key(&mut descriptor.script, line, value)?;
    } else if let Some(value) = line.strip_prefix("multicall=") {
        if value.is_empty() {
            return Err(bad(format!("multicall line has an empty path: {line}")));
        }
        descriptor.multicall.push(value.to_owned());
    } else if let Some(value) = line.strip_prefix("path_dir=") {
        only_key(&mut descriptor.path_dir, line, value)?;
    } else if let Some(value) = line.strip_prefix("env=") {
        descriptor.env.push(named(line, value, "env")?);
    } else if let Some(value) = line.strip_prefix("env_dir=") {
        descriptor.env_dir.push(named(line, value, "env_dir")?);
    } else if let Some(value) = line.strip_prefix("env_path=") {
        descriptor.env_path.push(named(line, value, "env_path")?);
    } else if let Some(value) = line.strip_prefix("env_prepend=") {
        descriptor.env_prepend.push(env_prepend(line, value)?);
    } else if let Some(value) = line.strip_prefix("env_save=") {
        descriptor.env_save.push(named(line, value, "env_save")?);
    } else if let Some(value) = line.strip_prefix("env_shell_dir=") {
        descriptor
            .env_shell_dir
            .push(named(line, value, "env_shell_dir")?);
    } else if let Some(value) = line.strip_prefix("env_default=") {
        descriptor
            .env_default
            .push(named(line, value, "env_default")?);
    } else if let Some(value) = line.strip_prefix("verb=") {
        if value.is_empty() || value.contains('\t') {
            return Err(bad(format!("verb line has a bad word: {line}")));
        }
        descriptor.verbs.push(value.to_owned());
    } else if let Some(value) = line.strip_prefix("default_arg=") {
        descriptor.default_args.push(value.to_owned());
    } else if let Some(value) = line.strip_prefix("unset=") {
        if value.is_empty() || value.contains('=') || value.contains('\t') {
            return Err(bad(format!("unset line has a bad name: {line}")));
        }
        descriptor.unset.push(value.to_owned());
    } else if let Some(value) = line.strip_prefix("fail=") {
        if value.is_empty() || descriptor.fail.is_some() {
            return Err(bad("descriptor needs at most one fail line with a message"));
        }
        descriptor.fail = Some(value.to_owned());
    } else {
        return Err(bad(format!("unknown descriptor line: {line}")));
    }
    Ok(())
}

pub(crate) fn parse(text: &str) -> io::Result<Descriptor> {
    let mut descriptor = Descriptor::default();
    for line in text.lines().filter(|line| !line.is_empty()) {
        parse_line(&mut descriptor, line)?;
    }
    if descriptor.verbs.is_empty() && !descriptor.default_args.is_empty() {
        return Err(bad("default_arg lines need a verb line"));
    }
    let bare = descriptor.items.is_empty()
        && descriptor.copies.is_empty()
        && descriptor.verbs.is_empty()
        && descriptor.default_args.is_empty()
        && descriptor.unset.is_empty()
        && descriptor.script.is_none()
        && descriptor.path_dir.is_none()
        && descriptor.env.is_empty()
        && descriptor.env_dir.is_empty()
        && descriptor.env_path.is_empty()
        && descriptor.env_default.is_empty()
        && descriptor.env_prepend.is_empty()
        && descriptor.env_save.is_empty()
        && descriptor.env_shell_dir.is_empty();
    let alone = bare && descriptor.program.is_empty();
    let valid = match (&descriptor.fail, descriptor.multicall.first()) {
        (Some(_), Some(_)) => false,
        (Some(_), None) | (None, Some(_)) => alone,
        (None, None) => !descriptor.program.is_empty() || descriptor.script.is_some(),
    };
    if !valid {
        return Err(bad(
            "descriptor needs one program line, one script line or both, or one fail or multicall line",
        ));
    }
    Ok(descriptor)
}

pub(crate) fn arguments(
    descriptor: &Descriptor,
    planned: Vec<OsString>,
    user_args: &[OsString],
) -> Vec<OsString> {
    let Some(default_verb) = descriptor.verbs.first() else {
        return planned
            .into_iter()
            .chain(user_args.iter().cloned())
            .collect();
    };
    if let Some((first, rest)) = user_args.split_first()
        && descriptor
            .verbs
            .iter()
            .any(|verb| first.as_os_str() == verb.as_str())
    {
        return iter::once(first.clone())
            .chain(planned)
            .chain(rest.iter().cloned())
            .collect();
    }
    iter::once(OsString::from(default_verb))
        .chain(planned)
        .chain(descriptor.default_args.iter().map(OsString::from))
        .chain(user_args.iter().cloned())
        .collect()
}

pub(crate) fn descriptor_candidates(exe: &Path) -> Vec<PathBuf> {
    let is_exe = exe
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    let chosen = if is_exe {
        exe.file_stem()
    } else {
        exe.file_name()
    };
    let Some(stem) = chosen else {
        return vec![exe.with_extension("launch")];
    };
    [".launch", "_upstream.launch"]
        .iter()
        .map(|suffix| {
            let mut name = stem.to_os_string();
            name.push(suffix);
            exe.with_file_name(name)
        })
        .collect()
}

pub(crate) fn descriptor_path(exe: &Path) -> PathBuf {
    let candidates = descriptor_candidates(exe);
    candidates
        .iter()
        .find(|path| path.is_file())
        .or_else(|| candidates.first())
        .cloned()
        .unwrap_or_default()
}

fn bin_index(parts: &[String]) -> Option<usize> {
    (2..parts.len()).rev().find(|&index| {
        parts.get(index).is_some_and(|part| part == "bin")
            && index
                .checked_sub(2)
                .and_then(|before| parts.get(before))
                .is_some_and(|part| part == "bazel-out")
    })
}

fn output_key(path: &Path) -> Option<String> {
    let parts: Vec<String> = path
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    let bin = bin_index(&parts)?;
    let package = parts.get(bin.saturating_add(1)..)?;
    match package.split_first() {
        Some((first, rest)) if first == "external" && !rest.is_empty() => Some(rest.join("/")),
        Some(_) => Some(format!("_main/{}", package.join("/"))),
        None => None,
    }
}

pub(crate) fn exec_path_copy(source: &Path, key: &str) -> Option<PathBuf> {
    let components: Vec<Component<'_>> = source.components().collect();
    let parts: Vec<String> = components
        .iter()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    let bazel_out = bin_index(&parts)?.checked_sub(2)?;
    let root: PathBuf = components.get(..bazel_out)?.iter().collect();
    let (repo, rest) = key.split_once('/')?;
    let path = if repo == "_main" {
        root.join(rest)
    } else {
        root.join("external").join(repo).join(rest)
    };
    path.is_file().then_some(path)
}

pub(crate) fn descriptor_keys(exe: &Path) -> Vec<String> {
    descriptor_candidates(exe)
        .iter()
        .filter_map(|candidate| output_key(candidate))
        .collect()
}

pub(crate) fn descriptor_for(resolver: &Resolver, exe: &Path) -> PathBuf {
    let beside = descriptor_path(exe);
    if beside.is_file() {
        return beside;
    }
    descriptor_keys(exe)
        .iter()
        .filter_map(|key| resolver.lookup(key).ok())
        .find(|path| path.is_file())
        .unwrap_or(beside)
}

fn locate(resolver: &Resolver, key: &str) -> io::Result<PathBuf> {
    let error = match resolver.lookup(key) {
        Ok(path) => return Ok(path),
        Err(error) => error,
    };
    let mut parent = key;
    while let Some((head, _)) = parent.rsplit_once('/') {
        if let Ok(tree) = resolver.lookup(head)
            && tree.is_dir()
        {
            let rest = key.get(head.len().saturating_add(1)..).unwrap_or_default();
            let path = tree.join(rest);
            if path.exists() {
                return Ok(path);
            }
        }
        parent = head;
    }
    Err(error)
}

fn is_shell(word: &str) -> bool {
    let program = word.strip_prefix("-S").unwrap_or(word);
    matches!(program.rsplit('/').next(), Some("bash" | "sh"))
}

fn shebang(script: &Path) -> io::Result<(Vec<String>, usize)> {
    let mut line = Vec::new();
    let _read = BufReader::new(File::open(script)?.take(4096)).read_until(b'\n', &mut line)?;
    let text = String::from_utf8_lossy(&line);
    let words: Vec<String> = text
        .strip_prefix("#!")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let shell = words
        .iter()
        .position(|word| is_shell(word))
        .ok_or_else(|| {
            bad(format!(
                "{}: the first line must name bash or sh, such as #!/usr/bin/env bash",
                script.display()
            ))
        })?;
    Ok((words, shell))
}

fn script_plan(resolver: &Resolver, descriptor: &Descriptor, key: &str) -> io::Result<Plan> {
    let script = locate(resolver, key)?;
    let (mut words, shell) = shebang(&script)?;
    if descriptor.program.is_empty() {
        let program = PathBuf::from(words.remove(0));
        let args = words
            .into_iter()
            .map(OsString::from)
            .chain(iter::once(script.into_os_string()))
            .collect();
        return Ok(Plan { args, program });
    }
    // Why: scripts take their folder from $0 with dirname, which splits on / only.
    let slashed = OsString::from(dx_path::manifest(&script));
    Ok(Plan {
        args: words
            .into_iter()
            .skip(shell.saturating_add(1))
            .map(OsString::from)
            .chain(iter::once(slashed))
            .collect(),
        program: locate(resolver, &descriptor.program)?,
    })
}

pub(crate) fn plan(
    resolver: &Resolver,
    descriptor: &Descriptor,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> io::Result<Plan> {
    let Plan {
        mut args,
        mut program,
    } = match descriptor.script {
        Some(ref key) => script_plan(resolver, descriptor, key)?,
        None => Plan {
            args: Vec::new(),
            program: locate(resolver, &descriptor.program)?,
        },
    };
    if descriptor.real_program {
        let short_real_path_beside_its_assemblies =
            exec_path_copy(resolver.source(), &descriptor.program);
        program = dx_path::without_verbatim(
            &short_real_path_beside_its_assemblies
                .unwrap_or(program)
                .canonicalize()?,
        );
    }
    for item in &descriptor.items {
        match *item {
            Item::Arg(ref value) => args.push(value.into()),
            Item::Path(ref key) => args.push(locate(resolver, key)?.into_os_string()),
            Item::Prefixed(ref prefix, ref key) => {
                let mut value = OsString::from(prefix);
                value.push(locate(resolver, key)?);
                args.push(value);
            }
            Item::Cwd(ref before, ref after) => {
                let mut value = OsString::from(before);
                value.push(current_dir()?);
                value.push(after);
                args.push(value);
            }
            Item::EnvFlag(ref flag, ref var) => {
                if let Some(value) = env(var).filter(|value| !value.is_empty()) {
                    args.push(flag.into());
                    args.push(value);
                }
            }
        }
    }
    Ok(Plan { args, program })
}

pub(crate) fn shell_path(path: &str) -> String {
    match path.split_once(":/") {
        Some((drive, rest)) if drive.len() == 1 => {
            // Why: bash splits path lists on the colon of a drive, and finds every drive here.
            format!("/proc/cygdrive/{}/{rest}", drive.to_ascii_lowercase())
        }
        _ => path.to_owned(),
    }
}

pub(crate) fn child_env(
    resolver: &Resolver,
    descriptor: &Descriptor,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> io::Result<Vec<(String, OsString)>> {
    let mut out: Vec<(String, OsString)> = descriptor
        .env
        .iter()
        .map(|pair| (pair.0.clone(), OsString::from(&pair.1)))
        .collect();
    for (name, key) in &descriptor.env_dir {
        let file = locate(resolver, key)?;
        let dir = file.parent().unwrap_or(&file);
        out.push((name.clone(), dir.into()));
    }
    for (name, key) in &descriptor.env_shell_dir {
        let file = locate(resolver, key)?;
        let dir = file.parent().unwrap_or(&file);
        out.push((name.clone(), shell_path(&dx_path::manifest(dir)).into()));
    }
    let mut paths: BTreeMap<&str, Vec<PathBuf>> = BTreeMap::new();
    for (name, key) in &descriptor.env_path {
        paths.entry(name).or_default().push(locate(resolver, key)?);
    }
    for (name, found) in paths {
        out.push((name.to_owned(), join_paths(found).map_err(bad)?));
    }
    for (name, source) in &descriptor.env_save {
        out.push((name.clone(), env(source).unwrap_or_default()));
    }
    for prepend in &descriptor.env_prepend {
        let file = locate(resolver, &prepend.key)?;
        let dir = file.parent().unwrap_or(&file).join(&prepend.subdirectory);
        if dir.is_dir() {
            let inherited = env(&prepend.name).filter(|value| !value.is_empty());
            let rest = inherited.iter().flat_map(split_paths);
            let joined = join_paths(iter::once(dir).chain(rest)).map_err(bad)?;
            out.push((prepend.name.clone(), joined));
        }
    }
    for (name, value) in &descriptor.env_default {
        if env(name).is_none_or(|current| current.is_empty()) {
            out.push((name.clone(), value.into()));
        }
    }
    if let Some(ref key) = descriptor.path_dir {
        let file = locate(resolver, key)?;
        let dir = file.parent().unwrap_or(&file).to_path_buf();
        // Why: an empty PATH splits into one empty entry, which means the working directory.
        let inherited = env("PATH").filter(|path| !path.is_empty());
        let rest = inherited.iter().flat_map(split_paths);
        let path = join_paths(iter::once(dir).chain(rest)).map_err(bad)?;
        out.push(("PATH".to_owned(), path));
    }
    Ok(out)
}

pub(crate) fn command(
    plan: &Plan,
    unset: &[String],
    env: &[(String, OsString)],
    runfiles: (&str, &Path),
    user_args: &[OsString],
) -> Command {
    let mut command = Command::new(&plan.program);
    let _args: &mut Command = command.args(&plan.args).args(user_args);
    for name in unset {
        let _removed: &mut Command = command.env_remove(name);
    }
    let _envs: &mut Command = command.envs(env.iter().map(|pair| (&pair.0, &pair.1)));
    let stale: &[&str] = if runfiles.0 == "RUNFILES_DIR" {
        &["RUNFILES_MANIFEST_FILE", "RUNFILES_MANIFEST_ONLY"]
    } else {
        &["RUNFILES_DIR"]
    };
    for name in stale {
        let _removed: &mut Command = command.env_remove(name);
    }
    let _runfiles: &mut Command = command.env(runfiles.0, runfiles.1);
    command
}

pub(crate) fn run(exe: &Path, user_args: &[OsString]) -> io::Result<i32> {
    run_with(exe, user_args, Resolver::for_environment)
}

pub(crate) fn run_with(
    exe: &Path,
    user_args: &[OsString],
    inherited: fn() -> io::Result<Resolver>,
) -> io::Result<i32> {
    use dx_error::stdio;
    let resolver = Resolver::for_executable(exe).or_else(|missing| inherited().or(Err(missing)));
    let path = resolver
        .as_ref()
        .map_or_else(|_| descriptor_path(exe), |found| descriptor_for(found, exe));
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => {
            return Err(match resolver {
                Err(missing) => missing,
                Ok(_) => io::Error::new(error.kind(), format!("{}: {error}", path.display())),
            });
        }
    };
    let descriptor = parse(&text)?;
    if let Some(ref message) = descriptor.fail {
        stdio::eprint_line(format_args!("{message}"));
        return Ok(2);
    }
    if !descriptor.multicall.is_empty() {
        return hand_over(|| multicall(exe, &descriptor.multicall, user_args));
    }
    let (found, moved) = in_own_tree(resolver?, &descriptor)?;
    let mut plan = plan(&found, &descriptor, &|name| var_os(name))?;
    plan.args = arguments(&descriptor, mem::take(&mut plan.args), user_args);
    let mut child = child_env(&found, &descriptor, &|name| var_os(name))?;
    child.extend(moved);
    start(&plan, &descriptor.unset, &child, found.env()).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("cannot run {}: {error}", plan.program.display()),
        )
    })
}

type Moved = (Resolver, Vec<(String, OsString)>);

fn in_own_tree(resolver: Resolver, descriptor: &Descriptor) -> io::Result<Moved> {
    let own = own_tree::enter(&resolver, &descriptor.copies, &|name| var_os(name))?;
    Ok(own.map_or((resolver, Vec::new()), |tree| (tree.resolver, tree.env)))
}

fn beside(exe: &Path, program: &str) -> PathBuf {
    let mut path = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    for part in Path::new(program).components() {
        if part == Component::ParentDir {
            path = path.parent().map(Path::to_path_buf).unwrap_or_default();
        } else {
            path.push(part);
        }
    }
    path
}

pub(crate) fn multicall(exe: &Path, programs: &[String], user_args: &[OsString]) -> Command {
    let paths: Vec<PathBuf> = programs
        .iter()
        .map(|program| beside(exe, program))
        .collect();
    let chosen = paths
        .iter()
        .find(|path| path.is_file())
        .or_else(|| paths.first());
    let mut command = Command::new(chosen.cloned().unwrap_or_default());
    let _args: &mut Command = command.arg(dx_path::ARGV0_FLAG).arg(exe).args(user_args);
    command
}

fn start(
    plan: &Plan,
    unset: &[String],
    env: &[(String, OsString)],
    runfiles: (&str, &Path),
) -> io::Result<i32> {
    hand_over(|| command(plan, unset, env, runfiles, &[]))
}

#[cfg(unix)]
fn hand_over(build: impl FnOnce() -> Command) -> io::Result<i32> {
    use std::os::unix::process::CommandExt as _;
    Err(build().exec())
}

#[cfg(windows)]
fn hand_over(build: impl FnOnce() -> Command) -> io::Result<i32> {
    use dx_process_core::lifecycle::run_command_streamed;
    Ok(run_command_streamed(&build())?.shell_code())
}

pub(crate) fn invoked_path(
    argv0: &Path,
    found: fn() -> io::Result<PathBuf>,
) -> io::Result<PathBuf> {
    if argv0.parent() == Some(Path::new("")) {
        return found();
    }
    Ok(argv0.to_path_buf())
}

pub(crate) fn run_from_env() -> io::Result<i32> {
    let argv: Vec<OsString> = args_os().collect();
    let argv0 = argv.first().ok_or_else(|| bad("no argv[0]"))?;
    let exe = invoked_path(Path::new(argv0), current_exe)?;
    run(&exe, argv.get(1..).unwrap_or_default())
}
