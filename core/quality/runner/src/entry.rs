use crate::real;
use crate::real::PathTool;
use crate::request;
use crate::request::{Listed, Lists, RealRequest};
use crate::{
    FileInput, QualityResult,
    real::{RealBackend, RealTool, SpawnFn},
    request::RequestTool,
};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Reverse;
use quality_result::encode_validated;
use std::env;
use std::fs;
use std::fs::DirEntry;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunnerError {
    #[error("{message}")]
    Args { message: String },
    #[error("invalid request: {detail}")]
    BadRequest { detail: String },
    #[error("exec failed: {0}")]
    ExecFailed(String),
    #[error("invalid result: {detail}")]
    InvalidResult { detail: String },
    #[error("pipeline failed: {detail}")]
    PipelineFailed { detail: String },
    #[error("cannot read request {path:?}: {detail}")]
    UnreadableRequest { detail: String, path: String },
    #[error("cannot read resolve {workspace:?}: {detail}")]
    UnreadableResolve { detail: String, workspace: String },
    #[error("cannot read sibling {workspace:?}: {detail}")]
    UnreadableSibling { detail: String, workspace: String },
    #[error("cannot read {workspace:?}: {detail}")]
    UnreadableSource { detail: String, workspace: String },
    #[error("cannot read tool file {rel:?} for {tool:?}: {detail}")]
    UnreadableToolFile {
        detail: String,
        rel: String,
        tool: String,
    },
    #[error("cannot write {output:?}: {detail}")]
    UnwritableOutput { detail: String, output: String },
}

#[derive(Debug, Default)]
pub(crate) struct SourcePaths<'src> {
    execs: BTreeSet<&'src str>,
    rels: BTreeSet<&'src str>,
}

impl<'src> SourcePaths<'src> {
    pub(crate) fn has_rel(&self, rel: &str) -> bool {
        self.rels.contains(rel)
    }

    pub(crate) fn of(sources: &'src [(String, String)]) -> Self {
        Self {
            execs: sources.iter().map(|pair| pair.1.as_str()).collect(),
            rels: sources.iter().map(|pair| pair.0.as_str()).collect(),
        }
    }
}

fn absolute(cwd: Option<&Path>, path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        match cwd {
            Some(base) => base.join(path),
            None => path,
        }
    }
}

pub(crate) fn listed_resolves(request: &RealRequest) -> Result<Vec<(String, String)>, RunnerError> {
    let mut taken: BTreeSet<String> = request
        .sources
        .iter()
        .chain(&request.siblings)
        .chain(&request.resolves)
        .map(|pair| pair.0.clone())
        .collect();
    let mut out = request.resolves.clone();
    for resolve_list in &request.resolve_lists {
        let unreadable = |detail: String| RunnerError::UnreadableResolve {
            detail,
            workspace: resolve_list.list.name.clone(),
        };
        let roots = resolve_list
            .strip_roots
            .as_ref()
            .map(strip_roots)
            .unwrap_or_default();
        for line in resolve_list
            .list
            .text
            .lines()
            .filter(|line| !line.is_empty())
        {
            let (listed, exec) = line
                .split_once('\t')
                .ok_or_else(|| unreadable(format!("line {line:?} is not workspace<TAB>exec")))?;
            let listed_free = configuration_free(listed);
            let workspace = roots
                .iter()
                .find_map(|root| listed_free.strip_prefix(root.as_str()))
                .unwrap_or(listed);
            if let Some(reason) = dx_path_core::reject_reason(workspace) {
                return Err(unreadable(format!("path {workspace:?}: {reason}")));
            }
            let kept = resolve_list.extensions.is_empty()
                || Path::new(workspace).extension().is_some_and(|ext| {
                    resolve_list
                        .extensions
                        .iter()
                        .any(|want| ext == want.as_str())
                });
            if kept && taken.insert(workspace.to_owned()) {
                out.push((workspace.to_owned(), exec.to_owned()));
            }
        }
    }
    Ok(out)
}

fn read_inputs(
    mappings: &[(String, String)],
    unreadable: fn(String, String) -> RunnerError,
) -> Result<Vec<FileInput>, RunnerError> {
    let mut inputs = Vec::with_capacity(mappings.len());
    for row in mappings {
        let workspace = &row.0;
        let exec = &row.1;
        let bytes =
            fs::read(exec).map_err(|error| unreadable(workspace.clone(), error.to_string()))?;
        inputs.push(FileInput {
            bytes,
            path: workspace.clone(),
        });
    }
    Ok(inputs)
}

fn configuration_free(path: &str) -> String {
    match path
        .strip_prefix("bazel-out/")
        .and_then(|rest| rest.split_once('/'))
    {
        Some((_, tail)) => format!("bazel-out/{tail}"),
        None => path.to_owned(),
    }
}

fn strip_roots(list: &Listed) -> Vec<String> {
    let mut roots: Vec<String> = list
        .text
        .lines()
        .filter(|line| !line.is_empty())
        .map(|root| configuration_free(&format!("{root}/")))
        .collect();
    roots.sort_by_key(|root| Reverse(root.len()));
    roots
}

fn read_tool_directory(rel: &str, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) -> io::Result<()> {
    let mut children: Vec<DirEntry> = fs::read_dir(dir)?.collect::<io::Result<_>>()?;
    children.sort_by_key(DirEntry::file_name);
    for child in children {
        let child_rel = format!("{rel}/{}", child.file_name().to_string_lossy());
        if child.path().is_dir() {
            read_tool_directory(&child_rel, &child.path(), out)?;
        } else {
            out.push((child_rel, fs::read(child.path())?));
        }
    }
    Ok(())
}

pub(crate) fn tool_directory_paths(
    rel: &str,
    dir: &Path,
    out: &mut Vec<(String, String)>,
) -> io::Result<()> {
    let mut children: Vec<DirEntry> = fs::read_dir(dir)?.collect::<io::Result<_>>()?;
    children.sort_by_key(DirEntry::file_name);
    for child in children {
        let child_rel = format!("{rel}/{}", child.file_name().to_string_lossy());
        if child.path().is_dir() {
            tool_directory_paths(&child_rel, &child.path(), out)?;
        } else {
            out.push((child_rel, child.path().display().to_string()));
        }
    }
    Ok(())
}

pub(crate) fn read_tool_list(
    tool_id: &str,
    list: &Listed,
) -> Result<Vec<(String, String)>, RunnerError> {
    let unreadable = |detail: String| RunnerError::UnreadableToolFile {
        detail,
        rel: list.name.clone(),
        tool: tool_id.to_owned(),
    };
    list.text
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            line.split_once('\t')
                .map(|(rel, exec)| (rel.to_owned(), exec.to_owned()))
                .ok_or_else(|| unreadable(format!("line {line:?} is not rel<TAB>exec")))
        })
        .collect()
}

pub(crate) fn listed_dll_dirs(entry: &RequestTool) -> Vec<PathBuf> {
    entry
        .dll_lists
        .iter()
        .flat_map(|list| list.text.lines())
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

pub(crate) fn listed_search_paths(entry: &RequestTool) -> Vec<PathBuf> {
    let mut out = entry.search_paths.clone();
    for search in &entry.search_lists {
        let mut keyed: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for line in search.list.text.lines().filter(|line| !line.is_empty()) {
            match line.split_once('\t') {
                Some((key, path)) => keyed
                    .entry(key.to_owned())
                    .or_default()
                    .push(PathBuf::from(path)),
                None => out.push(PathBuf::from(line)),
            }
        }
        if let Some(keys) = search.keys.as_ref() {
            for key in keys.text.lines() {
                if let Some(paths) = keyed.remove(key) {
                    out.extend(paths);
                }
            }
        }
    }
    let mut seen = BTreeSet::new();
    out.retain(|path| seen.insert(path.clone()));
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClasspathRole {
    Owned,
    Runtime,
    Compile,
    Extra,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClasspathJar {
    pub(crate) exec: String,
    pub(crate) owner: String,
    pub(crate) role: ClasspathRole,
    pub(crate) short_path: String,
}

pub(crate) fn read_classpath_list(
    tool_id: &str,
    list: &Listed,
) -> Result<Vec<ClasspathJar>, RunnerError> {
    let unreadable = |detail: String| RunnerError::UnreadableToolFile {
        detail,
        rel: list.name.clone(),
        tool: tool_id.to_owned(),
    };
    let mut jars = Vec::new();
    for line in list.text.lines().filter(|line| !line.is_empty()) {
        let malformed = || {
            unreadable(format!(
                "line {line:?} is not role<TAB>owner<TAB>short_path<TAB>exec"
            ))
        };
        let mut fields = line.splitn(4, '\t');
        let (Some(role), Some(owner), Some(short_path), Some(exec)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(malformed());
        };
        let role = match role {
            "owned" => ClasspathRole::Owned,
            "runtime" => ClasspathRole::Runtime,
            "compile" => ClasspathRole::Compile,
            "extra" => ClasspathRole::Extra,
            _ => return Err(malformed()),
        };
        if short_path.is_empty() || exec.is_empty() {
            return Err(malformed());
        }
        jars.push(ClasspathJar {
            exec: exec.to_owned(),
            owner: owner.to_owned(),
            role,
            short_path: short_path.to_owned(),
        });
    }
    Ok(jars)
}

fn jar_key(short_path: &str) -> String {
    let (dir, base) = short_path.rsplit_once('/').unwrap_or(("", short_path));
    let name = base.strip_prefix("header_").unwrap_or(base);
    let name = ["-hjar.jar", "-ijar.jar"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .map_or_else(|| name.to_owned(), |stem| format!("{stem}.jar"));
    format!("{dir}/{name}")
}

pub(crate) fn auxiliary_classpath(tool_id: &str, jars: &[ClasspathJar]) -> Vec<(String, String)> {
    let of = |role: ClasspathRole| jars.iter().filter(move |jar| jar.role == role);
    let owned: BTreeSet<&str> = of(ClasspathRole::Owned)
        .map(|jar| jar.exec.as_str())
        .collect();
    let mut keys: BTreeSet<String> = BTreeSet::new();
    let mut owners: BTreeSet<&str> = BTreeSet::new();
    let mut auxiliary: BTreeMap<&str, &ClasspathJar> = BTreeMap::new();
    for jar in of(ClasspathRole::Owned).chain(of(ClasspathRole::Runtime)) {
        if jar.role == ClasspathRole::Runtime {
            if owned.contains(jar.exec.as_str()) {
                continue;
            }
            _ = auxiliary.insert(&jar.exec, jar);
        }
        _ = keys.insert(jar_key(&jar.short_path));
        if !jar.owner.is_empty() {
            _ = owners.insert(&jar.owner);
        }
    }
    for jar in of(ClasspathRole::Compile) {
        if owned.contains(jar.exec.as_str())
            || auxiliary.contains_key(jar.exec.as_str())
            || keys.contains(&jar_key(&jar.short_path))
            || (!jar.owner.is_empty() && owners.contains(jar.owner.as_str()))
        {
            continue;
        }
        let _unused = auxiliary.insert(&jar.exec, jar);
    }
    for jar in of(ClasspathRole::Extra) {
        if !owned.contains(jar.exec.as_str()) {
            let _unused = auxiliary.entry(&jar.exec).or_insert(jar);
        }
    }
    auxiliary
        .values()
        .enumerate()
        .map(|(index, jar)| {
            let basename = jar
                .short_path
                .rsplit_once('/')
                .map_or(jar.short_path.as_str(), |(_, base)| base);
            (
                format!("dx-{tool_id}/aux/{index}-{basename}"),
                jar.exec.clone(),
            )
        })
        .collect()
}

pub(crate) fn dep_entries(
    tool_id: &str,
    entry: &RequestTool,
    sources: &SourcePaths<'_>,
    staged: &mut BTreeSet<String>,
) -> Result<Vec<(String, String)>, RunnerError> {
    let mut listed = Vec::new();
    for list in &entry.dep_lists {
        listed.extend(read_tool_list(tool_id, list)?);
    }
    let mut classpath = Vec::new();
    for list in &entry.classpath_lists {
        classpath.extend(read_classpath_list(tool_id, list)?);
    }
    listed.extend(auxiliary_classpath(tool_id, &classpath));
    let mut dep_execs: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for (rel, exec) in listed {
        if sources.rels.contains(rel.as_str())
            || sources.execs.contains(exec.as_str())
            || dep_execs.contains(&exec)
            || !staged.insert(rel.clone())
        {
            continue;
        }
        let _unused = dep_execs.insert(exec.clone());
        out.push((rel, exec));
    }
    Ok(out)
}

fn real_tool(
    tool_id: &str,
    entry: &RequestTool,
    cwd: Option<&Path>,
    sources: &SourcePaths<'_>,
) -> Result<RealTool, RunnerError> {
    let binary = entry
        .binary
        .clone()
        .map(|binary| absolute(cwd, binary))
        .unwrap_or_default();
    let mut tool_files = Vec::with_capacity(entry.files.len());
    let mut staged: BTreeSet<String> = BTreeSet::new();
    for row in &entry.files {
        let rel = &row.0;
        let exec = &row.1;
        stage_tool_file(tool_id, rel, exec, &mut tool_files)?;
        let _unused = staged.insert(rel.clone());
    }
    for list in &entry.file_lists {
        for (rel, exec) in read_tool_list(tool_id, list)? {
            if sources.rels.contains(rel.as_str()) || !staged.insert(rel.clone()) {
                continue;
            }
            stage_tool_file(tool_id, &rel, &exec, &mut tool_files)?;
        }
    }
    for (rel, exec) in dep_entries(tool_id, entry, sources, &mut staged)? {
        stage_tool_file(tool_id, &rel, &exec, &mut tool_files)?;
    }
    Ok(RealTool {
        binary,
        extra_env: entry.env.clone(),
        config_rel: entry.config_rel.clone(),
        dll_dirs: listed_dll_dirs(entry)
            .into_iter()
            .map(|dir| absolute(cwd, dir))
            .collect(),
        edition: entry.edition.clone(),
        dialect: entry.dialect.clone(),
        args: entry.args.clone(),
        tool_files,
        upstream_diagnostics: entry
            .upstream
            .iter()
            .map(|exec| absolute(cwd, exec.clone()))
            .collect(),
        search_paths: listed_search_paths(entry)
            .into_iter()
            .map(|dir| site_packages(absolute(cwd, dir)))
            .collect(),
        path_tools: entry
            .path_tools
            .iter()
            .map(|helper| PathTool {
                binary: absolute(cwd, helper.binary.clone()),
                ..helper.clone()
            })
            .collect(),
    })
}

#[inline]
pub fn run_request(
    request: &RealRequest,
    output: &str,
    shard: Option<&str>,
    spawn: SpawnFn,
) -> Result<(), RunnerError> {
    let cwd = env::current_dir().ok();
    let files = read_sources(&request.sources)?;
    let sibling_files = read_inputs(&request.siblings, unreadable_sibling)?;
    let resolves = listed_resolves(request)?;
    let resolve_files = read_inputs(&resolves, unreadable_resolve)?;
    let mut tools: BTreeMap<String, RealTool> = BTreeMap::new();
    let source_paths = SourcePaths::of(&request.sources);
    for (tool_id, entry) in &request.tools {
        let _unused = tools.insert(
            tool_id.clone(),
            real_tool(tool_id, entry, cwd.as_deref(), &source_paths)?,
        );
    }
    let scratch_parent = request
        .scratch_parent
        .as_ref()
        .map_or_else(env::temp_dir, PathBuf::from);
    let backend = RealBackend::new(tools, scratch_parent)
        .with_spawn(spawn)
        .with_shard(shard.unwrap_or_default())
        .with_unsafe_fixes(request.unsafe_fixes);
    let result = real::run_real_pipeline_with_resolve(
        &request.producer,
        &request.capability,
        &request.stages,
        &files,
        &sibling_files,
        &resolve_files,
        &backend,
    )
    .map_err(|error| RunnerError::PipelineFailed {
        detail: error.to_string(),
    })?;
    write_result(&result, output)
}

#[inline]
pub fn read_request(request_path: &str) -> Result<RealRequest, RunnerError> {
    let bytes = fs::read(request_path).map_err(|error| RunnerError::UnreadableRequest {
        detail: error.to_string(),
        path: request_path.to_owned(),
    })?;
    request::parse_real_request(&bytes, &Lists::new()).map_err(|error| RunnerError::BadRequest {
        detail: error.to_string(),
    })
}

#[derive(Debug, Default)]
struct Pending {
    flags: BTreeMap<String, String>,
    json: String,
    lists: Lists,
}

#[derive(Debug)]
pub struct Invocation {
    pub flags: BTreeMap<String, String>,
    pub request: RealRequest,
}

impl Invocation {
    #[inline]
    pub fn flag(&self, name: &str) -> Result<&str, String> {
        self.flags
            .get(name)
            .map(String::as_str)
            .ok_or_else(|| format!("missing {name}"))
    }
}

#[inline]
pub fn invocations(args: &[String], names: &[&str]) -> Result<Vec<Invocation>, String> {
    let mut groups: Vec<Pending> = Vec::new();
    let mut list: Option<String> = None;
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        let known = names.contains(&arg.as_str())
            || ["--json=", "--list=", "--line="]
                .iter()
                .any(|prefix| arg.starts_with(prefix));
        if !known {
            return Err(format!("unknown argument {arg}"));
        }
        if arg == "--output" {
            groups.push(Pending::default());
            list = None;
        }
        let group = groups
            .last_mut()
            .ok_or_else(|| format!("{arg} comes before --output"))?;
        if let Some(piece) = arg.strip_prefix("--json=") {
            group.json.push_str(piece);
        } else if let Some(name) = arg.strip_prefix("--list=") {
            if group.lists.insert(name.to_owned(), String::new()).is_some() {
                return Err(format!("list {name} given twice"));
            }
            list = Some(name.to_owned());
        } else if let Some(line) = arg.strip_prefix("--line=") {
            let name = list
                .as_ref()
                .ok_or_else(|| format!("{arg} comes before --list"))?;
            let text = group.lists.entry(name.clone()).or_default();
            text.push_str(line);
            text.push('\n');
        } else {
            let value = remaining
                .next()
                .ok_or_else(|| format!("{arg} needs a value"))?;
            if group.flags.insert(arg.clone(), value.clone()).is_some() {
                return Err(format!("{arg} given twice"));
            }
        }
    }
    groups
        .into_iter()
        .map(|group| {
            let request = request::parse_real_request(group.json.as_bytes(), &group.lists)
                .map_err(|error| format!("invalid request: {error}"))?;
            Ok(Invocation {
                flags: group.flags,
                request,
            })
        })
        .collect()
}

pub(crate) fn read_siblings(siblings: &[(String, String)]) -> Result<Vec<FileInput>, RunnerError> {
    read_inputs(siblings, unreadable_sibling)
}

pub(crate) fn read_resolves(resolves: &[(String, String)]) -> Result<Vec<FileInput>, RunnerError> {
    read_inputs(resolves, unreadable_resolve)
}

#[inline]
pub fn read_sources(sources: &[(String, String)]) -> Result<Vec<FileInput>, RunnerError> {
    read_inputs(sources, unreadable_source)
}

pub(crate) fn write_result(result: &QualityResult, output: &str) -> Result<(), RunnerError> {
    let encoded = encode_validated(result).map_err(|error| RunnerError::InvalidResult {
        detail: error.to_string(),
    })?;
    dx_atomic_fs_core::write_scratch(Path::new(output), &encoded).map_err(|error| {
        RunnerError::UnwritableOutput {
            detail: error.to_string(),
            output: output.to_owned(),
        }
    })
}

pub(crate) fn site_packages(dir: PathBuf) -> PathBuf {
    let lib = dir.join("lib");
    if let Ok(entries) = fs::read_dir(&lib) {
        let mut found: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("site-packages"))
            .filter(|path| path.is_dir())
            .collect();
        found.sort();
        if let Some(first) = found.into_iter().next() {
            return first;
        }
    }
    dir
}

pub(crate) fn stage_tool_file(
    tool_id: &str,
    rel: &str,
    exec: &str,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), RunnerError> {
    let unreadable = |error: io::Error| RunnerError::UnreadableToolFile {
        detail: error.to_string(),
        rel: rel.to_owned(),
        tool: tool_id.to_owned(),
    };
    if Path::new(exec).is_dir() {
        read_tool_directory(rel, Path::new(exec), out).map_err(unreadable)
    } else {
        out.push((rel.to_owned(), fs::read(exec).map_err(unreadable)?));
        Ok(())
    }
}

const fn unreadable_resolve(workspace: String, detail: String) -> RunnerError {
    RunnerError::UnreadableResolve { detail, workspace }
}

const fn unreadable_sibling(workspace: String, detail: String) -> RunnerError {
    RunnerError::UnreadableSibling { detail, workspace }
}

const fn unreadable_source(workspace: String, detail: String) -> RunnerError {
    RunnerError::UnreadableSource { detail, workspace }
}

#[cfg(test)]
#[path = "entry_tests.rs"]
mod tests;
