use super::packages_argv;
use super::records::json_records;
use super::unloaded::broken_packages;
use crate::resolve::graph_cache::loads_query;
use crate::resolve::{QueryResult, QueryRunner, fetch_options};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::{OnceCell, RefCell};
use dx_module_bazel::ModuleFile;
use dx_path::state;
use dx_path::state::RULE_GRAPH;
use dx_tree_digest::stamp_key::{self, Host};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAIN_MAPPING: [&str; 2] = ["dump_repo_mapping", ""];

const FAILED_FETCHES: &str = "failed_fetches";

const ALL_REPOS: [&str; 3] = ["show_repo", "--all_repos", "--output=streamed_jsonproto"];

/// Query options that read only the repos already in the output base and run no repo rule.
pub(crate) const ON_DISK: [&str; 3] = [
    "--nofetch",
    "--repo_contents_cache=",
    "--noremote_accept_cached",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphTiming {
    pub closure: Duration,
    pub fetched: usize,
    pub query: Duration,
    pub rounds: usize,
    pub unfetched: usize,
}

pub(crate) struct Completed {
    pub(crate) described: bool,
    pub(crate) fetched: usize,
    pub(crate) result: QueryResult,
    pub(crate) rounds: usize,
    pub(crate) unfetched: usize,
}

struct ModuleRead {
    argv: Vec<String>,
    cwd: PathBuf,
    result: QueryResult,
}

/// Successful main repo mapping and `show_repo --all_repos` reads, kept for the next completion.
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

    fn peek(&self, argv: &[String], cwd: &Path) -> Option<QueryResult> {
        self.0
            .borrow()
            .iter()
            .find(|read| read.argv == argv && read.cwd == cwd)
            .map(|read| read.result.clone())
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

/// The `bazel mod` command that maps the main repo, then each module repo among `repos` in order.
pub(crate) fn mapping_command<'repo>(repos: impl IntoIterator<Item = &'repo str>) -> Vec<String> {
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

fn stale_repos(stderr: &str) -> BTreeSet<String> {
    stderr
        .lines()
        .filter(|line| line.starts_with("WARNING: ") && line.contains("is not up-to-date"))
        .filter_map(|line| {
            let (_, tail) = line.split_once("External repository '@@")?;
            tail.split_once('\'').map(|(repo, _)| repo)
        })
        .filter(|repo| !repo.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn unfetched_repos(stderr: &str) -> BTreeSet<String> {
    let mut repos = BTreeSet::new();
    for line in stderr.lines().filter(|line| line.starts_with("ERROR: ")) {
        for (marker, end) in [
            ("no such package '@@", "//"),
            ("fetch of repository '", "'"),
        ] {
            if let Some(repo) = line
                .split_once(marker)
                .and_then(|(_, tail)| tail.split_once(end))
                .map(|(repo, _)| repo)
                .filter(|repo| !repo.is_empty())
            {
                let _inserted = repos.insert(repo.to_owned());
            }
        }
    }
    repos
}

fn launcher_head(argv: &[String]) -> Option<&[String]> {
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

fn fetch_for_host(
    runner: &dyn QueryRunner,
    head: &[String],
    build_options: &[String],
    cwd: &Path,
    targets: impl IntoIterator<Item = impl core::fmt::Display>,
) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new()?;
    for target in targets {
        writeln!(file, "{target}")?;
    }
    let mut fetch = head.to_vec();
    fetch.push("fetch".to_owned());
    drop(runner.run_query(&host_fetch_argv(fetch, build_options, file.path()), cwd)?);
    Ok(())
}

/// Fetches the repos an on-disk query read from out-of-date contents and reports whether any were.
pub(crate) fn fetch_stale(
    runner: &dyn QueryRunner,
    argv: &[String],
    build_options: &[String],
    cwd: &Path,
    stderr: &[u8],
) -> io::Result<bool> {
    let stale = stale_repos(&String::from_utf8_lossy(stderr));
    let Some(head) = launcher_head(argv).filter(|_| !stale.is_empty()) else {
        return Ok(false);
    };
    drop(fetch_repos(runner, head, build_options, cwd, &stale)?);
    Ok(true)
}

/// Repo links of an output base whose repo contents cache entry may be gone.
pub(crate) struct DanglingRepos<'argv> {
    head: &'argv [String],
    output_base: PathBuf,
    external: PathBuf,
    key: OnceCell<Option<String>>,
}

impl<'argv> DanglingRepos<'argv> {
    /// The external repo links of the output base `argv` queries, or `None` when Bazel names none.
    pub(crate) fn locate(
        runner: &dyn QueryRunner,
        argv: &'argv [String],
        cwd: &Path,
    ) -> io::Result<Option<Self>> {
        let Some(head) = launcher_head(argv) else {
            return Ok(None);
        };
        let mut info = head.to_vec();
        info.extend(["info".to_owned(), "output_base".to_owned()]);
        let base = runner.run_info(&info, cwd)?;
        let stdout = String::from_utf8_lossy(&base.stdout);
        let output_base = Path::new(stdout.trim());
        Ok(
            (base.code == Some(0i32) && output_base.is_absolute()).then(|| Self {
                head,
                output_base: output_base.to_path_buf(),
                external: output_base.join("external"),
                key: OnceCell::new(),
            }),
        )
    }

    /// Fetches the dangling links among the repos `wanted` names, skipping links that cannot be fetched.
    pub(crate) fn prefetch(
        &self,
        runner: &dyn QueryRunner,
        reads: &ModuleReads,
        build_options: &[String],
        cwd: &Path,
        wanted: &dyn Fn() -> BTreeSet<String>,
    ) -> io::Result<()> {
        let dangling = dangling_links(&self.external);
        if dangling.is_empty() {
            return Ok(());
        }
        let memo = self.memo(cwd, build_options);
        let open: BTreeMap<&str, &String> = dangling
            .difference(&memo.links)
            .filter_map(|link| Some((link.split_once('\t')?.0, link)))
            .collect();
        if open.is_empty() {
            return Ok(());
        }
        let fetch = wanted_links(
            runner,
            reads,
            self.head,
            build_options,
            cwd,
            &wanted(),
            &open,
        )?;
        self.fetch(runner, build_options, cwd, memo, &fetch)
    }

    /// Fetches the dangling repos `stderr` reports missing that are not in `tried`, and reports whether any were.
    pub(crate) fn refetch(
        &self,
        runner: &dyn QueryRunner,
        build_options: &[String],
        cwd: &Path,
        stderr: &[u8],
        tried: &mut BTreeSet<String>,
    ) -> io::Result<bool> {
        let reported: BTreeSet<String> = unfetched_repos(&String::from_utf8_lossy(stderr))
            .difference(tried)
            .cloned()
            .collect();
        if reported.is_empty() {
            return Ok(false);
        }
        tried.extend(reported.iter().cloned());
        let memo = self.memo(cwd, build_options);
        let fetch: BTreeSet<String> = dangling_links(&self.external)
            .difference(&memo.links)
            .filter(|link| {
                link.split_once('\t')
                    .is_some_and(|(repo, _)| reported.contains(repo))
            })
            .cloned()
            .collect();
        if fetch.is_empty() {
            return Ok(false);
        }
        self.fetch(runner, build_options, cwd, memo, &fetch)?;
        Ok(true)
    }

    fn memo(&self, cwd: &Path, build_options: &[String]) -> FailedFetches {
        let key = self
            .key
            .get_or_init(|| memo_key(cwd, self.head, build_options, &self.output_base));
        FailedFetches::read(cwd, key.clone())
    }

    fn fetch(
        &self,
        runner: &dyn QueryRunner,
        build_options: &[String],
        cwd: &Path,
        memo: FailedFetches,
        links: &BTreeSet<String>,
    ) -> io::Result<()> {
        if links.is_empty() {
            return Ok(());
        }
        let repos: BTreeSet<String> = links
            .iter()
            .filter_map(|link| link.split_once('\t').map(|(repo, _)| repo.to_owned()))
            .collect();
        let result = fetch_repos(runner, self.head, build_options, cwd, &repos)?;
        let undefined = undefined_repos(&String::from_utf8_lossy(&result.stderr));
        let still = dangling_links(&self.external);
        let mut failed: BTreeSet<String> = memo.links.intersection(&still).cloned().collect();
        failed.extend(
            links
                .iter()
                .filter(|link| {
                    still.contains(*link)
                        && link.split_once('\t').is_some_and(|(repo, _)| {
                            undefined.contains(repo) && resolution_defines(repo)
                        })
                })
                .cloned(),
        );
        memo.keep(&failed);
        Ok(())
    }
}

/// Dangling links whose fetch failed because the current module resolution does not define their repo.
struct FailedFetches {
    path: PathBuf,
    key: Option<String>,
    links: BTreeSet<String>,
}

/// A `name+` or `name+version` repo, which only the module resolution defines.
fn resolution_defines(repo: &str) -> bool {
    repo.split_once('+')
        .is_some_and(|(name, version)| !name.is_empty() && !version.contains('+'))
}

/// Launcher wrappers Bazelisk runs instead of Bazel; they may add startup flags the key cannot see.
const BAZEL_WRAPPERS: [&str; 3] = ["tools/bazel", "tools/bazel.bat", "tools/bazel.ps1"];

/// The digest of what decides which module repos exist.
fn memo_key(
    cwd: &Path,
    head: &[String],
    build_options: &[String],
    output_base: &Path,
) -> Option<String> {
    if BAZEL_WRAPPERS.iter().any(|wrapper| {
        fs::symlink_metadata(cwd.join(wrapper))
            .map_or_else(|error| error.kind() != io::ErrorKind::NotFound, |_| true)
    }) {
        return None;
    }
    let startup = stamp_key::startup_of(head);
    let environment = stamp_key::environment(cwd, startup, &Host::current().without_executable())?;
    let mut bytes = Vec::new();
    let install = fs::read_link(output_base.join("install")).ok()?;
    append_sized(&mut bytes, install.as_os_str().as_encoded_bytes());
    for argv in [head, build_options] {
        append_sized(&mut bytes, argv.join("\0").as_bytes());
    }
    match fs::read(cwd.join("MODULE.bazel.lock")) {
        Ok(text) => append_sized(&mut bytes, &text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => bytes.push(0),
        Err(_) => return None,
    }
    let env_get = |name: &str| std::env::var(name).ok();
    let paths = dx_process::rc::resolution_paths(
        &env_get,
        cwd,
        &dx_process::rc::read_file,
        startup,
        build_options,
    )?;
    for config in &paths.downloader_configs {
        append_sized(&mut bytes, &fs::read(config).ok()?);
    }
    module_files(cwd, &paths.override_dirs, &mut bytes)?;
    Some(format!(
        "environment {environment} resolution {}",
        dx_digest::sha256_hex(&bytes)
    ))
}

impl FailedFetches {
    fn read(cwd: &Path, key: Option<String>) -> Self {
        let path = state::local_dir(cwd).join(RULE_GRAPH).join(FAILED_FETCHES);
        let text = fs::read_to_string(&path).unwrap_or_default();
        let mut rows = text.lines();
        let links = if key.is_some() && rows.next() == key.as_deref() {
            rows.map(str::to_owned).collect()
        } else {
            BTreeSet::new()
        };
        Self { path, key, links }
    }

    fn keep(self, failed: &BTreeSet<String>) {
        let Some(key) = self.key else {
            return;
        };
        if *failed == self.links {
            return;
        }
        let text: String = std::iter::once(key.as_str())
            .chain(failed.iter().map(String::as_str))
            .flat_map(|line| [line, "\n"])
            .collect();
        let written = self.path.parent().map_or(Ok(()), fs::create_dir_all);
        drop(written.and_then(|()| dx_atomic_fs::write_atomic(&self.path, text.as_bytes())));
    }
}

/// Appends the module files and patches that decide which repos exist.
fn module_files(cwd: &Path, overrides: &[PathBuf], bytes: &mut Vec<u8>) -> Option<()> {
    let root = module_with_includes(cwd, bytes)?;
    for file in &root {
        only_called(file)?;
        for local in local_paths(file)? {
            let _local = module_with_includes(&cwd.join(local), bytes)?;
        }
        for patch in pinned_override_patches(file)? {
            append_sized(bytes, &fs::read(cwd.join(patch)).ok()?);
        }
    }
    for dir in overrides {
        let _overridden = module_with_includes(dir, bytes)?;
    }
    Some(())
}

/// The workspace paths of the `patches` the overrides in `file` apply, or `None` when an override's source may change.
fn pinned_override_patches(file: &ModuleFile) -> Option<Vec<String>> {
    let mut paths = Vec::new();
    for call in [
        "single_version_override",
        "multiple_version_override",
        "archive_override",
        "git_override",
    ]
    .into_iter()
    .flat_map(|name| file.calls_named(name))
    {
        if call.unpacked {
            return None;
        }
        if call.arg("registry").is_some_and(|registry| {
            literal_strings(registry)
                .is_none_or(|urls| urls.iter().any(|url| url.starts_with("file:")))
        }) {
            return None;
        }
        let pinned = match call.name.as_str() {
            "archive_override" => {
                call.str("integrity")
                    .is_some_and(|integrity| !integrity.is_empty())
                    && call
                        .arg("urls")
                        .and_then(literal_strings)
                        .is_some_and(|urls| !urls.iter().any(|url| url.starts_with("file:")))
            }
            "git_override" => {
                call.str("commit").is_some_and(|commit| !commit.is_empty())
                    && call.str("remote").is_some_and(remote_url)
            }
            _ => true,
        };
        if !pinned {
            return None;
        }
        for patch in call
            .arg("patches")
            .map_or(Some(&[][..]), dx_module_bazel::Value::as_list)?
        {
            paths.push(dx_module_bazel::label_path(&patch.as_str_literal()?.value).ok()?);
        }
    }
    Some(paths)
}

/// `None` when a call that feeds the key is aliased, nested or otherwise read as a plain value.
fn only_called(file: &ModuleFile) -> Option<()> {
    let reads = file.identifier_reads().ok()?;
    let bindings = file
        .calls_named("use_repo_rule")
        .filter_map(|call| call.binding.as_deref());
    [
        "include",
        "use_repo_rule",
        "local_path_override",
        "single_version_override",
        "multiple_version_override",
        "archive_override",
        "git_override",
    ]
    .into_iter()
    .chain(bindings)
    .all(|name| reads.get(name).copied().unwrap_or_default() <= file.calls_named(name).count())
    .then_some(())
}

fn literal_strings(value: &dx_module_bazel::Value) -> Option<Vec<&str>> {
    value.as_str_literal().map_or_else(
        || {
            value
                .as_list()?
                .iter()
                .map(|item| item.as_str_literal().map(|literal| literal.value.as_str()))
                .collect()
        },
        |literal| Some(vec![literal.value.as_str()]),
    )
}

/// Whether `remote` names a network Git remote rather than a local one.
fn remote_url(remote: &str) -> bool {
    ["https://", "http://", "ssh://", "git://"]
        .iter()
        .any(|scheme| remote.starts_with(scheme))
        || remote
            .split_once(':')
            .is_some_and(|(host, _)| host.contains('@') && !host.contains('/'))
}

/// Appends the `MODULE.bazel` in `dir` and the files it includes to `bytes` and returns them parsed; an absent `MODULE.bazel` adds a marker.
fn module_with_includes(dir: &Path, bytes: &mut Vec<u8>) -> Option<Vec<ModuleFile>> {
    let text = match fs::read_to_string(dir.join("MODULE.bazel")) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            bytes.push(0);
            return Some(Vec::new());
        }
        Err(_) => return None,
    };
    let read_include = |label: &str| {
        let rel = dx_module_bazel::label_path(label)?;
        fs::read_to_string(dir.join(rel)).map_err(|error| error.to_string())
    };
    let files = dx_module_bazel::load_with_includes_labeled(&text, &read_include).ok()?;
    bytes.push(1);
    append_sized(bytes, text.as_bytes());
    for label in files.iter().filter_map(|(label, _)| label.as_deref()) {
        append_sized(bytes, read_include(label).ok()?.as_bytes());
    }
    Some(files.into_iter().map(|(_, file)| file).collect())
}

fn append_sized(bytes: &mut Vec<u8>, file: &[u8]) {
    bytes.extend_from_slice(&file.len().to_le_bytes());
    bytes.extend_from_slice(file);
}

/// The `path` of each `local_path_override` and `local_repository` call in `file`, or `None` when one is not a literal.
fn local_paths(file: &ModuleFile) -> Option<Vec<String>> {
    let mut repo_rules = Vec::new();
    for call in file.calls_named("use_repo_rule") {
        let rule = call
            .positional
            .get(1)
            .or_else(|| call.arg("repo_rule_name"))
            .and_then(dx_module_bazel::Value::as_str_literal)?;
        if rule.value == "local_repository" {
            repo_rules.extend(call.binding.as_deref());
        }
    }
    core::iter::once("local_path_override")
        .chain(repo_rules)
        .flat_map(|name| file.calls_named(name))
        .map(|call| call.str("path").map(str::to_owned))
        .collect()
}

/// Repos a fetch reports the module resolution does not define.
fn undefined_repos(stderr: &str) -> BTreeSet<String> {
    stderr
        .lines()
        .filter(|line| line.starts_with("ERROR: "))
        .flat_map(|line| line.split("Repository '@@").skip(1))
        .filter_map(|tail| tail.split_once("' is not defined").map(|(repo, _)| repo))
        .filter(|repo| !repo.is_empty() && !repo.contains('\''))
        .map(str::to_owned)
        .collect()
}

/// The links in `open` of the repos `names` refers to, resolving apparent names in the main repo.
fn wanted_links(
    runner: &dyn QueryRunner,
    reads: &ModuleReads,
    head: &[String],
    build_options: &[String],
    cwd: &Path,
    names: &BTreeSet<String>,
    open: &BTreeMap<&str, &String>,
) -> io::Result<BTreeSet<String>> {
    let mapping = if names.iter().any(|name| !name.starts_with("@@")) {
        main_mapping(runner, reads, head, &fetch_options(build_options), cwd)?
    } else {
        HashMap::new()
    };
    Ok(names
        .iter()
        .filter_map(|name| {
            if let Some(canonical) = name.strip_prefix("@@") {
                open.get(canonical)
            } else {
                open.get(mapping.get(name.trim_start_matches('@'))?.as_str())
            }
        })
        .map(|link| (*link).clone())
        .collect())
}

fn main_mapping(
    runner: &dyn QueryRunner,
    reads: &ModuleReads,
    head: &[String],
    options: &[String],
    cwd: &Path,
) -> io::Result<HashMap<String, String>> {
    let mut argv = head.to_vec();
    argv.push("mod".to_owned());
    argv.extend(options.iter().cloned());
    argv.extend(MAIN_MAPPING.map(str::to_owned));
    let result = if let Some(result) = reads.peek(&argv, cwd) {
        result
    } else {
        let result = runner.run_query(&argv, cwd)?;
        reads.keep(&argv, cwd, &result);
        result
    };
    let Some(Ok(Value::Object(main))) =
        (result.code == Some(0i32)).then(|| serde_json::from_slice::<Value>(&result.stdout))
    else {
        return Ok(HashMap::new());
    };
    Ok(main
        .into_iter()
        .filter_map(|(name, repo)| Some((name, repo.as_str()?.to_owned())))
        .collect())
}

/// `name\ttarget` of every link in `external` whose target is gone.
fn dangling_links(external: &Path) -> BTreeSet<String> {
    let Ok(entries) = fs::read_dir(external) else {
        return BTreeSet::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_symlink()))
        .filter(|entry| fs::metadata(entry.path()).is_err())
        .filter_map(|entry| {
            let target = fs::read_link(entry.path()).ok()?;
            let name = entry.file_name().into_string().ok()?;
            Some(format!("{name}\t{}", target.display()))
        })
        .collect()
}

fn fetch_repos(
    runner: &dyn QueryRunner,
    head: &[String],
    build_options: &[String],
    cwd: &Path,
    repos: &BTreeSet<String>,
) -> io::Result<QueryResult> {
    let mut fetch = head.to_vec();
    fetch.push("fetch".to_owned());
    fetch.extend(build_options.iter().cloned());
    fetch.extend(crate::plan::shared_settings("fetch"));
    fetch.push("--keep_going".to_owned());
    fetch.extend(repos.iter().map(|repo| format!("--repo=@@{repo}")));
    runner.run_query(&fetch, cwd)
}

pub(crate) fn host_fetch_argv(
    mut fetch_head: Vec<String>,
    build_options: &[String],
    file: &Path,
) -> Vec<String> {
    fetch_head.extend(build_options.iter().cloned());
    fetch_head.extend(crate::plan::shared_settings("fetch"));
    fetch_head.extend([
        "--keep_going".to_owned(),
        format!("--target_pattern_file={}", file.display()),
    ]);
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
    asked: &[String],
) -> io::Result<Completed> {
    let unchanged = |kept, described| Completed {
        described,
        fetched: 0,
        result: kept,
        rounds: 0,
        unfetched: 0,
    };
    let mut unfetched = unfetched_repos(&String::from_utf8_lossy(&first.stderr));
    if unfetched.is_empty() {
        return Ok(unchanged(first, true));
    }
    let Some(head) = launcher_head(argv) else {
        return Ok(unchanged(first, false));
    };
    let options = fetch_options(build_options);
    let Some(defs) = definitions(runner, reads, head, &options, cwd)? else {
        return Ok(unchanged(first, false));
    };
    let Some(mut known) = known_in(&first, &defs) else {
        return Ok(unchanged(first, false));
    };
    let users: BTreeSet<&String> = unfetched
        .iter()
        .filter_map(|repo| known.users.get(repo))
        .flatten()
        .collect();
    let fetched = users.len();
    let broken: Vec<String> = broken_packages(cwd, &first.stderr)
        .into_iter()
        .flatten()
        .map(|package| format!("//{package}:all"))
        .collect();
    let mut result = first;
    if fetched > 0 || !broken.is_empty() {
        fetch_for_host(
            runner,
            head,
            build_options,
            cwd,
            users
                .iter()
                .map(|user| user.as_str())
                .chain(broken.iter().map(String::as_str)),
        )?;
        let labels = unreached(&known, &unfetched, cwd, &result.stderr);
        let reached = closure_of(runner, argv, cwd, &labels, &ON_DISK)?;
        let fresh = unseen_lines(&result.stdout, &reached.stdout);
        if core::str::from_utf8(&fresh)
            .ok()
            .and_then(|text| known.add(text, &defs))
            .is_none()
        {
            return Ok(Completed {
                fetched,
                ..unchanged(result, false)
            });
        }
        unfetched = unfetched_repos(&String::from_utf8_lossy(&reached.stderr));
        result.stdout.extend_from_slice(&fresh);
        result.stderr = reached.stderr;
        result.code = reached.code;
    }
    for label in asked {
        if let Some(repo) = defs.repo_of(label) {
            let _inserted = known
                .referenced
                .entry(repo.to_owned())
                .or_default()
                .insert(label.clone());
        }
    }
    let mut queried: HashSet<String> = HashSet::new();
    let mut rounds = 0usize;
    loop {
        let wanted: BTreeSet<String> = unfetched
            .iter()
            .filter(|repo| !known.repos.contains(*repo) && known.referenced.contains_key(*repo))
            .flat_map(|repo| defs.named_by(repo))
            .filter(|label| {
                label.starts_with('@')
                    && !known.nodes.contains(label)
                    && !queried.contains(label)
                    && defs
                        .repo_of(label)
                        .is_some_and(|repo| !unfetched.contains(repo))
            })
            .collect();
        if wanted.is_empty() {
            break;
        }
        queried.extend(wanted.iter().cloned());
        let round = closure_of(runner, argv, cwd, &wanted, &[])?;
        rounds = rounds.saturating_add(1);
        let Some(text) = core::str::from_utf8(&round.stdout)
            .ok()
            .filter(|text| known.add(text, &defs).is_some())
        else {
            return Ok(Completed {
                fetched,
                ..unchanged(result, false)
            });
        };
        unfetched.extend(unfetched_repos(&String::from_utf8_lossy(&round.stderr)));
        result.stdout.extend_from_slice(text.as_bytes());
        result.stderr.extend_from_slice(&round.stderr);
    }
    let missing: Vec<&String> = unfetched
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
    Ok(Completed {
        described: true,
        fetched,
        result,
        rounds,
        unfetched: missing.len(),
    })
}
