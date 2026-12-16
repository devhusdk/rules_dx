use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use core::cell::{Cell, OnceCell, RefCell};
use core::fmt::{self, Write as _};
use core::num::NonZeroUsize;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use super::changed::module_overrides;
use super::module_scan::ModuleScan;
use super::graph_watch;
use super::rule_graph::{
    Completed, GraphTiming, compact, complete, is_graph_query, launcher_head, mod_output,
    only_external_errors, package_errors, packages_argv, record_names, splice, unresolved,
    unseen_lines,
};
use super::types::KEEP_GOING_PARTIAL;
use super::{GraphLoader, QueryResult, QueryRunner, SeedRepos, ServedGraph, fetch_options};
use dx_adopt::load_graph;
use dx_path::state;
use dx_path::state::DX_DIR;
use dx_path::state::LOCAL_DIR;
use dx_path::state::RULE_GRAPH;
use dx_tree_digest::digest_table;
use dx_tree_digest::stamp_key::{self, Host};
use dx_worktree::pool::Pool;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::panic;
use std::sync::{LazyLock, Mutex};
use std::thread;

const FORMAT: &str = "dx-rule-graph-v14";

const KEEP: usize = 4;

static DIGESTS: LazyLock<Mutex<HashMap<PathBuf, (String, String)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Persistent graph query.
pub struct PersistentGraphQuery<'runner> {
    build_options: Vec<String>,
    inner: &'runner dyn QueryRunner,
    seed: RefCell<Option<Offer>>,
    served: RefCell<Option<ServedGraph>>,
    timing: RefCell<Option<GraphTiming>>,
}

impl fmt::Debug for PersistentGraphQuery<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersistentGraphQuery")
            .finish_non_exhaustive()
    }
}

struct Offer {
    graph: OnceCell<Option<Vec<u8>>>,
    load: Cell<Option<GraphLoader>>,
    repos: Option<SeedRepos>,
}

impl Offer {
    fn graph(&self) -> Option<&[u8]> {
        self.graph
            .get_or_init(|| {
                let load = self.load.take()?;
                load()
            })
            .as_deref()
    }
}

impl<'runner> PersistentGraphQuery<'runner> {
    /// New.
    #[inline]
    #[must_use]
    pub fn new(inner: &'runner dyn QueryRunner) -> Self {
        PersistentGraphQuery {
            build_options: Vec::new(),
            inner,
            seed: RefCell::new(None),
            served: RefCell::new(None),
            timing: RefCell::new(None),
        }
    }

    #[must_use]
    pub(crate) fn with_build_options(self, build_options: Vec<String>) -> Self {
        Self {
            build_options,
            ..self
        }
    }
}

/// Graph cache: one entry per key, the [`KEEP`] newest kept.
#[derive(Debug)]
pub struct GraphCache {
    dir: PathBuf,
    key: Option<String>,
    shared: Option<PathBuf>,
}

impl GraphCache {
    /// New, keyed on `scan`, which already covers everything `bazel mod deps` can read.
    #[inline]
    #[must_use]
    pub fn for_module_scan(scan: &ModuleScan, file: &str, argv: &[String]) -> Self {
        Self {
            dir: state::local_dir(scan.workspace()).join(file),
            key: scan.key(argv),
            shared: None,
        }
    }

    /// New.
    #[inline]
    #[must_use]
    pub fn new(workspace: &Path, file: &str, argv: &[String]) -> Self {
        Self {
            dir: state::local_dir(workspace).join(file),
            key: names_key(argv, workspace),
            shared: None,
        }
    }

    #[inline]
    #[must_use]
    pub fn pooled(workspace: &Path, file: &str, argv: &[String]) -> Self {
        Self::pooled_key(workspace, file, names_key(argv, workspace))
    }

    fn pooled_key(workspace: &Path, file: &str, key: Option<String>) -> Self {
        Self {
            dir: state::local_dir(workspace).join(file),
            key,
            shared: Pool::open_slot(workspace).map(|pool| state::local_dir(&pool.base).join(file)),
        }
    }

    /// Read.
    #[inline]
    #[must_use]
    pub fn read(&self) -> Option<Vec<u8>> {
        let key = self.key.as_deref()?;
        if let Some(body) = entry_body(&self.dir, key) {
            return Some(body);
        }
        let shared = self.shared.as_deref()?;
        let body = entry_body(shared, key)?;
        link_entry(shared, &self.dir, key);
        Some(body)
    }

    /// Write.
    #[inline]
    pub fn write(&self, body: &[u8]) {
        let Some(key) = self.key.as_deref() else {
            return;
        };
        let mut content =
            Vec::with_capacity(key.len().saturating_add(1).saturating_add(body.len()));
        content.extend_from_slice(key.as_bytes());
        content.push(b'\n');
        content.extend_from_slice(body);
        let entry = self.dir.join(key);
        let written = fs::create_dir_all(&self.dir)
            .and_then(|()| dx_atomic_fs::write_atomic(&entry, &content));
        if written.is_ok() {
            prune(&self.dir);
            if let Some(shared) = self.shared.as_deref() {
                link_entry(&self.dir, shared, key);
            }
        }
    }

    fn newest(&self) -> impl Iterator<Item = Vec<u8>> {
        let mut entries: Vec<(SystemTime, PathBuf)> = core::iter::once(self.dir.as_path())
            .chain(self.shared.as_deref())
            .flat_map(aged)
            .collect();
        entries.sort_by(|left, right| right.cmp(left));
        let mut seen: HashSet<std::ffi::OsString> = HashSet::new();
        entries.into_iter().filter_map(move |(_, path)| {
            let key = path.file_name()?;
            if !seen.insert(key.to_owned()) {
                return None;
            }
            entry_body(path.parent()?, key.to_str()?)
        })
    }
}

fn entry_body(dir: &Path, key: &str) -> Option<Vec<u8>> {
    let mut bytes = fs::read(dir.join(key)).ok()?;
    let header = key.len().saturating_add(1);
    if bytes.get(..header)?.strip_suffix(b"\n")? != key.as_bytes() {
        return None;
    }
    drop(bytes.drain(..header));
    Some(bytes)
}

fn link_entry(from: &Path, to: &Path, key: &str) {
    let entry = to.join(key);
    let linked = fs::create_dir_all(to).and_then(|()| fs::hard_link(from.join(key), &entry));
    if linked.is_ok() {
        drop(
            fs::File::options()
                .write(true)
                .open(&entry)
                .and_then(|file| file.set_modified(SystemTime::now())),
        );
        prune(to);
    }
}

impl QueryRunner for PersistentGraphQuery<'_> {
    #[inline]
    fn bazel_runs(&self) -> usize {
        self.inner.bazel_runs()
    }

    #[inline]
    fn fetch_registry_file(&self, url: &str) -> Option<Vec<u8>> {
        self.inner.fetch_registry_file(url)
    }

    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    #[inline]
    fn build_options(&self) -> &[String] {
        &self.build_options
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }
    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if !is_graph_query(argv) {
            return self.inner.run_query(argv, cwd);
        }
        let head = manifest(argv, cwd);
        let key = head
            .as_deref()
            .map(|text| dx_digest::sha256_hex(text.as_bytes()));
        let cache = GraphCache::pooled_key(cwd, RULE_GRAPH, key);
        if let Some(body) = cache.read()
            && let Some(seed) = Seed::unpack(&body)
        {
            let result = answer(seed.records.to_vec(), seed.failed);
            *self.served.borrow_mut() = Some(ServedGraph {
                body: Rc::from(body),
                unchanged: false,
            });
            return Ok(result);
        }
        if let Some(head) = head.as_deref()
            && let Some(result) = self.refresh(argv, cwd, head, &cache)?
        {
            return Ok(result);
        }
        let file = argv
            .last()
            .and_then(|expression| with_loads(expression))
            .and_then(|expression| query_file(&expression));
        let start = Instant::now();
        let run = || match &file {
            Some(file) => self.inner.run_query(&packages_argv(argv, file.path()), cwd),
            None => self.inner.run_query(argv, cwd),
        };
        let since = SystemTime::now();
        let completed = self.complete(argv, cwd, &run, &[], start)?;
        let mut result = completed.result;
        let errors = if result.code == Some(0i32) {
            Some(Vec::new())
        } else {
            package_errors(cwd, &result.stderr)
        };
        if let Some(errors) = errors.filter(|_| completed.described) {
            let text = core::str::from_utf8(&result.stdout).ok();
            let loads = text.map(loads_of).unwrap_or_default();
            if let Some(records) = text.and_then(compact) {
                result.stdout = records;
            }
            if let Some(head) = head.as_deref() {
                let failed = failed_text(&errors);
                let watched = self.watched(argv, cwd, "", since, &BTreeSet::new());
                let entry = Seed {
                    failed: &failed,
                    loads: &loads,
                    manifest: head,
                    records: &result.stdout,
                    watched: &watched,
                };
                self.keep(&cache, &entry, false);
            }
        }
        Ok(result)
    }

    #[inline]
    fn offer_graph(&self, graph: GraphLoader, repos: Option<SeedRepos>) {
        *self.seed.borrow_mut() = Some(Offer {
            graph: OnceCell::new(),
            load: Cell::new(Some(graph)),
            repos,
        });
    }

    #[inline]
    fn served_graph(&self) -> Option<ServedGraph> {
        self.served.borrow().clone()
    }

    #[inline]
    fn graph_timing(&self) -> Option<GraphTiming> {
        *self.timing.borrow()
    }
}

impl PersistentGraphQuery<'_> {
    fn keep(&self, cache: &GraphCache, entry: &Seed<'_>, unchanged: bool) {
        let body = entry.pack();
        cache.write(&body);
        *self.served.borrow_mut() = Some(ServedGraph {
            body: Rc::from(body),
            unchanged,
        });
    }

    fn complete(
        &self,
        argv: &[String],
        cwd: &Path,
        run: &dyn Fn() -> io::Result<QueryResult>,
        asked: &[String],
        start: Instant,
    ) -> io::Result<Completed> {
        let first = run()?;
        let query = start.elapsed();
        let completed = complete(self.inner, argv, &self.build_options, cwd, first, asked)?;
        *self.timing.borrow_mut() = Some(GraphTiming {
            closure: start.elapsed().saturating_sub(query),
            fetched: completed.fetched,
            query,
            rounds: completed.rounds,
            unfetched: completed.unfetched,
        });
        Ok(completed)
    }

    fn refresh(
        &self,
        argv: &[String],
        cwd: &Path,
        head: &str,
        cache: &GraphCache,
    ) -> io::Result<Option<QueryResult>> {
        let expression = argv.last().map_or("", String::as_str);
        let offered = self.seed.borrow();
        if let Some(offer) = offered.as_ref() {
            let Some(seed) = offer.graph().and_then(Seed::unpack) else {
                return Ok(None);
            };
            let Some(stale) = stale_packages(&seed, head, cwd, offer.repos.as_ref(), expression)
            else {
                return Ok(None);
            };
            return self.renew(argv, cwd, head, cache, &seed, stale);
        }
        drop(offered);
        let environment = environment_of(head);
        let found = cache.newest().find_map(|body| {
            let seed = Seed::unpack(&body)?;
            if environment_of(seed.manifest) != environment {
                return None;
            }
            let stale = stale_packages(&seed, head, cwd, None, expression)?;
            Some((body, stale))
        });
        let Some((body, stale)) = found else {
            return Ok(None);
        };
        let Some(seed) = Seed::unpack(&body) else {
            return Ok(None);
        };
        self.renew(argv, cwd, head, cache, &seed, stale)
    }

    fn renew(
        &self,
        argv: &[String],
        cwd: &Path,
        head: &str,
        cache: &GraphCache,
        seed: &Seed<'_>,
        stale: Stale,
    ) -> io::Result<Option<QueryResult>> {
        let since = SystemTime::now();
        let mut stale = stale;
        if !stale.watched.is_empty() {
            let Some(repos) = self.watching(argv, cwd, &stale.watched)? else {
                return Ok(None);
            };
            let Some(names) = record_names(seed.records) else {
                return Ok(None);
            };
            stale.widen(&names, &repos);
        }
        if stale.packages.is_empty() && stale.local.is_empty() && stale.deep.is_empty() {
            let watched = self.watched(argv, cwd, seed.watched, since, &stale.watched);
            let entry = Seed {
                manifest: head,
                watched: &watched,
                ..*seed
            };
            self.keep(cache, &entry, true);
            return Ok(Some(answer(seed.records.to_vec(), seed.failed)));
        }
        let mut failed: Vec<&str> = failed_entries(seed.failed)
            .filter(|(package, _)| !stale.packages.contains(&format!("//{package}")))
            .map(|(_, line)| line)
            .collect();
        let found = if stale.local.is_empty() && stale.deep.is_empty() {
            Some((String::new(), Vec::new()))
        } else if let Some(fresh) = self.shallow(argv, cwd, seed.records, &stale)? {
            Some((fresh, Vec::new()))
        } else {
            let terms: Vec<&str> = stale
                .local
                .values()
                .chain(&stale.deep)
                .map(String::as_str)
                .collect();
            let expression = loads_query(&format!("deps({})", terms.join(" + ")));
            self.requery(argv, cwd, &expression, &stale.labels)?
        };
        let Some((fresh, errors)) = found else {
            return Ok(None);
        };
        let added = failed_text(&errors);
        failed.extend(added.lines());
        let loads = merge_loads(seed.loads, &loads_of(&fresh));
        Ok(splice(seed.records, &fresh, &stale.packages).map(|records| {
            let failed: String = failed.iter().flat_map(|line| [*line, "\n"]).collect();
            let watched = self.watched(argv, cwd, seed.watched, since, &stale.watched);
            let entry = Seed {
                failed: &failed,
                loads: &loads,
                manifest: head,
                records: &records,
                watched: &watched,
            };
            self.keep(cache, &entry, false);
            answer(records, &failed)
        }))
    }

    fn shallow(
        &self,
        argv: &[String],
        cwd: &Path,
        records: &[u8],
        stale: &Stale,
    ) -> io::Result<Option<String>> {
        if stale.local.is_empty() {
            return Ok(None);
        }
        let mut parts: Vec<String> = stale.local.values().cloned().collect();
        if !stale.deep.is_empty() {
            parts.push(format!("deps({})", stale.deep.join(" + ")));
        }
        let Some(file) = query_file(&loads_query(&parts.join(" + "))) else {
            return Ok(None);
        };
        let listed: BTreeSet<String> = stale.local.keys().cloned().collect();
        let start = Instant::now();
        let run = || {
            let first = self.inner.run_query(&packages_argv(argv, file.path()), cwd)?;
            let unknown = core::str::from_utf8(&first.stdout)
                .ok()
                .and_then(|text| unresolved(records, text, &listed))
                .unwrap_or_default();
            if unknown.is_empty() {
                return Ok(first);
            }
            let quoted: Vec<String> = unknown
                .iter()
                .map(|label| dx_codegen::quote_label(label))
                .collect();
            let mut more = tempfile::NamedTempFile::new()?;
            more.write_all(
                loads_query(&format!("deps(set({}))", quoted.join(" "))).as_bytes(),
            )?;
            let second = self.inner.run_query(&packages_argv(argv, more.path()), cwd)?;
            Ok(joined(first, &second))
        };
        let completed = self.complete(argv, cwd, &run, &stale.labels, start)?;
        let result = completed.result;
        let clean = completed.described
            && (result.code == Some(0i32) || only_external_errors(cwd, &result.stderr));
        Ok(String::from_utf8(result.stdout)
            .ok()
            .filter(|_| clean))
    }

    fn requery(
        &self,
        argv: &[String],
        cwd: &Path,
        expression: &str,
        asked: &[String],
    ) -> io::Result<Option<(String, Vec<(String, String)>)>> {
        let Some(file) = query_file(expression) else {
            return Ok(None);
        };
        let start = Instant::now();
        let run = || self.inner.run_query(&packages_argv(argv, file.path()), cwd);
        let completed = self.complete(argv, cwd, &run, asked, start)?;
        let result = completed.result;
        let found = if result.code == Some(0i32) {
            Some(Vec::new())
        } else {
            package_errors(cwd, &result.stderr)
        };
        let text = String::from_utf8(result.stdout).ok();
        Ok(match (text, found) {
            (Some(text), Some(found)) if completed.described => Some((text, found)),
            _ => None,
        })
    }
}

impl PersistentGraphQuery<'_> {
    fn watched(
        &self,
        argv: &[String],
        cwd: &Path,
        seed: &str,
        since: SystemTime,
        refreshed: &BTreeSet<String>,
    ) -> String {
        let markers = launcher_head(argv)
            .and_then(|head| self.inner.output_base(head, cwd))
            .map(|base| graph_watch::markers(&base, since))
            .unwrap_or_default();
        graph_watch::merged(seed, &markers, refreshed)
    }

    fn watching(
        &self,
        argv: &[String],
        cwd: &Path,
        canonical: &BTreeSet<String>,
    ) -> io::Result<Option<HashSet<String>>> {
        let Some(head) = launcher_head(argv) else {
            return Ok(None);
        };
        let options = fetch_options(&self.build_options);
        let command = ["dump_repo_mapping", ""];
        let Some(text) = mod_output(self.inner, head, &options, &command, cwd)? else {
            return Ok(None);
        };
        let Ok(mapping) = serde_json::from_str::<HashMap<String, String>>(&text) else {
            return Ok(None);
        };
        let apparent = mapping
            .into_iter()
            .filter(|(_, repo)| canonical.contains(repo))
            .map(|(name, _)| format!("@{name}"));
        Ok(Some(
            canonical
                .iter()
                .map(|repo| format!("@@{repo}"))
                .chain(apparent)
                .collect(),
        ))
    }
}

fn joined(mut first: QueryResult, second: &QueryResult) -> QueryResult {
    if !first.stdout.is_empty() && !first.stdout.ends_with(b"\n") {
        first.stdout.push(b'\n');
    }
    let more = unseen_lines(&first.stdout, &second.stdout);
    first.stdout.extend_from_slice(&more);
    first.stderr.extend_from_slice(&second.stderr);
    if first.code == Some(0i32) {
        first.code = second.code;
    }
    first
}

fn environment_of(manifest: &str) -> Option<&str> {
    manifest
        .lines()
        .find(|line| line.starts_with("environment "))
}

fn failed_text(errors: &[(String, String)]) -> String {
    errors
        .iter()
        .flat_map(|(package, line)| [package.as_str(), "\t", line.as_str(), "\n"])
        .collect()
}

fn failed_entries(failed: &str) -> impl Iterator<Item = (&str, &str)> {
    failed
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(package, _)| (package, line)))
}

fn answer(stdout: Vec<u8>, failed: &str) -> QueryResult {
    let stderr: String = failed
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .flat_map(|(package, line)| {
            [
                "ERROR: package contains errors: ",
                package,
                ": ",
                line,
                "\n",
            ]
        })
        .collect();
    QueryResult {
        code: Some(if stderr.is_empty() {
            0
        } else {
            KEEP_GOING_PARTIAL
        }),
        stdout,
        stderr: stderr.into_bytes(),
    }
}

fn query_file(expression: &str) -> Option<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new().ok()?;
    file.write_all(expression.as_bytes()).ok()?;
    Some(file)
}

fn with_loads(expression: &str) -> Option<String> {
    let deps = expression
        .strip_prefix("kind('rule', ")?
        .strip_suffix(')')?;
    Some(loads_query(deps))
}

pub(crate) fn loads_query(deps: &str) -> String {
    format!("let graph = {deps} in kind('rule', $graph) + buildfiles($graph)")
}

fn loads_of(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("\"SOURCE_FILE\"") && line.contains("\"subinclude\""))
        .collect();
    let entries = par_map(&lines, |line| {
        let value = serde_json::from_str::<serde_json::Value>(line).ok()?;
        let file = value.get("sourceFile")?;
        let package = file.get("name")?.as_str()?.split_once(':')?.0;
        let mut loaded: BTreeSet<&str> = BTreeSet::new();
        for label in file.get("subinclude")?.as_array()? {
            let label = label.as_str()?;
            let (repo, _) = label.split_once("//")?;
            let _inserted = loaded.insert(if repo.is_empty() { label } else { repo });
        }
        let mut entry = package.to_owned();
        for label in loaded {
            entry.push('\t');
            entry.push_str(label);
        }
        Some(entry)
    });
    let mut out = String::new();
    for entry in entries.into_iter().flatten() {
        out.push_str(&entry);
        out.push('\n');
    }
    out
}

fn load_entries(loads: &str) -> impl Iterator<Item = (&str, core::str::Split<'_, char>)> {
    loads.lines().filter_map(|line| {
        let mut fields = line.split('\t');
        Some((fields.next()?, fields))
    })
}

fn merge_loads(seed: &str, fresh: &str) -> String {
    let mut lines: BTreeMap<&str, &str> = BTreeMap::new();
    for line in seed.lines().chain(fresh.lines()) {
        let package = line.split_once('\t').map_or(line, |(package, _)| package);
        let _previous = lines.insert(package, line);
    }
    let mut out = String::new();
    for line in lines.values() {
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[derive(Clone, Copy)]
struct Seed<'a> {
    failed: &'a str,
    loads: &'a str,
    manifest: &'a str,
    records: &'a [u8],
    watched: &'a str,
}

impl<'a> Seed<'a> {
    fn pack(&self) -> Vec<u8> {
        let mut body = Vec::new();
        for section in [self.manifest, self.loads, self.failed, self.watched] {
            body.extend_from_slice(format!("{}\n{section}", section.len()).as_bytes());
        }
        body.extend_from_slice(self.records);
        body
    }

    fn unpack(body: &'a [u8]) -> Option<Self> {
        let (manifest, rest) = sized(body)?;
        let (loads, rest) = sized(rest)?;
        let (failed, rest) = sized(rest)?;
        let (watched, records) = sized(rest)?;
        Some(Seed {
            failed: core::str::from_utf8(failed).ok()?,
            loads: core::str::from_utf8(loads).ok()?,
            manifest: core::str::from_utf8(manifest).ok()?,
            records,
            watched: core::str::from_utf8(watched).ok()?,
        })
    }
}

fn sized(body: &[u8]) -> Option<(&[u8], &[u8])> {
    let newline = body.iter().position(|byte| *byte == b'\n')?;
    let (size, rest) = body.split_at(newline);
    let size: usize = core::str::from_utf8(size).ok()?.parse().ok()?;
    rest.get(1..)?.split_at_checked(size)
}

#[derive(Default)]
struct Listing<'a> {
    files: HashSet<&'a str>,
    inputs: HashMap<&'a str, &'a str>,
    overrides: Option<&'a str>,
    request: Vec<&'a str>,
}

impl<'a> Listing<'a> {
    fn of(manifest: &'a str) -> Self {
        let mut listing = Listing::default();
        let mut lines = manifest.lines();
        listing.request.extend(lines.by_ref().take(2));
        for line in lines {
            if let Some(file) = line.strip_prefix("- ") {
                let _unused = listing.files.insert(file);
            } else if let Some(digest) = line.strip_prefix("overrides ") {
                listing.overrides = Some(digest);
            } else if let Some((digest, path)) = line.split_once(' ')
                && digest != "environment"
            {
                let _unused = listing.inputs.insert(path, digest);
            }
        }
        listing
    }

    fn packages(&self) -> HashMap<&'a str, &'a str> {
        self.inputs
            .keys()
            .filter_map(|path| {
                let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
                is_build_file(name).then_some((dir, name))
            })
            .fold(HashMap::new(), |mut packages, (dir, name)| {
                let file = packages.entry(dir).or_insert(name);
                if name == "BUILD.bazel" {
                    *file = name;
                }
                packages
            })
    }

    fn names(&self) -> impl Iterator<Item = &&'a str> {
        self.files.iter().chain(self.inputs.keys())
    }
}

struct Stale {
    deep: Vec<String>,
    labels: Vec<String>,
    local: BTreeMap<String, String>,
    packages: BTreeSet<String>,
    watched: BTreeSet<String>,
}

impl Stale {
    fn widen(&mut self, names: &[String], repos: &HashSet<String>) {
        for name in names {
            let Some((repo, _)) = name.split_once("//") else {
                continue;
            };
            let Some((package, _)) = name.split_once(':') else {
                continue;
            };
            if repos.contains(repo) && !self.labels.contains(name) {
                let _inserted = self.packages.insert(package.to_owned());
                self.deep.push(dx_codegen::quote_label(name));
                self.labels.push(name.clone());
            }
        }
    }
}

fn is_build_file(name: &str) -> bool {
    matches!(name, "BUILD" | "BUILD.bazel")
}

fn is_bzl(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| matches!(extension, "bzl" | "scl"))
}

fn is_module_input(path: &str) -> bool {
    matches!(path, "MODULE.bazel" | "MODULE.bazel.lock") || path.ends_with(".MODULE.bazel")
}

fn is_repo_boundary(name: &str) -> bool {
    matches!(
        name,
        "MODULE.bazel" | "REPO.bazel" | "WORKSPACE" | "WORKSPACE.bazel"
    )
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    core::iter::successors(Some(path), |dir| (!dir.is_empty()).then(|| parent(dir))).skip(1)
}

fn bzl_label(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, name)) => format!("//{dir}:{name}"),
        None => format!("//:{path}"),
    }
}

fn bzl_loaders(bzls: &[String], workspace: &Path) -> Option<BTreeSet<String>> {
    if bzls.is_empty() {
        return Some(BTreeSet::new());
    }
    let impact = dx_adopt::bzl_impact(workspace, bzls, &[]).ok()?;
    let mut loaders = BTreeSet::new();
    for effect in impact.values() {
        let packages = match *effect {
            dx_adopt::BzlImpact::Global(_) | dx_adopt::BzlImpact::Extensions { .. } => {
                return None;
            }
            dx_adopt::BzlImpact::Packages(ref packages)
            | dx_adopt::BzlImpact::Aspect { ref packages, .. } => packages,
        };
        for scope in packages {
            let _inserted = loaders.insert(scope.strip_suffix(":all")?.to_owned());
        }
    }
    Some(loaders)
}

fn stale_packages(
    seed: &Seed<'_>,
    head: &str,
    workspace: &Path,
    repos: Option<&SeedRepos>,
    expression: &str,
) -> Option<Stale> {
    let (base, head) = (Listing::of(seed.manifest), Listing::of(head));
    if base.request.len() < 2 || base.request != head.request {
        return None;
    }
    let boundaries: HashSet<&str> = base
        .names()
        .chain(head.names())
        .filter_map(|path| {
            let (dir, name) = path.rsplit_once('/')?;
            is_repo_boundary(name).then_some(dir)
        })
        .collect();
    let bounded = |path: &str| ancestors(path).any(|dir| boundaries.contains(dir));
    let (base_packages, head_packages) = (base.packages(), head.packages());
    let owner = |packages: &HashMap<&str, &str>, dir: &str| {
        core::iter::once(dir)
            .chain(ancestors(dir))
            .find(|candidate| packages.contains_key(candidate))
            .map(str::to_owned)
    };
    let mut packages: BTreeSet<String> = BTreeSet::new();
    let mut bzls: Vec<String> = Vec::new();
    let mut module_changed = false;
    let changed_inputs = head
        .inputs
        .iter()
        .filter(|(path, digest)| base.inputs.get(*path) != Some(digest))
        .map(|(path, _)| *path)
        .chain(
            base.inputs
                .keys()
                .filter(|path| !head.inputs.contains_key(*path))
                .copied(),
        );
    for path in changed_inputs {
        let name = path.rsplit('/').next().unwrap_or(path);
        if bounded(path) {
            return None;
        }
        let moved = base.inputs.contains_key(path) != head.inputs.contains_key(path);
        let dir = parent(path);
        if is_build_file(name) {
            let _unused = packages.insert(dir.to_owned());
            if moved {
                for listing in [&base_packages, &head_packages] {
                    packages.extend(
                        ancestors(dir)
                            .find(|up| listing.contains_key(up))
                            .map(str::to_owned),
                    );
                }
            }
            continue;
        }
        if is_bzl(name) {
            bzls.push(path.to_owned());
        } else if is_module_input(path) {
            module_changed = true;
        } else {
            return None;
        }
        if moved {
            for listing in [&base_packages, &head_packages] {
                packages.extend(owner(listing, dir));
            }
        }
    }
    let changed_files = head.files.symmetric_difference(&base.files).copied();
    for path in changed_files {
        if bounded(path) {
            return None;
        }
        for listing in [&base_packages, &head_packages] {
            packages.extend(owner(listing, parent(path)));
        }
    }
    if module_changed
        && (repos.is_none() || base.overrides.is_none() || base.overrides != head.overrides)
    {
        return None;
    }
    let loaders = bzl_loaders(&bzls, workspace)?;
    let mut stale: BTreeSet<String> = packages
        .iter()
        .map(String::as_str)
        .chain(failed_entries(seed.failed).map(|(package, _)| package))
        .map(|dir| format!("//{dir}"))
        .chain(loaders)
        .collect();
    let labels: HashSet<String> = bzls.iter().map(|path| bzl_label(path)).collect();
    let changed = repos
        .map(|repos| &repos.changed)
        .filter(|changed| !changed.is_empty());
    let repo_changed = |label: &str| -> Option<bool> {
        let Some(changed) = changed else {
            return Some(false);
        };
        let repos = repos?;
        let repo = label.split_once("//").map_or(label, |(repo, _)| repo);
        let canonical = match repo.strip_prefix("@@") {
            Some(canonical) => canonical,
            None if repo.is_empty() => return Some(false),
            None => repos.mapping.get(repo.strip_prefix('@')?)?.as_str(),
        };
        Some(changed.contains(canonical))
    };
    let mut listed: HashSet<&str> = HashSet::new();
    for (package, mut loaded) in load_entries(seed.loads) {
        let _listed = listed.insert(package);
        let mut hit = repo_changed(package)?;
        for label in loaded.by_ref() {
            hit = hit || labels.contains(label) || repo_changed(label)?;
        }
        if hit {
            let _inserted = stale.insert(package.to_owned());
        }
    }
    let names = record_names(seed.records)?;
    for name in &names {
        let package = name
            .split_once(':')
            .map_or(name.as_str(), |(package, _)| package);
        let unlisted = changed.is_some() && !listed.contains(package);
        if unlisted || (!package.starts_with("//") && repo_changed(package)?) {
            let _inserted = stale.insert(package.to_owned());
        }
    }
    let local: BTreeMap<String, String> = stale
        .iter()
        .filter_map(|package| {
            let dir = package.strip_prefix("//")?;
            let build = head_packages.get(dir)?;
            let label = dx_codegen::quote_label(&format!("//{dir}:{build}"));
            Some((package.clone(), format!("siblings({label})")))
        })
        .collect();
    let external: Vec<String> = names
        .iter()
        .filter(|name| {
            !name.starts_with("//")
                && name
                    .split_once(':')
                    .is_some_and(|(package, _)| stale.contains(package))
        })
        .cloned()
        .collect();
    let mut deep: Vec<String> = external
        .iter()
        .map(|name| dx_codegen::quote_label(name))
        .collect();
    for pattern in expression.split([' ', '(', ')', '+']) {
        if let Some(repo) = pattern.strip_suffix("//...")
            && repo.starts_with('@')
            && repo_changed(repo)?
        {
            deep.push(pattern.to_owned());
        }
    }
    let moved: Vec<&str> = base
        .names()
        .filter(|name| !head.files.contains(*name) && !head.inputs.contains_key(*name))
        .chain(
            head.names()
                .filter(|name| !base.files.contains(*name) && !base.inputs.contains_key(*name)),
        )
        .copied()
        .collect();
    Some(Stale {
        deep,
        labels: external,
        local,
        packages: stale,
        watched: graph_watch::changed(seed.watched, &moved, workspace),
    })
}

pub(super) struct Walked {
    /// Every other file.
    pub files: Vec<String>,
    /// Graph inputs, read by content.
    pub inputs: Vec<String>,
}

pub(super) fn is_code(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| dx_families::source_extensions().contains(extension))
}

pub(super) fn is_graph_input(name: &str) -> bool {
    matches!(
        name,
        "BUILD"
            | "BUILD.bazel"
            | "MODULE.bazel"
            | "MODULE.bazel.lock"
            | "REPO.bazel"
            | ".bazelignore"
            | ".bazelversion"
    ) || name.as_bytes().ends_with(b".bzl")
        || name.as_bytes().ends_with(b".scl")
        || name.ends_with(".MODULE.bazel")
        || name.ends_with("bazelrc")
}

pub(super) fn is_convenience_link(name: &str, dir: &str) -> bool {
    dir.is_empty() && name.starts_with("bazel-")
}

pub(super) fn stamp_of(path: &Path) -> (String, bool) {
    let Ok(meta) = fs::metadata(path) else {
        return (String::from("?"), false);
    };
    let modified = meta.modified().ok();
    let nanos = modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |age| age.as_nanos());
    let racy = modified.is_none_or(load_graph::is_racy);
    let stamp = format!("{} {nanos}{}", meta.len(), inode_stamp(&meta));
    (stamp, racy)
}

#[cfg(unix)]
fn inode_stamp(meta: &fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt as _;
    format!(" {} {}.{}", meta.ino(), meta.ctime(), meta.ctime_nsec())
}

#[cfg(not(unix))]
fn inode_stamp(_meta: &fs::Metadata) -> String {
    String::new()
}

fn input_digest(path: &Path) -> Option<String> {
    let (stamp, racy) = stamp_of(path);
    if let Ok(known) = DIGESTS.lock()
        && let Some(entry) = known.get(path)
        && entry.0 == stamp
    {
        return Some(entry.1.clone());
    }
    let digest = dx_digest::sha256_hex(&load_graph::read_cached(path).ok()?);
    if !racy && let Ok(mut known) = DIGESTS.lock() {
        let _unused = known.insert(path.to_path_buf(), (stamp, digest.clone()));
    }
    Some(digest)
}

pub(super) fn par_map<T, R, F>(items: &[T], work: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    let workers = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let size = items.len().div_ceil(workers).max(1);
    thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(size)
            .map(|chunk| {
                let each = &work;
                scope.spawn(move || chunk.iter().map(each).collect::<Vec<R>>())
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|payload| panic::resume_unwind(payload))
            })
            .collect()
    })
}

pub(super) fn walk(workspace: &Path) -> Option<Walked> {
    let mut inputs: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    let local = format!("{LOCAL_DIR}/");
    load_graph::walk_workspace(workspace, &[".git"], |name, rel, dir| {
        let graph_input = is_graph_input(name);
        if graph_input {
            inputs.push(rel.to_owned());
        }
        if !graph_input && !rel.starts_with(&local) && !is_convenience_link(name, dir) {
            files.push(rel.to_owned());
        }
        false
    })
    .ok()?;
    let dx_rc = format!("{DX_DIR}/bazelrc");
    if workspace.join(&dx_rc).is_file() {
        inputs.push(dx_rc);
    }
    inputs.sort();
    inputs.dedup();
    files.sort();
    Some(Walked { files, inputs })
}

pub(super) fn head_text(
    argv: &[String],
    workspace: &Path,
    startup: &[String],
    inputs: &[String],
) -> Option<String> {
    let mut text = request_text(argv);
    environment_line(&mut text, workspace, startup)?;
    input_lines(&mut text, workspace, "", inputs)?;
    Some(text)
}

pub(super) fn environment_line(
    text: &mut String,
    workspace: &Path,
    startup: &[String],
) -> Option<()> {
    let key = stamp_key::environment(workspace, startup, &Host::current())?;
    writeln!(text, "environment {key}").ok()
}

pub(super) fn request_text(argv: &[String]) -> String {
    format!("{FORMAT}\n{}\n", argv.join("\0"))
}

pub(super) fn input_lines(
    text: &mut String,
    root: &Path,
    prefix: &str,
    inputs: &[String],
) -> Option<()> {
    let digests: Vec<String> = if prefix.is_empty() {
        digest_table::digests_of(root, inputs)?
            .iter()
            .map(dx_digest::to_hex)
            .collect()
    } else {
        par_map(inputs, |rel| input_digest(&root.join(rel)))
            .into_iter()
            .collect::<Option<_>>()?
    };
    for (rel, digest) in inputs.iter().zip(digests) {
        writeln!(text, "{digest} {prefix}{rel}").ok()?;
    }
    Some(())
}

pub(super) fn data_lines(
    text: &mut String,
    root: &Path,
    prefix: &str,
    files: &[String],
) -> Option<()> {
    let data: Vec<&String> = files
        .iter()
        .filter(|rel| !is_code(rel.rsplit('/').next().unwrap_or(rel)))
        .collect();
    let stamps = par_map(&data, |rel| stamp_of(&root.join(rel.as_str())));
    for (rel, (stamp, racy)) in data.iter().zip(stamps) {
        if racy {
            return None;
        }
        writeln!(text, "- {prefix}{rel} {stamp}").ok()?;
    }
    Some(())
}

fn manifest(argv: &[String], workspace: &Path) -> Option<String> {
    let Walked { inputs, files } = walk(workspace)?;
    let mut text = head_text(argv, workspace, stamp_key::startup_of(argv), &inputs)?;
    if let Some(overrides) = module_overrides(workspace) {
        let digest = dx_digest::sha256_hex(overrides.text.as_bytes());
        writeln!(text, "overrides {digest}").ok()?;
    }
    for rel in &files {
        writeln!(text, "- {rel}").ok()?;
    }
    Some(text)
}

fn names_key(argv: &[String], workspace: &Path) -> Option<String> {
    manifest(argv, workspace).map(|text| dx_digest::sha256_hex(text.as_bytes()))
}

fn aged(dir: &Path) -> Vec<(SystemTime, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut aged: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            if !name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    aged.sort_by(|left, right| right.cmp(left));
    aged
}

fn prune(dir: &Path) {
    for (_, stale) in aged(dir).into_iter().skip(KEEP) {
        drop(fs::remove_file(stale));
    }
}

#[cfg(test)]
#[path = "graph_seed_tests.rs"]
mod seed_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::FakeQuery;
    use crate::resolve::rule_graph;
    use core::time::Duration;
    use dx_os_sys_core::fs::link_dir;
    use dx_test_scratch::write_settled as write;
    use dx_testing::cli::strings;

    fn graph_argv() -> Vec<String> {
        rule_graph::query_argv(Path::new("/w"), &[])
    }

    fn workspace() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-resolve-graph-cache-");
        write(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write(scratch.path(), "pkg/BUILD.bazel", "").unwrap();
        write(scratch.path(), "pkg/defs.bzl", "").unwrap();
        write(scratch.path(), "pkg/a.py", "x = 1\n").unwrap();
        scratch
    }

    fn write_racy(root: &Path, rel: &str, text: &str) {
        write(root, rel, text).unwrap();
        let future = UNIX_EPOCH
            .checked_add(Duration::from_hours(1_000_000))
            .unwrap();
        fs::File::options()
            .write(true)
            .open(root.join(rel))
            .unwrap()
            .set_modified(future)
            .unwrap();
    }

    fn answers() -> FakeQuery {
        FakeQuery::new(vec![
            FakeQuery::ok("one\n"),
            FakeQuery::ok("two\n"),
            FakeQuery::ok("three\n"),
        ])
    }

    fn fill(root: &Path) {
        write(root, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        write(root, "pkg/BUILD.bazel", "").unwrap();
        write(root, "pkg/a.py", "x = 1\n").unwrap();
    }

    #[test]
    fn slots_of_one_pool_share_a_graph_and_others_do_not() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-graph-pool-");
        let root = scratch.path();
        let main = root.join("main");
        fill(&main);
        let base = root.join("pool");
        write(
            &base,
            &format!("{DX_DIR}/repo"),
            &format!("{}\n", main.display()),
        )
        .unwrap();
        let first = base.join("1");
        let second = base.join("2");
        let outside = root.join("outside");
        for workspace in [&first, &second, &outside] {
            fill(workspace);
        }
        let fake = answers();
        let argv = graph_argv();
        let answer = |workspace: &Path| {
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, workspace)
                .unwrap()
                .stdout
        };
        assert_eq!(answer(&first), b"one\n");
        assert_eq!(answer(&second), b"one\n");
        assert_eq!(fake.calls().len(), 1);
        assert_eq!(
            fs::read_dir(state::local_dir(&second).join(RULE_GRAPH))
                .unwrap()
                .count(),
            1
        );
        assert_eq!(answer(&outside), b"two\n");
        assert_eq!(fake.calls().len(), 2);
    }

    #[test]
    fn a_warm_run_skips_the_query_until_a_graph_input_changes() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = answers();
        let argv = graph_argv();
        let first = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        let warm = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(first.stdout, b"one\n");
        assert_eq!(warm.stdout, b"one\n");
        assert_eq!(warm.code, Some(0i32));
        assert_eq!(fake.calls().len(), 1);

        write(root, "pkg/a.py", "x = 2\n").unwrap();
        drop(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap(),
        );
        assert_eq!(fake.calls().len(), 1, "a source edit keeps the graph");

        for (rel, text) in [
            ("pkg/BUILD.bazel", "# edit\n"),
            ("pkg/defs.bzl", "# edit\n"),
        ] {
            let before = fake.calls().len();
            write(root, rel, text).unwrap();
            let got = PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap();
            assert_eq!(fake.calls().len(), before + 1, "{rel} invalidates");
            assert_ne!(got.stdout, b"one\n");
        }
    }

    #[test]
    fn a_racy_stamp_is_never_a_key() {
        let scratch = workspace();
        let root = scratch.path();
        let input = |text: &str| {
            write_racy(root, "pkg/BUILD.bazel", text);
            let mut lines = String::new();
            input_lines(&mut lines, root, "", &strings(&["pkg/BUILD.bazel"])).unwrap();
            lines
        };
        assert_ne!(
            input("one\n"),
            input("two\n"),
            "an input is keyed by content"
        );
        write_racy(root, "pkg/data.txt", "one\n");
        let data = strings(&["pkg/data.txt"]);
        assert_eq!(data_lines(&mut String::new(), root, "", &data), None);
        let past = SystemTime::now()
            .checked_sub(Duration::from_hours(1))
            .unwrap();
        fs::File::options()
            .write(true)
            .open(root.join("pkg/data.txt"))
            .unwrap()
            .set_modified(past)
            .unwrap();
        assert_eq!(data_lines(&mut String::new(), root, "", &data), Some(()));
    }

    #[test]
    fn bazel_convenience_links_in_the_root_keep_the_graph() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = answers();
        let argv = graph_argv();
        drop(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap(),
        );
        let output = dx_test_scratch::tempdir("dx-graph-cache-output-");
        link_dir(output.path(), &root.join("bazel-bin")).unwrap();
        let warm = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(warm.stdout, b"one\n");
        assert_eq!(fake.calls().len(), 1);
    }

    #[test]
    fn adding_or_deleting_a_source_file_invalidates() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = answers();
        let argv = graph_argv();
        drop(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap(),
        );
        assert_eq!(fake.calls().len(), 1);

        write(root, "pkg/new.py", "y = 1\n").unwrap();
        let added = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(fake.calls().len(), 2, "an added file can match a glob");
        assert_eq!(added.stdout, b"two\n");

        fs::remove_file(root.join("pkg/a.py")).unwrap();
        let deleted = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(fake.calls().len(), 3, "a deleted file can leave a glob");
        assert_eq!(deleted.stdout, b"three\n");
    }

    #[test]
    fn inside_a_snapshot_a_new_file_keeps_the_key_until_it_is_forgotten() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = answers();
        let argv = graph_argv();
        let guard = dx_adopt::FileSnapshot::begin();
        drop(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap(),
        );
        write(root, "pkg/new.py", "y = 1\n").unwrap();
        let held = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(fake.calls().len(), 1);
        assert_eq!(held.stdout, b"one\n");
        dx_adopt::FileSnapshot::forget();
        let fresh = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(fake.calls().len(), 2);
        assert_eq!(fresh.stdout, b"two\n");
        drop(guard);
    }

    #[test]
    fn alternating_scopes_keep_each_answer() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = answers();
        let scoped = graph_argv();
        let mut other = graph_argv();
        other.insert(1, "--output_base=/o".to_owned());
        let mut got = Vec::new();
        for argv in [&scoped, &other, &scoped, &other] {
            let result = PersistentGraphQuery::new(&fake)
                .run_query(argv, root)
                .unwrap();
            got.push(result.stdout);
        }
        assert_eq!(got, [&b"one\n"[..], b"two\n", b"one\n", b"two\n"]);
        assert_eq!(fake.calls().len(), 2);
    }

    #[test]
    fn a_write_keeps_the_newest_entries() {
        let scratch = workspace();
        let root = scratch.path();
        let dir = state::local_dir(root).join(RULE_GRAPH);
        let cache =
            |scope: usize| GraphCache::new(root, RULE_GRAPH, &strings(&[&scope.to_string()]));
        cache(0).write(b"0\n");
        assert_eq!(cache(0).read().as_deref(), Some(&b"0\n"[..]));
        write(root, ".dx/local/rule_graph/.staging", "").unwrap();
        let first = dir.join(cache(0).key.unwrap());
        let oldest = UNIX_EPOCH.checked_add(Duration::from_secs(1)).unwrap();
        fs::File::options()
            .write(true)
            .open(&first)
            .unwrap()
            .set_modified(oldest)
            .unwrap();
        for scope in 1..=KEEP {
            cache(scope).write(b"n\n");
        }
        assert_eq!(cache(0).read(), None, "the oldest entry is pruned");
        for scope in 1..=KEEP {
            assert!(cache(scope).read().is_some(), "{scope}");
        }
        assert!(
            dir.join(".staging").exists(),
            "a staging file is not an entry"
        );
    }

    #[test]
    fn module_inputs_ignore_code_and_track_everything_else() {
        let scratch = workspace();
        let root = scratch.path();
        write(root, "pkg/Cargo.toml", "[package]\n").unwrap();
        let argv = graph_argv();
        let cache =
            || GraphCache::for_module_scan(&ModuleScan::new(root, &[], &[]), "fresh", &argv);
        cache().write(b"current\n");
        assert_eq!(cache().read().as_deref(), Some(&b"current\n"[..]));
        for (rel, text) in [
            ("pkg/a.py", "x = 22\n"),
            ("pkg/new.rs", "fn f() {}\n"),
            ("pkg/notes.md", "# notes\n"),
        ] {
            write(root, rel, text).unwrap();
            assert!(cache().read().is_some(), "{rel} keeps the key");
        }
        write(root, "registry/bazel_registry.json", "{}\n").unwrap();
        let registry_rc = format!(
            "common --registry=file://{}\n",
            root.join("registry").display()
        );
        for (rel, text) in [
            ("pkg/Cargo.toml", "[package]\nname = \"x\"\n"),
            ("pkg/Cargo.lock", "version = 3\n"),
            ("pkg/BUILD.bazel", "# edit\n"),
            ("pkg/defs.bzl", "# edit\n"),
            ("MODULE.bazel", "module(name = \"w\", version = \"1\")\n"),
            ("MODULE.bazel.lock", "{}\n"),
            (".bazelrc", &registry_rc),
            ("user.bazelrc", "build --jobs=3\n"),
            (".bazelversion", "9.4.0\n"),
        ] {
            write(root, rel, text).unwrap();
            assert_eq!(cache().read(), None, "{rel} invalidates");
            cache().write(b"current\n");
            assert!(cache().read().is_some(), "{rel} settles");
        }
        let other = GraphCache::for_module_scan(
            &ModuleScan::new(root, &[], &[]),
            "fresh",
            &strings(&["other"]),
        );
        assert_eq!(other.read(), None, "the request is part of the key");
    }

    #[test]
    fn other_argv_and_failures_are_not_cached() {
        let scratch = workspace();
        let root = scratch.path();
        let fake = FakeQuery::new(vec![
            FakeQuery::failed("boom"),
            FakeQuery::ok("fine\n"),
            FakeQuery::ok("again\n"),
        ]);
        let mut argv = graph_argv();
        assert_eq!(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap()
                .code,
            Some(2i32)
        );
        drop(
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap(),
        );
        argv.insert(1, "--output_base=/o".to_owned());
        let got = PersistentGraphQuery::new(&fake)
            .run_query(&argv, root)
            .unwrap();
        assert_eq!(
            got.stdout, b"again\n",
            "startup options are part of the key"
        );
        assert_eq!(fake.calls().len(), 3);
    }

    #[test]
    fn repository_options_above_the_cache_key_separate_graphs() {
        let cases: [(&[&str], &[&str], usize); 3] = [
            (&["--deleted_packages=//foo"], &[], 2),
            (&["--package_path=a"], &["--package_path=b"], 2),
            (&["--lockfile_mode=error"], &["--lockfile_mode=error"], 1),
        ];
        for (first, second, calls) in cases {
            let scratch = workspace();
            let root = scratch.path();
            let fake = answers();
            let argv = graph_argv();
            for options in [first, second] {
                let cache = PersistentGraphQuery::new(&fake);
                drop(
                    crate::resolve::RepositoryOptionsQuery::new(&cache, &strings(options))
                        .run_query(&argv, root)
                        .unwrap(),
                );
            }
            assert_eq!(fake.calls().len(), calls, "{first:?} then {second:?}");
        }
    }
}
