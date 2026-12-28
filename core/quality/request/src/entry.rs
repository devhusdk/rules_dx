use crate::request::{self, Listed, Lists, RealRequest, RequestTool};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Reverse;
use quality_exec_schema::schema::UpstreamReports;
use quality_plan_types::entry::{Flags, RunnerError};
use std::fs;
use std::path::{Path, PathBuf};

#[inline]
pub fn read_request(request_path: &str, tools: &[&str]) -> Result<RealRequest, RunnerError> {
    let bytes = fs::read(request_path).map_err(|error| RunnerError::UnreadableRequest {
        detail: error.to_string(),
        path: request_path.to_owned(),
    })?;
    request::parse_real_request(&bytes, &Lists::new())
        .and_then(|request| request.check_tools(tools).map(|()| request))
        .map_err(|error| RunnerError::BadRequest {
            detail: error.to_string(),
        })
}

#[derive(Debug, Default)]
pub struct Group {
    pub flags: Flags,
    pub json: String,
    pub lists: Lists,
}

impl Group {
    #[inline]
    #[must_use]
    pub fn has_request(&self) -> bool {
        !self.json.is_empty() || !self.lists.is_empty()
    }

    #[inline]
    pub fn request(&self) -> Result<RealRequest, String> {
        request::parse_real_request(self.json.as_bytes(), &self.lists)
            .map_err(|error| format!("invalid request: {error}"))
    }
}

#[derive(Debug)]
pub struct Invocation {
    pub flags: Flags,
    pub request: RealRequest,
}

#[inline]
pub fn groups(args: &[String], names: &[&str]) -> Result<Vec<Group>, String> {
    let mut groups: Vec<Group> = Vec::new();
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
            groups.push(Group::default());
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
            group.flags.take(arg, remaining.next())?;
        }
    }
    Ok(groups)
}

#[inline]
pub fn invocations(
    args: &[String],
    names: &[&str],
    tools: &[&str],
) -> Result<Vec<Invocation>, String> {
    groups(args, names)?
        .into_iter()
        .map(|group| {
            let request = group.request()?;
            request
                .check_tools(tools)
                .map_err(|error| format!("invalid request: {error}"))?;
            Ok(Invocation {
                request,
                flags: group.flags,
            })
        })
        .collect()
}

#[inline]
pub fn listed_resolves(request: &RealRequest) -> Result<Vec<(String, String)>, RunnerError> {
    let staged: BTreeSet<&String> = request
        .sources
        .iter()
        .chain(&request.siblings)
        .map(|pair| &pair.0)
        .collect();
    let mut listed = listed_files(request)?;
    listed.retain(|pair| !staged.contains(&pair.0));
    Ok(listed)
}

#[inline]
pub fn listed_files(request: &RealRequest) -> Result<Vec<(String, String)>, RunnerError> {
    let mut taken: BTreeSet<String> = request.resolves.iter().map(|pair| pair.0.clone()).collect();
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

#[inline]
pub fn read_tool_list(tool_id: &str, list: &Listed) -> Result<Vec<(String, String)>, RunnerError> {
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

#[inline]
pub fn listed_names(tool_id: &str, entry: &RequestTool) -> Result<BTreeSet<String>, RunnerError> {
    entry
        .name_lists
        .iter()
        .flat_map(|list| list.text.lines().map(move |line| (list, line)))
        .filter(|(_, line)| !line.is_empty())
        .map(|(list, line)| match dx_path_core::reject_reason(line) {
            Some(reason) => Err(RunnerError::UnreadableToolFile {
                detail: format!("path {line:?}: {reason}"),
                rel: list.name.clone(),
                tool: tool_id.to_owned(),
            }),
            None => Ok(line.to_owned()),
        })
        .collect()
}

#[inline]
pub fn listed_dll_dirs(entry: &RequestTool) -> Vec<PathBuf> {
    entry
        .dll_lists
        .iter()
        .flat_map(|list| list.text.lines())
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[inline]
#[must_use]
pub fn listed_search_paths(entry: &RequestTool) -> Vec<PathBuf> {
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
pub enum ClasspathRole {
    Owned,
    Runtime,
    Compile,
    Fallback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClasspathJar {
    pub exec: String,
    pub owner: String,
    pub role: ClasspathRole,
    pub short_path: String,
}

#[inline]
pub fn read_classpath_list(tool_id: &str, list: &Listed) -> Result<Vec<ClasspathJar>, RunnerError> {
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
            "fallback" => ClasspathRole::Fallback,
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

#[inline]
pub fn unique(pairs: Vec<(String, String)>) -> Result<BTreeMap<String, String>, RunnerError> {
    let mut out = BTreeMap::new();
    for (workspace, exec) in pairs {
        if out.contains_key(&workspace) {
            return Err(RunnerError::PipelineFailed {
                detail: format!("duplicate file: {workspace}"),
            });
        }
        let _unused = out.insert(workspace, exec);
    }
    Ok(out)
}

#[inline]
#[must_use]
pub fn upstream_reports(entry: &RequestTool) -> UpstreamReports {
    UpstreamReports {
        files: entry
            .files
            .iter()
            .filter(|pair| quality_plan_types::reads_file(&pair.0))
            .cloned()
            .collect(),
        reports: entry
            .upstream
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
    }
}

#[cfg(test)]
#[path = "entry_tests.rs"]
mod tests;
