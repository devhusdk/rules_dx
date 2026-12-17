use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use core::cell::{Cell, OnceCell, RefCell};
use core::fmt::{self, Write as _};
use core::num::NonZeroUsize;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use super::changed::module_overrides;
use super::client_env::ClientEnv;
use super::module_scan::ModuleScan;
use super::repo_watch::{OPAQUE, WatchTable, read_watches};
use super::rule_graph::{
    Completed, DanglingRepos, GraphTiming, ModuleReads, ON_DISK, compact, complete, fetch_stale,
    full_graph_argv, is_graph_query, package_errors, packages_argv, query_output_base,
    reached_packages, record_names, record_packages, splice,
};
use super::types::KEEP_GOING_PARTIAL;
use super::wrapper_probe::{added_digest, options_digest, verb_of};
use super::{GraphLoader, QueryResult, QueryRunner, SeedRepos, ServedGraph, WatchMemo};
use crate::plan::{QUALITY_SET_ENV, without_quality_set};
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
use std::sync::{LazyLock, Mutex, PoisonError};
use std::thread;

const FORMAT: &str = "dx-rule-graph-v13";

const KEEP: usize = 4;

const QUALITY_REPO: &str = "dx_quality";

const NOT_ON_DISK: &str = "fetching repositories is disabled";

const WATCHED: &str = "watched\n";

const WATCH_TABLE: &str = "watches ";

const RACY: core::time::Duration = core::time::Duration::from_secs(2);

const QUERY: &str = "query";

static WRAPPED: LazyLock<Mutex<HashMap<PathBuf, Option<QueryProbe>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static DIGESTS: LazyLock<Mutex<HashMap<PathBuf, (String, String)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Clone)]
struct QueryProbe {
    added: String,
    options: String,
    reported: ClientEnv,
}

struct Checked<'runner> {
    inner: &'runner dyn QueryRunner,
    mismatched: Cell<bool>,
}

impl QueryRunner for Checked<'_> {
    fn bazel_runs(&self) -> usize {
        self.inner.bazel_runs()
    }

    fn fetch_registry_file(&self, url: &str) -> Option<Vec<u8>> {
        self.inner.fetch_registry_file(url)
    }

    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn build_options(&self) -> &[String] {
        self.inner.build_options()
    }

    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_info(argv, cwd)
    }

    fn effective_options(&self, argv: &[String], cwd: &Path) -> Option<dx_bep::ParsedOptions> {
        self.inner.effective_options(argv, cwd)
    }

    fn watch_memo(&self) -> Option<&WatchMemo> {
        self.inner.watch_memo()
    }

    fn client_env(&self) -> ClientEnv {
        self.inner.client_env()
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let probed = WRAPPED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(cwd)
            .cloned();
        let Some(probed) = probed.filter(|_| verb_of(argv) == Some(QUERY)) else {
            return self.inner.run_query(argv, cwd);
        };
        let (result, added) = self.inner.run_query_added(argv, cwd)?;
        if probed.is_none_or(|probed| added != Some(probed.added)) {
            self.mismatched.set(true);
            drop(
                WRAPPED
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(cwd.to_path_buf(), None),
            );
        }
        Ok(result)
    }
}

pub struct PersistentGraphQuery<'runner> {
    build_options: Vec<String>,
    inner: Checked<'runner>,
    modules: ModuleReads,
    seed: RefCell<Option<Offer>>,
    served: RefCell<Option<ServedGraph>>,
    timing: RefCell<Option<GraphTiming>>,
    verdicts: RefCell<HashMap<String, (String, bool)>>,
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
    #[inline]
    #[must_use]
    pub fn new(runner: &'runner dyn QueryRunner) -> Self {
        PersistentGraphQuery {
            build_options: Vec::new(),
            inner: Checked {
                inner: runner,
                mismatched: Cell::new(false),
            },
            modules: ModuleReads::default(),
            seed: RefCell::new(None),
            served: RefCell::new(None),
            timing: RefCell::new(None),
            verdicts: RefCell::new(HashMap::new()),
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

#[derive(Debug)]
pub struct GraphCache {
    dir: PathBuf,
    key: Option<String>,
    shared: Option<PathBuf>,
    workspace: PathBuf,
}

impl GraphCache {
    #[inline]
    #[must_use]
    pub fn for_module_scan(scan: &ModuleScan, file: &str, argv: &[String]) -> Self {
        Self {
            dir: state::local_dir(scan.workspace()).join(file),
            key: scan.key(argv),
            shared: None,
            workspace: scan.workspace().to_path_buf(),
        }
    }

    #[inline]
    #[must_use]
    pub fn new(workspace: &Path, file: &str, argv: &[String]) -> Self {
        Self {
            dir: state::local_dir(workspace).join(file),
            key: names_key(argv, workspace),
            shared: None,
            workspace: workspace.to_path_buf(),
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
            workspace: workspace.to_path_buf(),
        }
    }

    #[must_use]
    pub(crate) fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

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

    #[inline]
    pub fn write(&self, body: &[u8]) {
        let Some(key) = self.key.as_deref() else {
            return;
        };
        if WRAPPED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&self.workspace)
            .is_some_and(Option::is_none)
        {
            return;
        }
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
    fn effective_options(&self, argv: &[String], cwd: &Path) -> Option<dx_bep::ParsedOptions> {
        self.inner.effective_options(argv, cwd)
    }

    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if full_graph_argv(argv).is_some() || is_graph_query(argv) {
            self.probe_wrapper(argv, cwd);
        }
        if let Some(full) = full_graph_argv(argv) {
            return self.run_main_query(argv, &full, cwd);
        }
        if !is_graph_query(argv) {
            let result = self.inner.run_query(argv, cwd)?;
            self.modules.keep(argv, cwd, &result);
            return Ok(result);
        }
        let reads = self.modules.drain();
        let head = graph_head(argv, cwd);
        let cache =
            GraphCache::pooled_key(cwd, RULE_GRAPH, head.as_ref().map(|head| head.key.clone()));
        let body = cache.read();
        let cached = body.as_deref().and_then(Seed::unpack);
        if let (Some(seed), Some(head)) = (cached.as_ref(), head.as_ref()) {
            if self.serves(head, seed, cwd) {
                let result = answer(seed.records.to_vec(), seed.failed);
                *self.served.borrow_mut() = Some(ServedGraph {
                    body: Rc::from(body.as_deref().unwrap_or_default()),
                    unchanged: false,
                });
                return Ok(result);
            }
            let mapped = self.mapping().map(|mapping| SeedRepos {
                changed: BTreeSet::new(),
                mapping,
            });
            let basis = Basis {
                seed,
                repos: mapped.as_ref(),
            };
            if let Some(result) = self.refresh_from(argv, cwd, head, &cache, basis, &reads)? {
                return Ok(result);
            }
        }
        if let Some(head) = head.as_ref()
            && let Some(result) = self.refresh(argv, cwd, head, &cache, &reads)?
        {
            return Ok(result);
        }
        let roots = argv.last().and_then(|expression| roots_of(expression));
        let since = SystemTime::now();
        let start = Instant::now();
        let wanted = || {
            cached
                .as_ref()
                .map(|seed| graph_repos(seed, None))
                .unwrap_or_default()
        };
        let run = || match roots {
            Some(roots) => self.on_disk(argv, cwd, roots, &reads, &wanted),
            None => self.inner.run_query(argv, cwd),
        };
        let completed = self.complete(argv, cwd, &run, &[], start, &reads)?;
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
            let failed = failed_text(&errors);
            let mapping = self.mapping();
            let graph = Graph {
                failed: &failed,
                loads: &loads,
                records: &result.stdout,
            };
            if let Some(head) = head.as_ref()
                && let Some(table) = self.kept_table(argv, cwd, None, since, &BTreeSet::new())?
                && let Some(manifest) = head.with(
                    &graph.confined(table, argv, mapping.as_ref()),
                    cwd,
                    &self.env_at(cwd),
                )
            {
                self.keep(&cache, &manifest, &loads, &failed, &result.stdout, false);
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

    #[inline]
    fn watch_memo(&self) -> Option<&WatchMemo> {
        self.inner.watch_memo()
    }

    #[inline]
    fn client_env(&self) -> ClientEnv {
        self.inner.client_env()
    }

    #[inline]
    fn kept_graph_repos(&self, argv: &[String], cwd: &Path) -> Option<BTreeSet<String>> {
        let head = graph_head(argv, cwd)?;
        let body = GraphCache::pooled_key(cwd, RULE_GRAPH, Some(head.key.clone())).read()?;
        let seed = Seed::unpack(&body)?;
        self.serves(&head, &seed, cwd)
            .then(|| graph_repos(&seed, None))
    }
}

impl PersistentGraphQuery<'_> {
    fn serves(&self, head: &Head, seed: &Seed<'_>, cwd: &Path) -> bool {
        let manifest = dx_digest::Digest::blake3(seed.manifest.as_bytes()).to_hex();
        if let Some((known, verdict)) = self.verdicts.borrow().get(&head.key)
            && *known == manifest
        {
            return *verdict;
        }
        let verdict = head.serves(seed, cwd, &self.env_at(cwd));
        drop(
            self.verdicts
                .borrow_mut()
                .insert(head.key.clone(), (manifest, verdict)),
        );
        verdict
    }

    fn env_at(&self, cwd: &Path) -> ClientEnv {
        let reported: Vec<ClientEnv> = WRAPPED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(cwd)
            .into_iter()
            .flatten()
            .map(|probe| probe.reported.clone())
            .collect();
        self.inner.client_env().reported(&reported)
    }

    fn mapping(&self) -> Option<BTreeMap<String, String>> {
        self.seed
            .borrow()
            .as_ref()
            .and_then(|offer| offer.repos.as_ref())
            .map(|repos| repos.mapping.clone())
    }

    fn kept_table(
        &self,
        argv: &[String],
        cwd: &Path,
        carried: Option<WatchTable>,
        since: SystemTime,
        checked: &BTreeSet<String>,
    ) -> io::Result<Option<WatchTable>> {
        let table = match query_output_base(&self.inner, argv, cwd)? {
            Some(base) => {
                let watches = read_watches(&self.inner, &base, cwd);
                match carried {
                    Some(carried) => watches.merged_into(carried, since, checked).ok(),
                    None => watches.fetched(),
                }
            }
            None => Some(carried.unwrap_or_default()),
        };
        Ok(table.map(|table| {
            let racy = table.edited_since(cwd, since.checked_sub(RACY).unwrap_or(UNIX_EPOCH));
            table.touched(&racy)
        }))
    }

    fn probe_wrapper(&self, argv: &[String], cwd: &Path) {
        let host = Host::current();
        if stamp_key::wrappers(cwd, &host).is_empty()
            || WRAPPED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains_key(cwd)
        {
            return;
        }
        let digest = stamp_key::probe_argv(argv, QUERY).and_then(|probe| {
            let options = self.inner.effective_options(&probe, cwd)?;
            Some(QueryProbe {
                added: added_digest(&options, &probe),
                options: options_digest(&options, &probe, cwd, &host)?,
                reported: ClientEnv::from_reported(options.client_env),
            })
        });
        drop(
            WRAPPED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(cwd.to_path_buf(), digest),
        );
    }

    fn run_main_query(
        &self,
        argv: &[String],
        full: &[String],
        cwd: &Path,
    ) -> io::Result<QueryResult> {
        if let Some(head) = graph_head(full, cwd)
            && let Some(body) =
                GraphCache::pooled_key(cwd, RULE_GRAPH, Some(head.key.clone())).read()
            && let Some(seed) = Seed::unpack(&body)
            && self.serves(&head, &seed, cwd)
        {
            return Ok(answer(seed.records.to_vec(), seed.failed));
        }
        let head = manifest(argv, cwd);
        let key = head
            .as_deref()
            .map(|text| dx_digest::sha256_hex(text.as_bytes()));
        let cache = GraphCache::pooled_key(cwd, &format!("{RULE_GRAPH}/main"), key);
        if let Some(body) = cache.read()
            && let Some(seed) = Seed::unpack(&body)
        {
            return Ok(answer(seed.records.to_vec(), seed.failed));
        }
        let fetching: Vec<String> = argv
            .iter()
            .filter(|arg| *arg != "--repository_disable_download")
            .cloned()
            .collect();
        let mut result = self.inner.run_query(&fetching, cwd)?;
        if result.code == Some(0i32)
            && let Some(records) = core::str::from_utf8(&result.stdout).ok().and_then(compact)
        {
            result.stdout = records;
            if let Some(head) = head.as_deref() {
                cache.write(&pack(head, "", "", &result.stdout));
            }
        }
        Ok(result)
    }

    fn keep(
        &self,
        cache: &GraphCache,
        head: &str,
        loads: &str,
        failed: &str,
        records: &[u8],
        unchanged: bool,
    ) {
        if self.inner.mismatched.get() {
            return;
        }
        let body = pack(head, loads, failed, records);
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
        reads: &ModuleReads,
    ) -> io::Result<Completed> {
        let first = run()?;
        let query = start.elapsed();
        let completed = complete(
            &self.inner,
            reads,
            argv,
            &self.build_options,
            cwd,
            first,
            asked,
        )?;
        *self.timing.borrow_mut() = Some(GraphTiming {
            closure: start.elapsed().saturating_sub(query),
            fetched: completed.fetched,
            query,
            rounds: completed.rounds,
            unfetched: completed.unfetched,
        });
        Ok(completed)
    }

    fn on_disk(
        &self,
        argv: &[String],
        cwd: &Path,
        roots: &str,
        reads: &ModuleReads,
        wanted: &dyn Fn() -> BTreeSet<String>,
    ) -> io::Result<QueryResult> {
        let file = |expression: &str| {
            query_file(expression)
                .ok_or_else(|| io::Error::other("cannot write the graph query file"))
        };
        let graph = file(&loads_query(&format!("deps({roots})")))?;
        let mut query = packages_argv(argv, graph.path());
        query.extend(ON_DISK.map(str::to_owned));
        let dangling = DanglingRepos::locate(&self.inner, argv, cwd)?;
        if let Some(links) = &dangling {
            links.prefetch(&self.inner, reads, &self.build_options, cwd, wanted)?;
        }
        let mut first = self.inner.run_query(&query, cwd)?;
        let mut tried = BTreeSet::new();
        while first.code != Some(0i32)
            && let Some(links) = &dangling
            && links.refetch(
                &self.inner,
                &self.build_options,
                cwd,
                &first.stderr,
                &mut tried,
            )?
        {
            first = self.inner.run_query(&query, cwd)?;
        }
        if !matches!(first.code, Some(0i32 | KEEP_GOING_PARTIAL))
            && String::from_utf8_lossy(&first.stderr).contains(NOT_ON_DISK)
        {
            let prime = file(&format!("buildfiles({roots})"))?;
            drop(
                self.inner
                    .run_query(&packages_argv(argv, prime.path()), cwd)?,
            );
            return self.inner.run_query(&query, cwd);
        }
        if fetch_stale(&self.inner, argv, &self.build_options, cwd, &first.stderr)? {
            return self.inner.run_query(&query, cwd);
        }
        Ok(first)
    }

    fn refresh(
        &self,
        argv: &[String],
        cwd: &Path,
        head: &Head,
        cache: &GraphCache,
        reads: &ModuleReads,
    ) -> io::Result<Option<QueryResult>> {
        let offered = self.seed.borrow();
        let Some(offer) = offered.as_ref() else {
            return Ok(None);
        };
        let Some(seed) = offer.graph().and_then(Seed::unpack) else {
            return Ok(None);
        };
        self.refresh_from(
            argv,
            cwd,
            head,
            cache,
            Basis {
                seed: &seed,
                repos: offer.repos.as_ref(),
            },
            reads,
        )
    }

    fn refresh_from(
        &self,
        argv: &[String],
        cwd: &Path,
        head: &Head,
        cache: &GraphCache,
        Basis { seed, repos }: Basis<'_, '_>,
        reads: &ModuleReads,
    ) -> io::Result<Option<QueryResult>> {
        let expression = argv.last().map_or("", String::as_str);
        let Some(table) = seed_table(seed.manifest) else {
            return Ok(None);
        };
        let Some(seeded) = head.with(&table, cwd, &self.env_at(cwd)) else {
            return Ok(None);
        };
        let Some(Stale {
            labels,
            packages,
            read,
            terms,
        }) = stale_packages(seed, &seeded, cwd, repos, expression)
        else {
            return Ok(None);
        };
        let mapping = repos.map(|repos| &repos.mapping);
        let carried = table.touched(&read);
        if packages.is_empty() && terms.is_empty() {
            let graph = Graph {
                failed: seed.failed,
                loads: seed.loads,
                records: seed.records,
            };
            let kept = graph.confined(carried, argv, mapping);
            let Some(manifest) = head.with(&kept, cwd, &self.env_at(cwd)) else {
                return Ok(None);
            };
            self.keep(
                cache,
                &manifest,
                seed.loads,
                seed.failed,
                seed.records,
                true,
            );
            return Ok(Some(answer(seed.records.to_vec(), seed.failed)));
        }
        let since = SystemTime::now();
        let mut fresh = String::new();
        let mut failed: Vec<&str> = failed_entries(seed.failed)
            .filter(|(package, _)| !packages.contains(&format!("//{package}")))
            .map(|(_, line)| line)
            .collect();
        let mut errors = Vec::new();
        let mut checked = BTreeSet::new();
        if !terms.is_empty() {
            let roots = terms.join(" + ");
            let start = Instant::now();
            let wanted = || graph_repos(seed, Some(&packages));
            let run = || self.on_disk(argv, cwd, &roots, reads, &wanted);
            let completed = self.complete(argv, cwd, &run, &labels, start, reads)?;
            let result = completed.result;
            let found = if result.code == Some(0i32) {
                Some(Vec::new())
            } else {
                package_errors(cwd, &result.stderr)
            };
            let text = String::from_utf8(result.stdout).ok();
            match (text, found) {
                (Some(text), Some(found)) if completed.described => {
                    checked = loaded_cleanly(read, &text, &result.stderr, repos);
                    fresh = text;
                    errors = found;
                }
                _ => return Ok(None),
            }
        }
        let added = failed_text(&errors);
        failed.extend(added.lines());
        let loads = merge_loads(seed.loads, &loads_of(&fresh));
        let Some(records) = splice(seed.records, &fresh, &packages) else {
            return Ok(None);
        };
        let failed: String = failed.iter().flat_map(|line| [*line, "\n"]).collect();
        let graph = Graph {
            failed: &failed,
            loads: &loads,
            records: &records,
        };
        if let Some(kept) = self.kept_table(argv, cwd, Some(carried), since, &checked)?
            && let Some(manifest) =
                head.with(&graph.confined(kept, argv, mapping), cwd, &self.env_at(cwd))
        {
            self.keep(cache, &manifest, &loads, &failed, &records, false);
        }
        Ok(Some(answer(records, &failed)))
    }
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

fn roots_of(expression: &str) -> Option<&str> {
    expression
        .strip_prefix("kind('rule', deps(")?
        .strip_suffix("))")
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

fn graph_repos(seed: &Seed<'_>, packages: Option<&BTreeSet<String>>) -> BTreeSet<String> {
    let mut reached = reached_packages(seed.records, packages).unwrap_or_default();
    reached.extend(packages.into_iter().flatten().cloned());
    let loaded = load_entries(seed.loads)
        .filter(|(package, _)| packages.is_none() || reached.contains(*package))
        .flat_map(|(_, loads)| loads);
    reached
        .iter()
        .map(String::as_str)
        .chain(loaded)
        .map(|label| label.split_once("//").map_or(label, |(repo, _)| repo))
        .filter(|repo| repo.starts_with('@') && !repo.trim_start_matches('@').is_empty())
        .map(str::to_owned)
        .collect()
}

fn loaded_cleanly(
    read: BTreeSet<String>,
    fresh: &str,
    stderr: &[u8],
    repos: Option<&SeedRepos>,
) -> BTreeSet<String> {
    let stderr = String::from_utf8_lossy(stderr);
    read.into_iter()
        .filter(|repo| {
            let apparent = repos
                .into_iter()
                .flat_map(|repos| &repos.mapping)
                .filter(|(_, canonical)| *canonical == repo)
                .map(|(name, _)| format!("@{name}"));
            let spellings: Vec<String> = core::iter::once(format!("@@{repo}"))
                .chain(apparent)
                .collect();
            let loaded = spellings
                .iter()
                .any(|spelling| fresh.contains(&format!("\"{spelling}//")));
            let failing = spellings
                .iter()
                .any(|spelling| stderr.contains(spelling.as_str()))
                || stderr.contains(&format!("/external/{repo}/"));
            loaded && !failing
        })
        .collect()
}

struct Graph<'a> {
    failed: &'a str,
    loads: &'a str,
    records: &'a [u8],
}

impl Graph<'_> {
    fn confined(
        &self,
        table: WatchTable,
        argv: &[String],
        mapping: Option<&BTreeMap<String, String>>,
    ) -> WatchTable {
        if failed_entries(self.failed).next().is_some() {
            return table;
        }
        let Some(packages) = record_packages(self.records) else {
            return table;
        };
        let loaded = load_entries(self.loads)
            .flat_map(|(package, loaded)| core::iter::once(package).chain(loaded));
        let patterns = argv
            .last()
            .map_or("", String::as_str)
            .split([' ', '(', ')', '+'])
            .map(|pattern| pattern.trim_matches(['\'', '"']));
        let read: Option<BTreeSet<String>> = packages
            .iter()
            .map(String::as_str)
            .chain(loaded)
            .chain(patterns)
            .map(|label| label.split_once("//").map_or(label, |(repo, _)| repo))
            .filter(|repo| repo.starts_with('@') && !repo.trim_start_matches('@').is_empty())
            .map(|repo| match repo.strip_prefix("@@") {
                Some(canonical) => Some(canonical.to_owned()),
                None => mapping?.get(repo.strip_prefix('@')?).cloned(),
            })
            .collect();
        match read {
            Some(read) => table.only(&read),
            None => table,
        }
    }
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

fn pack(manifest: &str, loads: &str, failed: &str, records: &[u8]) -> Vec<u8> {
    let mut body = format!(
        "{}\n{manifest}{}\n{loads}{}\n{failed}",
        manifest.len(),
        loads.len(),
        failed.len()
    )
    .into_bytes();
    body.extend_from_slice(records);
    body
}

struct Basis<'basis, 'seed> {
    repos: Option<&'basis SeedRepos>,
    seed: &'basis Seed<'seed>,
}

struct Seed<'a> {
    failed: &'a str,
    loads: &'a str,
    manifest: &'a str,
    records: &'a [u8],
}

impl<'a> Seed<'a> {
    fn unpack(body: &'a [u8]) -> Option<Self> {
        let (manifest, rest) = sized(body)?;
        let (loads, rest) = sized(rest)?;
        let (failed, records) = sized(rest)?;
        Some(Seed {
            failed: core::str::from_utf8(failed).ok()?,
            loads: core::str::from_utf8(loads).ok()?,
            manifest: core::str::from_utf8(manifest).ok()?,
            records,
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
    quality: Option<&'a str>,
    request: Vec<&'a str>,
    watches: HashMap<&'a str, &'a str>,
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
            } else if let Some(set) = line.strip_prefix("quality ") {
                listing.quality = Some(set);
            } else if line.starts_with(WATCH_TABLE) {
            } else if let Some((repo, digest)) = line
                .strip_prefix("watch ")
                .and_then(|rest| rest.split_once(' '))
            {
                let _unused = listing.watches.insert(repo, digest);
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
    labels: Vec<String>,
    packages: BTreeSet<String>,
    read: BTreeSet<String>,
    terms: Vec<String>,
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

fn is_quality_repo(repo: &str) -> bool {
    let name = repo.trim_start_matches('@');
    name == QUALITY_REPO
        || name
            .strip_suffix(QUALITY_REPO)
            .is_some_and(|scope| scope.ends_with(['+', '~']))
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
    let mut changed_repos: BTreeSet<&str> = base
        .watches
        .iter()
        .filter(|(repo, digest)| **digest == OPAQUE || head.watches.get(*repo) != Some(*digest))
        .chain(
            head.watches
                .iter()
                .filter(|(repo, _)| !base.watches.contains_key(*repo)),
        )
        .map(|(repo, _)| *repo)
        .collect();
    changed_repos.extend(
        repos
            .into_iter()
            .flat_map(|repos| &repos.changed)
            .map(String::as_str),
    );
    let changed = Some(&changed_repos).filter(|changed| !changed.is_empty());
    let repo_changed = |label: &str| -> Option<bool> {
        let Some(changed) = changed else {
            return Some(false);
        };
        let repo = label.split_once("//").map_or(label, |(repo, _)| repo);
        let canonical = match repo.strip_prefix("@@") {
            Some(canonical) => canonical,
            None if repo.is_empty() => return Some(false),
            None => match repos {
                Some(repos) => repos.mapping.get(repo.strip_prefix('@')?)?.as_str(),
                None => return Some(true),
            },
        };
        Some(changed.contains(canonical))
    };
    let quality_changed = base.quality != head.quality;
    let reads_quality = |label: &str| {
        quality_changed && is_quality_repo(label.split_once("//").map_or(label, |(repo, _)| repo))
    };
    let mut listed: HashSet<&str> = HashSet::new();
    for (package, mut loaded) in load_entries(seed.loads) {
        let _listed = listed.insert(package);
        let mut hit = reads_quality(package) || repo_changed(package)?;
        for label in loaded.by_ref() {
            hit = hit || labels.contains(label) || reads_quality(label) || repo_changed(label)?;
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
        if unlisted
            || (!package.starts_with("//") && (reads_quality(package) || repo_changed(package)?))
        {
            let _inserted = stale.insert(package.to_owned());
        }
    }
    let mut terms: Vec<String> = stale
        .iter()
        .filter_map(|package| {
            let dir = package.strip_prefix("//")?;
            let build = head_packages.get(dir)?;
            let label = dx_codegen::quote_label(&format!("//{dir}:{build}"));
            Some(format!("siblings({label})"))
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
    terms.extend(external.iter().map(|name| dx_codegen::quote_label(name)));
    for pattern in expression.split([' ', '(', ')', '+']) {
        if let Some(repo) = pattern.strip_suffix("//...")
            && repo.starts_with('@')
            && repo_changed(repo)?
        {
            terms.push(pattern.to_owned());
        }
    }
    let canonical = |label: &str| -> Option<String> {
        let repo = label.split_once("//").map_or(label, |(repo, _)| repo);
        match repo.strip_prefix("@@") {
            Some(canonical) => Some(canonical.to_owned()),
            None => repos?.mapping.get(repo.strip_prefix('@')?).cloned(),
        }
    };
    let mut read: BTreeSet<String> = load_entries(seed.loads)
        .filter(|(package, _)| stale.contains(*package))
        .flat_map(|(package, loaded)| core::iter::once(package).chain(loaded))
        .chain(external.iter().map(String::as_str))
        .chain(terms.iter().filter_map(|term| term.strip_suffix("//...")))
        .filter_map(canonical)
        .collect();
    read.retain(|repo| changed_repos.contains(repo.as_str()));
    Some(Stale {
        labels: external,
        packages: stale,
        read,
        terms,
    })
}

pub(super) struct Walked {
    pub files: Vec<String>,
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
    let change = dx_os_sys_core::fs::change(path, &meta).ok();
    let racy = modified.is_none_or(load_graph::is_racy) || change.is_none();
    let identity = change.map_or_else(String::new, |found| {
        format!(
            " {} {}.{}",
            found.file_id,
            found.ctime_nanos / 1_000_000_000,
            found.ctime_nanos % 1_000_000_000
        )
    });
    let stamp = format!("{} {nanos}{identity}", meta.len());
    (stamp, racy)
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
    let host = Host::current();
    let key = stamp_key::environment(workspace, startup, &host).or_else(|| {
        let options = WRAPPED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(workspace)
            .cloned()
            .flatten()?
            .options;
        stamp_key::wrapped_environment(workspace, startup, &host, &options)
    })?;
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
            .map(|digest| dx_digest::to_hex(digest))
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

struct Head {
    key: String,
    quality: String,
    text: String,
}

impl Head {
    fn with(&self, table: &WatchTable, workspace: &Path, env: &ClientEnv) -> Option<String> {
        let salted;
        let table = if table.unsalted() {
            salted = table.clone().salted();
            &salted
        } else {
            table
        };
        let mut text = self.text.clone();
        let json = serde_json::to_string(table).ok()?;
        writeln!(text, "{WATCH_TABLE}{json}").ok()?;
        let tracked = digest_table::last_scan(workspace);
        text.push_str(
            &table.state_lines(workspace, tracked.as_deref(), &input_digest, &|name| {
                env.var(name)
            }),
        );
        text.push_str(&self.quality);
        Some(text)
    }

    fn serves(&self, seed: &Seed<'_>, workspace: &Path, env: &ClientEnv) -> bool {
        let Some((line, rest)) = seed
            .manifest
            .strip_prefix(self.text.as_str())
            .and_then(|rest| rest.split_once('\n'))
        else {
            return false;
        };
        let Some(table) = line
            .strip_prefix(WATCH_TABLE)
            .and_then(|json| serde_json::from_str::<WatchTable>(json).ok())
        else {
            return false;
        };
        table.opaque_repos().is_empty()
            && rest.strip_suffix(self.quality.as_str())
                == Some(
                    table
                        .state_lines(
                            workspace,
                            digest_table::last_scan(workspace).as_deref(),
                            &input_digest,
                            &|name| env.var(name),
                        )
                        .as_str(),
                )
    }
}

fn seed_table(manifest: &str) -> Option<WatchTable> {
    let json = manifest
        .lines()
        .find_map(|line| line.strip_prefix(WATCH_TABLE))?;
    serde_json::from_str(json).ok()
}

fn graph_head(argv: &[String], workspace: &Path) -> Option<Head> {
    let mut text = manifest(&without_quality_set(argv), workspace)?;
    text.push_str(WATCHED);
    let key = dx_digest::sha256_hex(text.as_bytes());
    let prefix = format!("--repo_env={QUALITY_SET_ENV}=");
    let set = argv
        .iter()
        .rev()
        .find_map(|option| option.strip_prefix(&prefix))
        .unwrap_or_default();
    Some(Head {
        key,
        quality: format!("quality {set}\n"),
        text,
    })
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

fn prune(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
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
    for (_, stale) in aged.into_iter().skip(KEEP) {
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
    use dx_testing::cli::{graph_rule, graph_stdout, strings};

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

    struct Wrapped {
        define: RefCell<Option<&'static str>>,
        fake: FakeQuery,
        probes: Cell<usize>,
        queried: RefCell<Option<&'static str>>,
    }

    impl Wrapped {
        fn new(define: &'static str) -> Self {
            Self {
                define: RefCell::new(Some(define)),
                fake: answers(),
                probes: Cell::new(0),
                queried: RefCell::new(Some(define)),
            }
        }
    }

    fn reported(argv: &[String], define: &str) -> dx_bep::ParsedOptions {
        let startup = stamp_key::startup_of(argv);
        let mut command_args = vec![define.to_owned()];
        command_args.extend(argv.iter().skip(startup.len().saturating_add(2)).cloned());
        dx_bep::ParsedOptions {
            command: command_args
                .iter()
                .take_while(|token| *token != "--")
                .filter(|token| token.starts_with('-'))
                .cloned()
                .collect(),
            command_args,
            explicit_startup: startup.to_vec(),
            ..dx_bep::ParsedOptions::default()
        }
    }

    impl QueryRunner for Wrapped {
        fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            self.fake.run_info(argv, cwd)
        }

        fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            self.fake.run_query(argv, cwd)
        }

        fn run_query_added(
            &self,
            argv: &[String],
            cwd: &Path,
        ) -> io::Result<(QueryResult, Option<String>)> {
            let added =
                (*self.queried.borrow()).map(|define| added_digest(&reported(argv, define), argv));
            Ok((self.fake.run_query(argv, cwd)?, added))
        }

        fn effective_options(&self, argv: &[String], _cwd: &Path) -> Option<dx_bep::ParsedOptions> {
            assert_eq!(argv.last().map(String::as_str), Some("set()"));
            self.probes.set(self.probes.get().saturating_add(1));
            let define = (*self.define.borrow())?;
            Some(reported(argv, define))
        }
    }

    #[test]
    fn a_wrapped_graph_is_kept_under_the_options_its_query_probe_reported() {
        let scratch = workspace();
        let root = scratch.path();
        write(root, "tools/bazel", "x\n").unwrap();
        let wrapped = Wrapped::new("--define=a=1");
        let argv = graph_argv();
        let answer = || {
            PersistentGraphQuery::new(&wrapped)
                .run_query(&argv, root)
                .unwrap()
                .stdout
        };
        assert_eq!(answer(), b"one\n");
        assert_eq!(answer(), b"one\n");
        assert_eq!(wrapped.probes.get(), 1, "one probe per process");
        let next_process = |define| {
            *wrapped.define.borrow_mut() = define;
            *wrapped.queried.borrow_mut() = define;
            drop(WRAPPED.lock().unwrap().remove(root));
        };
        next_process(Some("--define=a=2"));
        assert_eq!(answer(), b"two\n");
        next_process(Some("--define=a=1"));
        assert_eq!(answer(), b"one\n");
        next_process(None);
        assert_eq!(answer(), b"three\n");
        assert_eq!(wrapped.probes.get(), 4);
    }

    #[test]
    fn a_graph_whose_query_the_wrapper_changed_differently_from_the_probe_is_not_kept() {
        let scratch = workspace();
        let root = scratch.path();
        write(root, "tools/bazel", "x\n").unwrap();
        let wrapped = Wrapped::new("--define=a=1");
        let argv = graph_argv();
        let answer = |queried| {
            *wrapped.queried.borrow_mut() = queried;
            drop(WRAPPED.lock().unwrap().remove(root));
            let query = PersistentGraphQuery::new(&wrapped);
            let stdout = query.run_query(&argv, root).unwrap().stdout;
            (stdout, query.served_graph().is_some())
        };
        assert_eq!(answer(Some("--define=a=2")), (b"one\n".to_vec(), false));
        assert_eq!(answer(None), (b"two\n".to_vec(), false));
        assert_eq!(answer(Some("--define=a=1")), (b"three\n".to_vec(), true));
        assert_eq!(answer(Some("--define=a=2")), (b"three\n".to_vec(), true));
    }

    #[test]
    fn no_cache_is_written_once_the_wrapper_changed_a_query() {
        let scratch = workspace();
        let root = scratch.path();
        write(root, "tools/bazel", "x\n").unwrap();
        let wrapped = Wrapped::new("--define=a=1");
        let argv = graph_argv();
        let written = |queried| {
            *wrapped.queried.borrow_mut() = Some("--define=a=1");
            drop(WRAPPED.lock().unwrap().remove(root));
            drop(
                PersistentGraphQuery::new(&wrapped)
                    .run_query(&argv, root)
                    .unwrap(),
            );
            let early = GraphCache::new(root, state::TEST_SUPPORT, &strings(&["support"]));
            *wrapped.queried.borrow_mut() = queried;
            let checked = Checked {
                inner: &wrapped,
                mismatched: Cell::new(false),
            };
            drop(checked.run_query(&argv, root).unwrap());
            let late = GraphCache::new(root, state::SCOPED_SOURCE_TABLE, &strings(&["table"]));
            early.write(b"early");
            late.write(b"late");
            (early.read().is_some(), late.read().is_some())
        };
        assert_eq!(written(Some("--define=a=2")), (false, false));
        assert_eq!(written(Some("--define=a=1")), (true, true));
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

    fn main_argv() -> Vec<String> {
        let mut argv = graph_argv();
        if let Some(last) = argv.last_mut() {
            "kind('rule', //...)".clone_into(last);
        }
        argv
    }

    #[test]
    fn a_main_graph_query_may_fetch_and_is_kept_apart_from_the_full_graph() {
        let scratch = workspace();
        let root = scratch.path();
        let lines = [graph_rule("//pkg:lib", &["//pkg:a.py"], &[])];
        let fake = FakeQuery::new(vec![FakeQuery::graph(&lines), FakeQuery::graph(&lines)]);
        let argv = main_argv();
        let run = || {
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap()
        };
        let cold = run();
        let warm = run();
        assert_eq!(Some(cold.stdout.clone()), compact(&graph_stdout(&lines)));
        assert_eq!(warm.stdout, cold.stdout);
        assert_eq!(warm.code, Some(0i32));
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        let fetching: Vec<String> = argv
            .iter()
            .filter(|arg| *arg != "--repository_disable_download")
            .cloned()
            .collect();
        assert_eq!(calls[0].0, fetching, "one query with no deps() closure");
        let graphs = state::local_dir(root).join(RULE_GRAPH);
        assert_eq!(fs::read_dir(graphs.join("main")).unwrap().count(), 1);
        assert!(
            fs::read_dir(&graphs)
                .unwrap()
                .all(|entry| entry.unwrap().path().is_dir()),
            "no full graph entry is evicted or written"
        );

        write(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
        drop(run());
        assert_eq!(fake.calls().len(), 2, "a BUILD edit invalidates");
    }

    #[test]
    fn a_kept_full_graph_answers_the_main_graph_query() {
        let scratch = workspace();
        let root = scratch.path();
        let lines = [graph_rule("//pkg:lib", &["//pkg:a.py"], &[])];
        let fake = FakeQuery::new(vec![FakeQuery::graph(&lines)]);
        let full = PersistentGraphQuery::new(&fake)
            .run_query(&graph_argv(), root)
            .unwrap();
        let main = PersistentGraphQuery::new(&fake)
            .run_query(&main_argv(), root)
            .unwrap();
        assert_eq!(fake.calls().len(), 1);
        assert_eq!(main.stdout, full.stdout);
    }

    #[test]
    fn the_kept_graph_names_the_external_repos_it_reads_until_it_goes_stale() {
        let scratch = workspace();
        let root = scratch.path();
        let lines = [
            graph_rule("//pkg:lib", &["//pkg:a.py", "@@+gen+stamp//:out"], &[]),
            graph_rule("@@+gen+stamp//:out", &[], &[]),
        ];
        let fake = FakeQuery::new(vec![FakeQuery::graph(&lines)]);
        let cache = PersistentGraphQuery::new(&fake);
        assert_eq!(cache.kept_graph_repos(&graph_argv(), root), None);
        drop(cache.run_query(&graph_argv(), root).unwrap());
        assert_eq!(
            cache.kept_graph_repos(&graph_argv(), root),
            Some(BTreeSet::from(["@@+gen+stamp".to_owned()]))
        );
        write(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
        assert_eq!(cache.kept_graph_repos(&graph_argv(), root), None);
    }

    #[test]
    fn a_kept_graph_is_checked_once_per_head() {
        struct Counted<'fake> {
            envs: Cell<usize>,
            fake: &'fake FakeQuery,
        }
        impl QueryRunner for Counted<'_> {
            fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
                self.fake.run_info(argv, cwd)
            }

            fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
                self.fake.run_query(argv, cwd)
            }

            fn client_env(&self) -> ClientEnv {
                self.envs.set(self.envs.get().saturating_add(1));
                ClientEnv::host()
            }
        }
        let scratch = workspace();
        let root = scratch.path();
        let lines = [
            graph_rule("//pkg:lib", &["//pkg:a.py", "@@+gen+stamp//:out"], &[]),
            graph_rule("@@+gen+stamp//:out", &[], &[]),
        ];
        let fake = FakeQuery::new(vec![FakeQuery::graph(&lines)]);
        let counted = Counted {
            envs: Cell::new(0),
            fake: &fake,
        };
        let cache = PersistentGraphQuery::new(&counted);
        drop(cache.run_query(&graph_argv(), root).unwrap());
        let before = counted.envs.get();
        for _ in 0..3 {
            assert!(cache.kept_graph_repos(&graph_argv(), root).is_some());
        }
        assert_eq!(counted.envs.get(), before.saturating_add(1));
        write(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
        assert_eq!(cache.kept_graph_repos(&graph_argv(), root), None);
    }

    #[test]
    fn a_graph_kept_under_other_flags_names_no_repos() {
        let scratch = workspace();
        let root = scratch.path();
        let lines = [
            graph_rule("//pkg:lib", &["//pkg:a.py", "@@+gen+stamp//:out"], &[]),
            graph_rule("@@+gen+stamp//:out", &[], &[]),
        ];
        let fake = FakeQuery::new(vec![FakeQuery::graph(&lines)]);
        let cache = PersistentGraphQuery::new(&fake);
        drop(cache.run_query(&graph_argv(), root).unwrap());
        let mut flagged = graph_argv();
        flagged.push("--repo_env=CC=clang".to_owned());
        assert_eq!(cache.kept_graph_repos(&flagged, root), None);
        assert!(cache.kept_graph_repos(&graph_argv(), root).is_some());
    }

    #[test]
    fn a_partial_main_graph_is_not_kept() {
        let scratch = workspace();
        let root = scratch.path();
        let partial = || QueryResult {
            code: Some(KEEP_GOING_PARTIAL),
            stdout: graph_stdout(&[graph_rule("//pkg:lib", &["//pkg:a.py"], &[])]).into_bytes(),
            stderr: b"ERROR: package contains errors: other: no network\n".to_vec(),
        };
        let fake = FakeQuery::new(vec![partial(), partial()]);
        let argv = main_argv();
        for _ in 0..2 {
            let got = PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap();
            assert_eq!(got, partial(), "the query's own answer is returned");
        }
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
    fn a_content_edit_of_a_file_an_external_repo_reads_invalidates() {
        let scratch = workspace();
        let root = scratch.path();
        write(root, "VERSION", "1\n").unwrap();
        let output_base = dx_test_scratch::tempdir("dx-graph-cache-watched-");
        write(
            output_base.path(),
            "external/@+stamp+stamp.marker",
            "abc\nFILE:@@//VERSION 0123\n",
        )
        .unwrap();
        let fake = answers().with_info(FakeQuery::ok(&format!(
            "{}\n",
            output_base.path().display()
        )));
        let argv = graph_argv();
        let run = || {
            PersistentGraphQuery::new(&fake)
                .run_query(&argv, root)
                .unwrap()
                .stdout
        };
        assert_eq!(run(), b"one\n");
        write(root, "pkg/a.py", "x = 2\n").unwrap();
        assert_eq!(run(), b"one\n");
        write(root, "VERSION", "2\n").unwrap();
        assert_eq!(run(), b"two\n");
        assert_eq!(fake.calls().len(), 2);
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
