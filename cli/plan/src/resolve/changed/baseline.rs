use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::SystemTime;

use alloc::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::repo_digest::{RepoDigests, changed_repos, repo_digests};
use super::scope::{is_build_input, is_starlark_module};
use super::seed_repos::owner;
use super::types::{ROOT_LOCK, ROOT_MODULE};
use super::unverified::Unverified;
use super::workspace_inputs::ModuleInputCache;
use crate::resolve::WatchTable;
use crate::resolve::client_env::{ClientEnv, EnvSeen};
use crate::resolve::module_inputs::registered_repo;
use crate::resolve::rule_graph::mapping_command;
use crate::resolve::wrapper_probe::POISON;
use crate::resolve::{QueryRunner, RuleDigests};
use dx_tree_digest::digest_table::{self, Diff, StatCache, Table};
use dx_tree_digest::stamp_key::{self, Host};

const MAGIC: [u8; 4] = *b"DXBL";
const VERSION: u8 = 6;
const REGISTRATIONS: [&str; 2] = ["register_toolchains", "register_execution_platforms"];
const MODULE_HEAD: &str = "module_head";
const BAZEL_VERSION: &str = ".bazelversion";
const COVERAGE: &str = "coverage";
const JVM_SIZES: [&str; 4] = ["-Xmn", "-Xms", "-Xmx", "-Xss"];
const JVM_SIZE_UNITS: [char; 6] = ['G', 'K', 'M', 'g', 'k', 'm'];
const JVM_RATIOS: [&str; 5] = [
    "-XX:InitialRAMPercentage=",
    "-XX:MaxHeapFreeRatio=",
    "-XX:MaxRAMPercentage=",
    "-XX:MinHeapFreeRatio=",
    "-XX:TrimNativeHeapInterval=",
];
const JVM_SWITCHES: [&str; 6] = [
    "-XX:+UseCompactObjectHeaders",
    "-XX:+UseG1GC",
    "-XX:+UseParallelGC",
    "-XX:+UseSerialGC",
    "-XX:+UseZGC",
    "-XX:-UseCompactObjectHeaders",
];
const NEUTRAL_FLAGS: [&str; 59] = [
    "announce_rc",
    "bes_backend",
    "bes_instance_name",
    "bes_results_url",
    "bes_timeout",
    "bes_upload_mode",
    "build_event_binary_file",
    "build_event_json_file",
    "build_event_text_file",
    "build_metadata",
    "color",
    "credential_helper",
    "credential_helper_cache_duration",
    "credential_helper_timeout",
    "curses",
    "disk_cache",
    "execution_log_binary_file",
    "execution_log_compact_file",
    "execution_log_json_file",
    "experimental_action_cache_gc_max_age",
    "experimental_disk_cache_gc_idle_delay",
    "experimental_disk_cache_gc_max_age",
    "experimental_disk_cache_gc_max_size",
    "experimental_profile_include_primary_output",
    "experimental_profile_include_target_label",
    "experimental_repository_cache_gc_idle_delay",
    "experimental_repository_cache_gc_max_age",
    "experimental_repository_cache_gc_max_size",
    "experimental_total_worker_memory_limit_mb",
    "generate_json_trace_profile",
    "google_credentials",
    "google_default_credentials",
    "jobs",
    "keep_going",
    "local_resources",
    "profile",
    "remote_cache",
    "remote_cache_compression",
    "remote_max_connections",
    "remote_retries",
    "remote_timeout",
    "remote_upload_local_results",
    "repo_contents_cache",
    "repo_contents_cache_gc_idle_delay",
    "repo_contents_cache_gc_keep_recent",
    "repo_contents_cache_gc_max_age",
    "repo_contents_cache_gc_max_size",
    "repo_contents_cache_gc_min_free_space",
    "repository_cache",
    "show_progress",
    "show_progress_rate_limit",
    "show_timestamps",
    "slim_profile",
    "tls_certificate",
    "tls_client_certificate",
    "tls_client_key",
    "ui_actions_shown",
    "ui_event_filters",
    "verbose_failures",
];

pub trait BaselineStore {
    fn load(&self, key: &str) -> Result<Option<Vec<u8>>, dx_error::DxError>;
    fn save(&self, key: &str, blob: &[u8]) -> Result<(), dx_error::DxError>;
}

#[derive(Debug, Clone)]
pub struct LocalBaselineStore {
    dir: PathBuf,
}

impl LocalBaselineStore {
    #[inline]
    #[must_use]
    pub fn new(workspace: &Path) -> Self {
        Self {
            dir: dx_path::state::affected_baseline_dir(workspace),
        }
    }
}

impl BaselineStore for LocalBaselineStore {
    #[inline]
    fn load(&self, key: &str) -> Result<Option<Vec<u8>>, dx_error::DxError> {
        let path = self.dir.join(key);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(dx_error::DxError::from_io(
                format!("cannot read {}: {error}", path.display()),
                &error,
            )),
        }
    }

    #[inline]
    fn save(&self, key: &str, blob: &[u8]) -> Result<(), dx_error::DxError> {
        let path = self.dir.join(key);
        fs::create_dir_all(&self.dir)
            .and_then(|()| dx_atomic_fs::write_atomic(&path, blob))
            .map_err(|error| {
                dx_error::DxError::from_io(
                    format!("cannot write {}: {error}", path.display()),
                    &error,
                )
            })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environ: Option<EnvSeen>,
    pub mapping: BTreeMap<String, String>,
    pub registrations: Vec<String>,
    pub repos: RepoDigests,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RcState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<String>,
    pub files: BTreeMap<String, String>,
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RcScope<'scope> {
    pub bazel_options: &'scope [String],
    pub coverage: bool,
}

impl<'scope> RcScope<'scope> {
    #[inline]
    #[must_use]
    pub const fn new(bazel_options: &'scope [String], coverage: bool) -> Self {
        Self {
            bazel_options,
            coverage,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Extras {
    builds: BTreeMap<String, String>,
    config: String,
    module: ModuleState,
    outside: BTreeMap<String, String>,
    rc: RcState,
    rules: Option<RuleDigests>,
    unverified: Unverified,
}

#[derive(Debug, Serialize)]
struct BorrowedExtras<'a> {
    builds: &'a BTreeMap<String, String>,
    config: &'a str,
    #[serde(skip)]
    fetched: Option<&'a WatchTable>,
    module: &'a ModuleState,
    outside: &'a BTreeMap<String, String>,
    rc: &'a RcState,
    rules: Option<&'a RuleDigests>,
    unverified: &'a Unverified,
}

impl BorrowedExtras<'_> {
    fn encode(&self, table: &Table) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.push(VERSION);
        for section in [
            table.encode(),
            serde_json::to_vec(&self.fetched).unwrap_or_default(),
        ] {
            out.extend_from_slice(&(section.len() as u64).to_le_bytes());
            out.extend_from_slice(&section);
        }
        out.extend_from_slice(&serde_json::to_vec(self).unwrap_or_default());
        out
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Baseline {
    pub builds: BTreeMap<String, String>,
    pub config: String,
    pub fetched: Option<WatchTable>,
    pub module: ModuleState,
    pub outside: BTreeMap<String, String>,
    pub rc: RcState,
    pub rules: Option<RuleDigests>,
    pub table: Table,
    pub unverified: Unverified,
}

impl Baseline {
    #[inline]
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        BorrowedExtras {
            builds: &self.builds,
            config: &self.config,
            fetched: self.fetched.as_ref(),
            module: &self.module,
            outside: &self.outside,
            rc: &self.rc,
            rules: self.rules.as_ref(),
            unverified: &self.unverified,
        }
        .encode(&self.table)
    }

    #[inline]
    pub fn decode(bytes: &[u8]) -> Result<Self, dx_error::DxError> {
        let malformed = || {
            dx_error::DxError::infra(format!(
                "the stored baseline is not version {VERSION} or is truncated"
            ))
        };
        let rest = bytes
            .strip_prefix(&MAGIC)
            .and_then(|tail| tail.strip_prefix(&[VERSION]))
            .ok_or_else(malformed)?;
        let (table, rest) = section(rest).ok_or_else(malformed)?;
        let (fetched, extras) = section(rest).ok_or_else(malformed)?;
        let (table, fetched, extras) = thread::scope(|scope| {
            let table = scope.spawn(|| Table::decode(table).ok());
            let fetched =
                scope.spawn(|| serde_json::from_slice::<Option<WatchTable>>(fetched).ok());
            let extras = serde_json::from_slice::<Extras>(extras).ok();
            (
                table.join().ok().flatten(),
                fetched.join().ok().flatten(),
                extras,
            )
        });
        let (table, fetched, extras) = table
            .zip(fetched)
            .zip(extras)
            .map(|((table, fetched), extras)| (table, fetched, extras))
            .ok_or_else(malformed)?;
        Ok(Self {
            builds: extras.builds,
            config: extras.config,
            fetched,
            module: extras.module,
            outside: extras.outside,
            rc: extras.rc,
            rules: extras.rules,
            table,
            unverified: extras.unverified,
        })
    }
}

fn section(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (len, rest) = bytes.split_first_chunk::<8>()?;
    rest.split_at_checked(usize::try_from(u64::from_le_bytes(*len)).ok()?)
}

#[inline]
#[must_use]
pub fn baseline_id(blob: &[u8]) -> String {
    dx_digest::Digest::blake3(blob)
        .to_hex()
        .chars()
        .take(12)
        .collect()
}

#[inline]
#[must_use]
pub fn baseline_key(parts: &[&str]) -> String {
    let mut fields = dx_digest::Fields::new();
    fields.field(&[VERSION]);
    for part in parts {
        fields.field(part.as_bytes());
    }
    dx_digest::to_hex(&fields.blake3())
}

#[inline]
pub fn head_state(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    previous: Option<&Baseline>,
    module_inputs: &ModuleInputCache,
    rc_scope: RcScope<'_>,
    env: &ClientEnv,
) -> Result<Baseline, dx_error::DxError> {
    let table = digest_table::scan(workspace)
        .map_err(|error| dx_error::DxError::infra(format!("cannot digest the tree: {error}")))?;
    let reusable = |base: &Baseline| {
        base.module
            .environ
            .as_ref()
            .is_some_and(|seen| seen.matches(env))
            && !reaches_module(
                &digest_table::diff(&base.table, &table),
                base,
                module_inputs,
            )
    };
    let module = if let Some(base) = previous.filter(|base| reusable(base)) {
        base.module.clone()
    } else {
        let last = ModuleHead::new(workspace, startup_options, Host::current());
        let known = last.load();
        if let Some(known) = known.as_ref().filter(|known| reusable(known)) {
            known.module.clone()
        } else {
            let salt = previous
                .or(known.as_ref())
                .and_then(|base| base.module.environ.as_ref())
                .map(EnvSeen::salt);
            let module = ModuleState {
                environ: Some(env.seen(salt)),
                ..module_state(workspace, runner, startup_options)?
            };
            last.save(&module, &table);
            module
        }
    };
    let rc = rc_state(workspace, startup_options, rc_scope);
    Ok(Baseline {
        builds: build_files(workspace, &table, previous),
        config: config_digest(workspace, &rc)?,
        fetched: None,
        module,
        outside: outside_digests(workspace),
        rc,
        rules: None,
        table,
        unverified: Unverified::new(),
    })
}

pub(super) struct ModuleHead {
    pub(super) key: Option<String>,
    path: PathBuf,
}

impl ModuleHead {
    pub(super) fn new(workspace: &Path, startup_options: &[String], host: Host) -> Self {
        let host = host.without_executable();
        let argv = dx_process::settingless_argv(dx_process::SettinglessVerb::Mod, startup_options);
        let version = fs::read(workspace.join(BAZEL_VERSION)).map_or_else(
            |_| "absent".to_owned(),
            |bytes| dx_digest::sha256_hex(&bytes),
        );
        let key = stamp_key::environment(workspace, startup_options, &host).map(|environment| {
            dx_digest::sha256_hex(
                format!("{VERSION}\0{environment}\0{version}\0{}", argv.join("\0")).as_bytes(),
            )
        });
        Self {
            key,
            path: dx_path::state::affected_baseline_dir(workspace).join(MODULE_HEAD),
        }
    }

    fn load(&self) -> Option<Baseline> {
        let bytes = fs::read(&self.path).ok()?;
        let body = bytes
            .strip_prefix(self.key.as_deref()?.as_bytes())?
            .strip_prefix(b"\n")?;
        Baseline::decode(body).ok()
    }

    fn save(&self, module: &ModuleState, table: &Table) {
        let Some(key) = self.key.as_deref() else {
            return;
        };
        let mut content = format!("{key}\n").into_bytes();
        let head = BorrowedExtras {
            builds: &BTreeMap::new(),
            config: "",
            fetched: None,
            module,
            outside: &BTreeMap::new(),
            rc: &RcState::default(),
            rules: None,
            unverified: &Unverified::new(),
        };
        content.extend_from_slice(&head.encode(table));
        let saved = self
            .path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| dx_atomic_fs::write_atomic(&self.path, &content));
        drop(saved);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparison {
    pub changes: Vec<dx_adopt::GitChange>,
    pub full_run: Vec<String>,
    pub repos: BTreeSet<String>,
    pub settled_rc: BTreeSet<String>,
}

#[inline]
#[must_use]
pub fn compare(
    base: &Baseline,
    head: &Baseline,
    workspace: &Path,
    module_inputs: &ModuleInputCache,
    env: &ClientEnv,
) -> Comparison {
    let diff = digest_table::diff(&base.table, &head.table);
    let mut full_run = Vec::new();
    let rc_same = head.rc.model.is_some()
        && base.rc.model == head.rc.model
        && (head.rc.coverage.is_none() || base.rc.coverage == head.rc.coverage);
    let config_changed = format!("{} config changed", dx_path::state::DX_DIR);
    if base.config != head.config {
        full_run.push(config_changed.clone());
    }
    full_run.extend(options_changed(&base.rc, &head.rc));
    let mut changes = changes_of(&diff);
    for path in base.rc.files.keys().chain(head.rc.files.keys()) {
        let (before, after) = (base.rc.files.get(path), head.rc.files.get(path));
        if before == after || !is_config_file(path) {
            continue;
        }
        if !rc_same {
            full_run.push(config_changed.clone());
            continue;
        }
        let kind = match (before, after) {
            (None, _) => dx_adopt::ChangeKind::Added,
            (_, None) => dx_adopt::ChangeKind::Deleted,
            _ => dx_adopt::ChangeKind::Modified,
        };
        changes.push(dx_adopt::GitChange {
            from: None,
            kind,
            path: path.clone(),
        });
    }
    changes.sort_by(|left, right| left.path.cmp(&right.path));
    let settled_rc = if rc_same {
        base.rc
            .files
            .keys()
            .chain(head.rc.files.keys())
            .cloned()
            .collect()
    } else {
        BTreeSet::new()
    };
    for (path, digest) in &head.outside {
        if base.outside.get(path) != Some(digest) {
            full_run.push(format!("local_path_override {path}"));
        }
    }
    if base.module.registrations != head.module.registrations {
        full_run.push("toolchain registration changed".to_owned());
    }
    let mut repos = changed_repos(&base.module.repos, &head.module.repos);
    for (name, canonical) in &head.module.mapping {
        if base.module.mapping.get(name) != Some(canonical) {
            repos.extend([canonical.clone()]);
            repos.extend(base.module.mapping.get(name).cloned());
        }
    }
    repos.extend(repos_loading(&diff, head, workspace, &mut full_run));
    if let Some(table) = &base.fetched {
        repos.extend(table.env_changed(&|name| env.var(name)));
    }
    let head_repos = head.module.repos.map();
    for removed in base
        .module
        .repos
        .map()
        .keys()
        .filter(|repo| !head_repos.contains_key(*repo))
    {
        match hub_prefix(removed) {
            Some(prefix) => repos.extend(
                head_repos
                    .keys()
                    .filter(|repo| repo.starts_with(prefix))
                    .cloned(),
            ),
            None => full_run.push(format!("removed external repo @@{removed}")),
        }
    }
    repos.retain(|repo| head_repos.contains_key(repo));
    let platform_repos: BTreeSet<&String> = head
        .module
        .registrations
        .iter()
        .filter(|call| call.starts_with("register_execution_platforms"))
        .flat_map(|pattern| registered_names(pattern))
        .filter_map(|name| head.module.mapping.get(name))
        .filter_map(|registered| repos.iter().find(|repo| same_family(repo, registered)))
        .collect();
    full_run.extend(
        platform_repos
            .into_iter()
            .map(|repo| format!("changed execution platform repo @@{repo}")),
    );
    if repos.is_empty() {
        let inputs = module_inputs.current();
        full_run.extend(
            diff.paths()
                .into_iter()
                .filter(|path| !is_module_file(path))
                .filter(|path| inputs.contains(path))
                .map(|path| format!("{path} changed, but no external repo did")),
        );
    }
    full_run.sort();
    full_run.dedup();
    Comparison {
        changes,
        full_run,
        repos,
        settled_rc,
    }
}

fn repos_loading(
    diff: &Diff,
    head: &Baseline,
    workspace: &Path,
    full_run: &mut Vec<String>,
) -> Vec<String> {
    let rules = head.module.repos.rules();
    let changed: Vec<String> = diff
        .paths()
        .into_iter()
        .filter(|path| is_starlark_module(path))
        .map(str::to_owned)
        .collect();
    if changed.is_empty() || rules.is_empty() {
        return Vec::new();
    }
    let files: Vec<String> = rules
        .values()
        .cloned()
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect();
    match dx_adopt::roots_loading(workspace, &files, &changed) {
        Ok(loading) => rules
            .iter()
            .filter(|entry| loading.contains(entry.1))
            .map(|entry| entry.0.clone())
            .collect(),
        Err(error) => {
            full_run.push(format!("cannot read load graph: {}", error.message()));
            Vec::new()
        }
    }
}

fn build_files(
    workspace: &Path,
    table: &Table,
    previous: Option<&Baseline>,
) -> BTreeMap<String, String> {
    table
        .iter()
        .filter(|(path, _)| is_build_input(path))
        .filter_map(|(path, entry)| {
            let kept = previous
                .filter(|base| base.table.get(path) == Some(entry))
                .and_then(|base| base.builds.get(path).cloned());
            let text = kept.or_else(|| fs::read_to_string(workspace.join(path)).ok())?;
            Some((path.to_owned(), text))
        })
        .collect()
}

fn changes_of(diff: &Diff) -> Vec<dx_adopt::GitChange> {
    let change = |path: &String, kind| dx_adopt::GitChange {
        from: None,
        kind,
        path: path.clone(),
    };
    let mut changes: Vec<dx_adopt::GitChange> = diff
        .added
        .iter()
        .map(|path| change(path, dx_adopt::ChangeKind::Added))
        .chain(
            diff.removed
                .iter()
                .map(|path| change(path, dx_adopt::ChangeKind::Deleted)),
        )
        .chain(
            diff.modified
                .iter()
                .map(|path| change(path, dx_adopt::ChangeKind::Modified)),
        )
        .collect();
    changes.sort_by(|left, right| left.path.cmp(&right.path));
    changes
}

fn hub_prefix(repo: &str) -> Option<&str> {
    let (prefix, name) = repo.rsplit_once('+')?;
    if prefix.contains('+') && !name.is_empty() {
        repo.get(..=prefix.len())
    } else {
        None
    }
}

fn same_family(repo: &str, registered: &str) -> bool {
    let registered = owner(registered);
    if registered.0.is_empty() {
        owner(repo) == registered
    } else {
        owner(repo).0 == registered.0
    }
}

fn registered_names(pattern: &str) -> impl Iterator<Item = &str> {
    pattern.split(['"', '\'']).filter_map(registered_repo)
}

fn is_module_file(path: &str) -> bool {
    path == ROOT_MODULE || path == ROOT_LOCK || path.ends_with(".MODULE.bazel")
}

fn reaches_module(diff: &Diff, base: &Baseline, module_inputs: &ModuleInputCache) -> bool {
    let paths = diff.paths();
    if paths.is_empty() {
        return false;
    }
    let inputs = module_inputs.current();
    paths.into_iter().any(|path| {
        is_module_file(path)
            || Path::new(path).extension().is_some_and(|ext| ext == "bzl")
            || base.module.repos.files().contains(path)
            || inputs.contains(path)
    })
}

fn module_state(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<ModuleState, dx_error::DxError> {
    let repos = repo_digests(workspace, runner, startup_options)?;
    Ok(ModuleState {
        environ: None,
        mapping: main_mapping(
            workspace,
            runner,
            startup_options,
            repos.map().keys().map(String::as_str),
        )?,
        registrations: registrations(workspace)?,
        repos,
    })
}

pub(super) fn main_mapping<'repo>(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    repos: impl IntoIterator<Item = &'repo str>,
) -> Result<BTreeMap<String, String>, dx_error::DxError> {
    let mut argv = dx_process::settingless_argv(dx_process::SettinglessVerb::Mod, startup_options);
    argv.extend(mapping_command(repos));
    let result = runner.run_query(&argv, workspace).map_err(|error| {
        dx_error::DxError::infra(format!("bazel mod dump_repo_mapping: {error}"))
    })?;
    if result.code != Some(0i32) {
        return Err(dx_error::DxError::infra(format!(
            "bazel mod dump_repo_mapping exited with {}: {}",
            result
                .code
                .map_or_else(|| "a signal".to_owned(), |code| code.to_string()),
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    let main = result
        .stdout
        .split(|byte| *byte == b'\n')
        .next()
        .unwrap_or_default();
    let mapping: Value = serde_json::from_slice(main).map_err(|error| {
        dx_error::DxError::infra(format!("bazel mod dump_repo_mapping output: {error}"))
    })?;
    Ok(mapping
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, canonical)| Some((name.clone(), canonical.as_str()?.to_owned())))
        .collect())
}

fn registrations(workspace: &Path) -> Result<Vec<String>, dx_error::DxError> {
    let read = |rel: &str| {
        fs::read_to_string(workspace.join(rel)).map_err(|error| format!("{rel}: {error}"))
    };
    let text = match read(ROOT_MODULE) {
        Ok(text) => text,
        Err(_) if !workspace.join(ROOT_MODULE).exists() => return Ok(Vec::new()),
        Err(error) => return Err(dx_error::DxError::infra(format!("cannot read {error}"))),
    };
    let read_include = |label: &str| read(&dx_module_bazel::label_path(label)?);
    let files = dx_module_bazel::load_with_includes(&text, &read_include)
        .map_err(|error| dx_error::DxError::infra(format!("cannot read {ROOT_MODULE}: {error}")))?;
    let mut found: Vec<String> = files
        .iter()
        .flat_map(|file| {
            file.calls()
                .iter()
                .filter(|call| REGISTRATIONS.contains(&call.name.as_str()))
                .map(|call| {
                    file.source()
                        .get(call.span.clone())
                        .unwrap_or_default()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
        })
        .collect();
    found.sort();
    Ok(found)
}

fn is_config_file(path: &str) -> bool {
    let inside = |dir: &str| {
        path.strip_prefix(dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    inside(dx_path::state::DX_DIR) && !inside(dx_path::state::LOCAL_DIR)
}

fn rc_state(workspace: &Path, startup_options: &[String], scope: RcScope<'_>) -> RcState {
    let env_get = |name: &str| std::env::var(name).ok();
    let read_bytes = |path: &Path| fs::read(path);
    let found = dx_process::rc::model::workspace_model(
        &env_get,
        workspace,
        &read_bytes,
        &dx_process::rc::read_file,
        startup_options,
        dx_process::rc::model::Scope::new(scope.bazel_options, &changes_no_result),
    );
    let files = found
        .files
        .iter()
        .filter_map(|(path, bytes)| {
            let relative = path.strip_prefix(workspace).ok()?;
            Some((
                dx_path::posix(relative),
                dx_digest::Digest::blake3(bytes).to_hex(),
            ))
        })
        .collect();
    let digest = |coverage: bool| {
        found.sections.as_ref().map(|sections| {
            let mut fields = dx_digest::Fields::new();
            for (command, entries) in sections
                .iter()
                .filter(|(header, _)| configures_coverage(header) == coverage)
            {
                fields.field(command.as_bytes());
                fields.field(&(entries.len() as u64).to_le_bytes());
                for entry in entries {
                    fields.field(entry.as_bytes());
                }
            }
            dx_digest::to_hex(&fields.blake3())
        })
    };
    RcState {
        coverage: digest(true).filter(|_| scope.coverage),
        files,
        model: digest(false),
        options: BTreeMap::new(),
    }
}

fn configures_coverage(header: &str) -> bool {
    header
        .rsplit(' ')
        .next()
        .and_then(|section| section.split(':').next())
        == Some(COVERAGE)
}

fn changes_no_result(command: &str, token: &str) -> bool {
    let Some(flag) = token.strip_prefix("--") else {
        return false;
    };
    if command == "startup" {
        return flag
            .strip_prefix("host_jvm_args=")
            .is_some_and(tunes_the_jvm_heap);
    }
    let name = flag.split_once('=').map_or(flag, |(name, _)| name);
    let bare = name.strip_prefix("no").unwrap_or(name);
    NEUTRAL_FLAGS.contains(&name) || NEUTRAL_FLAGS.contains(&bare)
}

fn tunes_the_jvm_heap(argument: &str) -> bool {
    let sized = JVM_SIZES.iter().any(|prefix| {
        argument.strip_prefix(prefix).is_some_and(|size| {
            let digits = size.strip_suffix(JVM_SIZE_UNITS).unwrap_or(size);
            !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
        })
    });
    let ratio = JVM_RATIOS.iter().any(|prefix| {
        argument.strip_prefix(prefix).is_some_and(|value| {
            !value.is_empty()
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'.')
        })
    });
    sized || ratio || JVM_SWITCHES.contains(&argument)
}

fn options_changed(base: &RcState, head: &RcState) -> Option<String> {
    if head.options.values().any(|digest| digest == POISON) {
        return Some("dx could not read the options a Bazel wrapper passes".to_owned());
    }
    let changed = if head.options.is_empty() {
        !base.options.is_empty()
    } else {
        head.options
            .iter()
            .any(|(verb, digest)| base.options.get(verb) != Some(digest))
    };
    changed.then(|| "a Bazel wrapper or the options it passes changed".to_owned())
}

fn config_digest(workspace: &Path, rc: &RcState) -> Result<String, dx_error::DxError> {
    let root = dx_path::state::dx_dir(workspace);
    let local = dx_path::state::local_dir(workspace);
    let mut fields = dx_digest::Fields::new();
    let mut pending = vec![root.clone()];
    let mut files = Vec::new();
    while let Some(dir) = pending.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(dx_error::DxError::from_io(
                    format!("cannot read {}: {error}", dir.display()),
                    &error,
                ));
            }
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let relative = path.strip_prefix(workspace).map(dx_path::posix);
            if path == local || relative.is_ok_and(|known| rc.files.contains_key(&known)) {
                continue;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    for path in files {
        let bytes = fs::read(&path).map_err(|error| {
            dx_error::DxError::from_io(format!("cannot read {}: {error}", path.display()), &error)
        })?;
        fields.field(dx_path::posix(path.strip_prefix(&root).unwrap_or(&path)).as_bytes());
        fields.field(&dx_digest::blake3(&bytes));
    }
    Ok(dx_digest::to_hex(&fields.blake3()))
}

fn outside_digests(workspace: &Path) -> BTreeMap<String, String> {
    let text = fs::read_to_string(workspace.join(ROOT_MODULE)).unwrap_or_default();
    dx_adopt::local_path_overrides(&text)
        .into_iter()
        .map(|path| path.replace('\\', "/"))
        .filter(|path| Path::new(path).is_absolute() || path.split('/').any(|part| part == ".."))
        .map(|path| {
            let digest = digest_table::scan_with(
                &workspace.join(&path),
                &mut StatCache::default(),
                SystemTime::now(),
            )
            .map_or_else(
                |error| format!("unreadable: {error}"),
                |(table, _stats)| dx_digest::Digest::blake3(&table.encode()).to_hex(),
            );
            (path, digest)
        })
        .collect()
}
