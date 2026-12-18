use super::records::json_records;
use super::unloaded::{broken_packages, names_main_package};
use super::{loads_query, packages_argv};
use crate::resolve::{QueryResult, QueryRunner, fetch_options};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::RefCell;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

const MAIN_MAPPING: [&str; 2] = ["dump_repo_mapping", ""];

const ALL_REPOS: [&str; 3] = ["show_repo", "--all_repos", "--output=streamed_jsonproto"];

pub(crate) const NO_REMOTE_REPOS: [&str; 1] = ["--noremote_accept_cached"];

struct ModuleRead {
    argv: Vec<String>,
    cwd: PathBuf,
    result: QueryResult,
}

#[derive(Default)]
pub(crate) struct ModuleReads(RefCell<Vec<ModuleRead>>);

impl ModuleReads {
    pub(crate) fn keep(&self, argv: &[String], cwd: &Path, result: &QueryResult) {
        let read = |tail: &[&str]| {
            argv.len() > tail.len()
                && argv
                    .iter()
                    .rev()
                    .zip(tail.iter().rev())
                    .all(|(arg, want)| arg == want)
        };
        if result.code == Some(0i32)
            && argv.iter().any(|arg| arg == "mod")
            && (argv.windows(2).any(|pair| pair == MAIN_MAPPING) || read(&ALL_REPOS))
        {
            self.0.borrow_mut().push(ModuleRead {
                argv: argv.to_vec(),
                cwd: cwd.to_path_buf(),
                result: result.clone(),
            });
        }
    }

    pub(crate) fn drain(&self) -> Self {
        Self(RefCell::new(self.0.take()))
    }

    fn take(&self, argv: &[String], cwd: &Path) -> Option<QueryResult> {
        let mut reads = self.0.borrow_mut();
        let at = reads
            .iter()
            .position(|read| read.argv == argv && read.cwd == cwd)?;
        Some(reads.swap_remove(at).result)
    }
}

struct Definitions {
    apparent: HashMap<String, Vec<String>>,
    canonical: HashMap<String, String>,
    labels: HashMap<String, Vec<String>>,
    modules: HashMap<String, Vec<String>>,
}

fn mapping_command<'repo>(repos: impl IntoIterator<Item = &'repo str>) -> Vec<String> {
    let modules: BTreeSet<&str> = repos
        .into_iter()
        .filter(|repo| !repo.is_empty() && is_module(repo))
        .collect();
    MAIN_MAPPING
        .into_iter()
        .chain(modules)
        .map(str::to_owned)
        .collect()
}

fn module_deps(repo: &str, line: &str) -> Option<Vec<String>> {
    let Ok(Value::Object(mapping)) = serde_json::from_str::<Value>(line) else {
        return None;
    };
    let mut deps: Vec<String> = mapping
        .values()
        .filter_map(Value::as_str)
        .filter(|dep| !dep.is_empty() && *dep != repo)
        .map(|dep| format!("@@{dep}//:BUILD"))
        .collect();
    deps.sort_unstable();
    deps.dedup();
    Some(deps)
}

impl Definitions {
    fn repo_of<'a>(&'a self, label: &'a str) -> Option<&'a str> {
        let (repo, _) = label.split_once("//")?;
        match repo.strip_prefix("@@") {
            Some(canonical) => Some(canonical),
            None if repo.is_empty() => Some(""),
            None => self
                .canonical
                .get(repo.strip_prefix('@')?)
                .map(String::as_str),
        }
    }

    fn named_by(&self, repo: &str) -> Vec<String> {
        let extension = repo.rsplit_once('+').map(|(extension, _)| extension);
        let resolved = |label: &String| {
            let sibling = label
                .strip_prefix('@')
                .filter(|tail| !tail.starts_with('@'))
                .and_then(|tail| tail.split_once("//"))
                .filter(|(name, _)| !self.canonical.contains_key(*name))
                .zip(extension)
                .map(|((name, rest), extension)| (format!("{extension}+{name}"), rest))
                .filter(|(sibling, _)| self.labels.contains_key(sibling));
            match sibling {
                Some((sibling, rest)) => format!("@@{sibling}//{rest}"),
                None => label.clone(),
            }
        };
        self.labels
            .get(repo)
            .into_iter()
            .flatten()
            .flat_map(|label| self.forms(&resolved(label)))
            .collect()
    }

    fn forms(&self, label: &str) -> Vec<String> {
        if let Some(main) = label.strip_prefix("@@//") {
            return vec![format!("//{main}")];
        }
        let Some((repo, rest)) = label
            .strip_prefix("@@")
            .and_then(|tail| tail.split_once("//"))
        else {
            return vec![label.to_owned()];
        };
        core::iter::once(label.to_owned())
            .chain(
                self.apparent
                    .get(repo)
                    .into_iter()
                    .flatten()
                    .map(|name| format!("@{name}//{rest}")),
            )
            .collect()
    }
}

#[derive(Default)]
pub(crate) struct Unfetched {
    pub(crate) loads: BTreeSet<String>,
    pub(crate) packages: BTreeSet<String>,
    pub(crate) repos: BTreeSet<String>,
    pub(crate) users: BTreeSet<String>,
}

pub(crate) fn unfetched(workspace: &Path, stderr: &[u8]) -> Unfetched {
    let mut found = Unfetched {
        packages: broken_packages(workspace, stderr)
            .into_iter()
            .flatten()
            .map(|package| format!("//{package}:all"))
            .collect(),
        ..Unfetched::default()
    };
    let text = String::from_utf8_lossy(stderr);
    for line in text.lines().filter_map(|line| line.strip_prefix("ERROR: ")) {
        for (marker, end) in [
            ("no such package '@@", "//"),
            ("fetch of repository '", "'"),
        ] {
            if let Some(repo) = quoted_after(line, marker, end) {
                let _inserted = found.repos.insert(repo.to_owned());
            }
        }
        if !line.contains("download is disabled") {
            continue;
        }
        if let Some(user) = quoted_after(line, "referenced by '", "'") {
            let _user = found.users.insert(user.to_owned());
        } else if !names_main_package(workspace, line)
            && let Some(repo) = quoted_after(line, "no such package '@@", "//")
        {
            let _load = found.loads.insert(repo.to_owned());
        }
    }
    found
}

fn quoted_after<'line>(line: &'line str, marker: &str, end: &str) -> Option<&'line str> {
    line.split_once(marker)
        .and_then(|(_, tail)| tail.split_once(end))
        .map(|(found, _)| found)
        .filter(|found| !found.is_empty())
}

pub(crate) fn launcher_head(argv: &[String]) -> Option<&[String]> {
    let verb = argv.iter().position(|arg| arg == "query")?;
    argv.get(..verb)
}

fn mod_output(
    runner: &dyn QueryRunner,
    reads: &ModuleReads,
    head: &[String],
    options: &[String],
    command: &[&str],
    cwd: &Path,
) -> io::Result<Option<String>> {
    let mut argv = head.to_vec();
    argv.push("mod".to_owned());
    argv.extend(options.iter().cloned());
    argv.extend(command.iter().map(|arg| (*arg).to_owned()));
    let result = match reads.take(&argv, cwd) {
        Some(result) => result,
        None => runner.run_query(&argv, cwd)?,
    };
    Ok(String::from_utf8(result.stdout)
        .ok()
        .filter(|_| result.code == Some(0i32)))
}

fn is_label(text: &str) -> bool {
    (text.starts_with("//") || text.starts_with('@'))
        && text.contains("//")
        && !text.contains(char::is_whitespace)
}

fn labels_in(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) if is_label(text) => out.push(text.clone()),
        Value::String(text) => out.extend(
            text.split('"')
                .skip(1)
                .step_by(2)
                .filter(|quoted| is_label(quoted))
                .map(str::to_owned),
        ),
        Value::Array(items) => items.iter().for_each(|item| labels_in(item, out)),
        Value::Object(fields) => fields
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "name" | "type"))
            .for_each(|(_, item)| labels_in(item, out)),
        _ => {}
    }
}

fn definitions(
    runner: &dyn QueryRunner,
    reads: &ModuleReads,
    head: &[String],
    options: &[String],
    cwd: &Path,
) -> io::Result<Option<Definitions>> {
    let Some(repos) = mod_output(runner, reads, head, options, &ALL_REPOS, cwd)? else {
        return Ok(None);
    };
    let mut labels = HashMap::new();
    for line in repos.lines().filter(|line| !line.trim().is_empty()) {
        let Ok(repo) = serde_json::from_str::<Value>(line) else {
            return Ok(None);
        };
        let Some(name) = repo.get("canonicalName").and_then(Value::as_str) else {
            continue;
        };
        let mut found = Vec::new();
        for attribute in repo
            .get("attribute")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            labels_in(attribute, &mut found);
        }
        found.extend(
            repo.get("repoRuleBzlLabel")
                .and_then(Value::as_str)
                .map(str::to_owned),
        );
        let _previous = labels.insert(name.to_owned(), found);
    }
    let command = mapping_command(labels.keys().map(String::as_str));
    let command: Vec<&str> = command.iter().map(String::as_str).collect();
    let Some(mapping) = mod_output(runner, reads, head, options, &command, cwd)? else {
        return Ok(None);
    };
    let mut lines = mapping.lines();
    let Some(Ok(Value::Object(main))) = lines.next().map(serde_json::from_str::<Value>) else {
        return Ok(None);
    };
    let mut canonical: HashMap<String, String> = HashMap::new();
    let mut apparent: HashMap<String, Vec<String>> = HashMap::new();
    for (name, repo) in main {
        if let Some(repo) = repo.as_str() {
            apparent
                .entry(repo.to_owned())
                .or_default()
                .push(name.clone());
            let _previous = canonical.insert(name, repo.to_owned());
        }
    }
    let modules = command
        .get(MAIN_MAPPING.len()..)
        .unwrap_or_default()
        .iter()
        .zip(lines)
        .filter_map(|(repo, line)| Some(((*repo).to_owned(), module_deps(repo, line)?)))
        .collect();
    Ok(Some(Definitions {
        apparent,
        canonical,
        labels,
        modules,
    }))
}

fn is_module(repo: &str) -> bool {
    !repo.starts_with('+') && repo.matches('+').count() <= 1
}

fn module_mappings(
    runner: &dyn QueryRunner,
    reads: &ModuleReads,
    head: &[String],
    options: &[String],
    cwd: &Path,
    repos: &[&String],
) -> io::Result<HashMap<String, Vec<String>>> {
    let mut command = vec!["dump_repo_mapping"];
    command.extend(repos.iter().map(|repo| repo.as_str()));
    let Some(text) = mod_output(runner, reads, head, options, &command, cwd)? else {
        return Ok(HashMap::new());
    };
    Ok(repos
        .iter()
        .zip(text.lines())
        .filter_map(|(repo, line)| Some(((*repo).clone(), module_deps(repo, line)?)))
        .collect())
}

pub(crate) fn fetch_missing<'target>(
    runner: &dyn QueryRunner,
    head: &[String],
    build_options: &[String],
    cwd: &Path,
    users: impl IntoIterator<Item = &'target str>,
    loads: &BTreeSet<String>,
) -> io::Result<()> {
    let mut fetch = head.to_vec();
    fetch.push("fetch".to_owned());
    let mut users = users.into_iter().peekable();
    if users.peek().is_some() {
        let mut file = tempfile::NamedTempFile::new()?;
        for user in users {
            writeln!(file, "{user}")?;
        }
        drop(runner.run_query(
            &host_fetch_argv(fetch.clone(), build_options, file.path()),
            cwd,
        )?);
    }
    if !loads.is_empty() {
        drop(runner.run_query(&repo_fetch_argv(fetch, build_options, loads), cwd)?);
    }
    Ok(())
}

pub(crate) fn host_fetch_argv(
    fetch_head: Vec<String>,
    build_options: &[String],
    file: &Path,
) -> Vec<String> {
    fetch_argv(
        fetch_head,
        build_options,
        [format!("--target_pattern_file={}", file.display())],
    )
}

pub(crate) fn repo_fetch_argv(
    fetch_head: Vec<String>,
    build_options: &[String],
    repos: &BTreeSet<String>,
) -> Vec<String> {
    fetch_argv(
        fetch_head,
        build_options,
        repos.iter().map(|repo| format!("--repo=@@{repo}")),
    )
}

fn fetch_argv(
    mut fetch_head: Vec<String>,
    build_options: &[String],
    wanted: impl IntoIterator<Item = String>,
) -> Vec<String> {
    fetch_head.extend(build_options.iter().cloned());
    fetch_head.extend(crate::plan::shared_settings("fetch"));
    fetch_head.push("--keep_going".to_owned());
    fetch_head.extend(wanted);
    fetch_head
}

#[derive(Default)]
struct Known {
    nodes: HashSet<String>,
    referenced: BTreeMap<String, BTreeSet<String>>,
    repos: HashSet<String>,
    users: BTreeMap<String, BTreeSet<String>>,
}

impl Known {
    fn add(&mut self, text: &str, defs: &Definitions) -> Option<()> {
        for record in json_records(text)? {
            if let Some(repo) = defs.repo_of(&record.name) {
                let _inserted = self.repos.insert(repo.to_owned());
            }
            for input in record.inputs.iter().filter(|input| input.starts_with('@')) {
                if let Some(repo) = defs.repo_of(input) {
                    let _referenced = self
                        .referenced
                        .entry(repo.to_owned())
                        .or_default()
                        .insert(input.to_string());
                    let _user = self
                        .users
                        .entry(repo.to_owned())
                        .or_default()
                        .insert(record.name.clone());
                }
            }
            self.nodes.extend(record.produced);
            let _inserted = self.nodes.insert(record.name);
        }
        Some(())
    }
}

fn quoted_set(labels: &BTreeSet<String>) -> String {
    let quoted: Vec<String> = labels
        .iter()
        .map(|label| dx_codegen::quote_label(label))
        .collect();
    format!("set({})", quoted.join(" "))
}

fn known_in(result: &QueryResult, defs: &Definitions) -> Option<Known> {
    let mut known = Known::default();
    known.add(core::str::from_utf8(&result.stdout).ok()?, defs)?;
    Some(known)
}

fn closure_of(
    runner: &dyn QueryRunner,
    argv: &[String],
    cwd: &Path,
    labels: &BTreeSet<String>,
    options: &[&str],
) -> io::Result<QueryResult> {
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(loads_query(&format!("deps({})", quoted_set(labels))).as_bytes())?;
    let mut query = packages_argv(argv, file.path());
    query.extend(options.iter().map(|option| (*option).to_owned()));
    runner.run_query(&query, cwd)
}

fn unreached(
    known: &Known,
    unfetched: &BTreeSet<String>,
    cwd: &Path,
    stderr: &[u8],
) -> BTreeSet<String> {
    let mut labels: BTreeSet<String> = unfetched
        .iter()
        .filter_map(|repo| known.referenced.get(repo))
        .flatten()
        .filter(|label| !known.nodes.contains(*label))
        .cloned()
        .collect();
    labels.extend(
        broken_packages(cwd, stderr)
            .into_iter()
            .flatten()
            .map(|package| format!("//{package}:all")),
    );
    labels
}

fn unseen_lines(seen: &[u8], more: &[u8]) -> Vec<u8> {
    let lines = |text| <[u8]>::split(text, |byte| *byte == b'\n');
    let seen: HashSet<&[u8]> = lines(seen).collect();
    let mut out = Vec::new();
    for line in lines(more).filter(|line| !line.is_empty() && !seen.contains(line)) {
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    out
}

pub(crate) fn complete(
    runner: &dyn QueryRunner,
    reads: &ModuleReads,
    argv: &[String],
    build_options: &[String],
    cwd: &Path,
    first: QueryResult,
) -> io::Result<QueryResult> {
    let found = unfetched(cwd, &first.stderr);
    let mut absent = found.repos;
    if absent.is_empty() {
        return Ok(first);
    }
    let Some(head) = launcher_head(argv) else {
        return Ok(first);
    };
    let options = fetch_options(build_options);
    let Some(defs) = definitions(runner, reads, head, &options, cwd)? else {
        return Ok(first);
    };
    let Some(mut known) = known_in(&first, &defs) else {
        return Ok(first);
    };
    let users: BTreeSet<&String> = absent
        .iter()
        .filter_map(|repo| known.users.get(repo))
        .flatten()
        .collect();
    let loads: BTreeSet<String> = found
        .loads
        .into_iter()
        .filter(|repo| !known.users.contains_key(repo))
        .collect();
    let mut result = first;
    if !users.is_empty() || !found.packages.is_empty() || !loads.is_empty() {
        fetch_missing(
            runner,
            head,
            build_options,
            cwd,
            users
                .iter()
                .map(|user| user.as_str())
                .chain(found.packages.iter().map(String::as_str)),
            &loads,
        )?;
        let labels = unreached(&known, &absent, cwd, &result.stderr);
        let reached = closure_of(runner, argv, cwd, &labels, &NO_REMOTE_REPOS)?;
        let fresh = unseen_lines(&result.stdout, &reached.stdout);
        if core::str::from_utf8(&fresh)
            .ok()
            .and_then(|text| known.add(text, &defs))
            .is_none()
        {
            return Ok(result);
        }
        absent = unfetched(cwd, &reached.stderr).repos;
        result.stdout.extend_from_slice(&fresh);
        result.stderr = reached.stderr;
        result.code = reached.code;
    }
    let mut queried: HashSet<String> = HashSet::new();
    loop {
        let wanted: BTreeSet<String> = absent
            .iter()
            .filter(|repo| !known.repos.contains(*repo) && known.referenced.contains_key(*repo))
            .flat_map(|repo| defs.named_by(repo))
            .filter(|label| {
                label.starts_with('@')
                    && !known.nodes.contains(label)
                    && !queried.contains(label)
                    && defs
                        .repo_of(label)
                        .is_some_and(|repo| !absent.contains(repo))
            })
            .collect();
        if wanted.is_empty() {
            break;
        }
        queried.extend(wanted.iter().cloned());
        let round = closure_of(runner, argv, cwd, &wanted, &[])?;
        let Some(text) = core::str::from_utf8(&round.stdout)
            .ok()
            .filter(|text| known.add(text, &defs).is_some())
        else {
            return Ok(result);
        };
        absent.extend(unfetched(cwd, &round.stderr).repos);
        result.stdout.extend_from_slice(text.as_bytes());
        result.stderr.extend_from_slice(&round.stderr);
    }
    let missing: Vec<&String> = absent
        .iter()
        .filter(|repo| !known.repos.contains(*repo) && known.referenced.contains_key(*repo))
        .collect();
    let unmapped: Vec<&String> = missing
        .iter()
        .copied()
        .filter(|repo| is_module(repo) && !defs.modules.contains_key(*repo))
        .collect();
    let mut mapped = if unmapped.is_empty() {
        HashMap::new()
    } else {
        module_mappings(runner, reads, head, &options, cwd, &unmapped)?
    };
    mapped.extend(
        missing
            .iter()
            .filter_map(|repo| Some(((*repo).clone(), defs.modules.get(*repo)?.clone()))),
    );
    for repo in &missing {
        let mut inputs = defs.named_by(repo);
        inputs.extend(mapped.get(*repo).into_iter().flatten().cloned());
        for label in known.referenced.get(*repo).into_iter().flatten() {
            let line = json!({"type": "RULE", "rule": {"name": label, "ruleInput": inputs}});
            if !result.stdout.ends_with(b"\n") && !result.stdout.is_empty() {
                result.stdout.push(b'\n');
            }
            result.stdout.extend_from_slice(line.to_string().as_bytes());
            result.stdout.push(b'\n');
        }
    }
    Ok(result)
}
