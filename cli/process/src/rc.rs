/// Sections.
#[path = "rc_sections.rs"]
pub mod sections;

use alloc::collections::BTreeSet;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU64, Ordering};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError, RwLock};

use crate::{WORKFLOW_STARTUP_OPTS, is_ci_value, slot_pool};

use core::mem;
use dx_error::stdio;
use std::env;
use std::fs;
use std::io::Error;
use std::io::ErrorKind;
use std::process;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

pub(crate) const MAX_IMPORT_DEPTH: usize = 16;

/// Preset local resources.
pub const PRESET_LOCAL_RESOURCES: [&str; 2] = ["cpu=HOST_CPUS*.75", "memory=HOST_RAM*.25"];

/// Disk cache gc max size.
pub const DISK_CACHE_GC_MAX_SIZE: &str = "20G";

/// Disk cache gc max age.
pub const DISK_CACHE_GC_MAX_AGE: &str = "14d";

/// Contents cache gc max age.
pub const CONTENTS_CACHE_GC_MAX_AGE: &str = "14d";

const CONTENTS_MAX_AGE_FLAG: &str = "--repo_contents_cache_gc_max_age";
const GC_MAX_SIZE_FLAG: &str = "--experimental_disk_cache_gc_max_size";
const GC_MAX_AGE_FLAG: &str = "--experimental_disk_cache_gc_max_age";
const UPLOAD_FLAG: &str = "--remote_upload_local_results";
const GC_IDLE_DELAY_FLAG: &str = "--experimental_disk_cache_gc_idle_delay";
const SANDBOX_BASE_FLAGS: [&str; 2] = ["--sandbox_base", "--experimental_sandbox_base"];
const SHM_DIR: &str = "/dev/shm";
const SHM_MIN_FREE_BYTES: u64 = 8 << 30u32;
const SHM_SANDBOX_MB: u64 = 2 << 10u32;
const MIN_ACTION_MB: u64 = 1 << 10u32;
const WORKER_LIMIT_FLAG: &str = "--experimental_total_worker_memory_limit_mb";
const PRESET_WORKER_LIMIT_MB: &str = "4096";
const PROFILE_FLAG: &str = "--profile";
const EXECUTION_LOG_FLAG: &str = "--execution_log_compact_file";
const EXECUTION_LOG_FLAGS: [&str; 3] = [
    EXECUTION_LOG_FLAG,
    "--execution_log_json_file",
    "--execution_log_binary_file",
];

const PROFILE_DIR_ENV: &str = "DX_PROFILE_DIR";

static PROFILE_COUNTER: AtomicU64 = AtomicU64::new(0);

const BAZEL_GC_IDLE_DELAY_SECS: u64 = 300;

const RESOURCE_VERBS: [&str; 4] = ["build", "test", "coverage", "run"];

static HERMETIC: BazelRcPolicy = BazelRcPolicy {
    bazel_disk_cache: None,
    gc: CacheGc {
        contents: false,
        disk: false,
    },
    disk_cache: None,
    gc_idle_delay_secs: None,
    local_cpu: VerbMask::ALL,
    local_memory: VerbMask::ALL,
    profile_dir: None,
    rc_color: BazelRcColor::NONE,
    rc_lines: Vec::new(),
    read_user_rc: false,
    remote_cache_read_only: false,
    sandbox_base: None,
    slot_heap_args: Vec::new(),
    slot_idle_secs: None,
    slot_worker_mb: None,
};

static CURRENT: OnceLock<BazelRcPolicy> = OnceLock::new();

static SHARE: RwLock<Option<ShareSource>> = RwLock::new(None);

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

const JVM_OPTION_ENV: [&str; 3] = ["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS"];
/// JVM options dx sets on a slot server. A user value for any option in a group drops the whole group.
const USER_HEAP_OPTIONS: [&[&str]; 3] = [
    &["-Xmx"],
    &["-XX:MinHeapFreeRatio=", "-XX:MaxHeapFreeRatio="],
    &["-XX:G1PeriodicGCInterval="],
];

/// Verb mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerbMask(u8);

impl VerbMask {
    /// All.
    pub const ALL: Self = Self(0b1111);
    /// None.
    pub const NONE: Self = Self(0);

    /// Contains.
    #[must_use]
    #[inline]
    pub fn contains(self, verb: &str) -> bool {
        RESOURCE_VERBS
            .iter()
            .position(|known| *known == verb)
            .is_some_and(|bit| self.0 & (1 << bit) != 0)
    }

    fn where_rc_leaves_free(lines: &[sections::Line], resource: &str) -> Self {
        RESOURCE_VERBS
            .iter()
            .filter(|verb| {
                let options = sections::effective_options(lines, verb, &[]);
                !rc_resource_in_effect(&options, resource)
            })
            .fold(Self::NONE, |mask, verb| mask.with(verb))
    }

    fn where_rc_sets(lines: &[sections::Line], flag: &str) -> Self {
        RESOURCE_VERBS
            .iter()
            .filter(|verb| {
                sections::effective_options(lines, verb, &[])
                    .iter()
                    .any(|option| sets_flag(option, flag))
            })
            .fold(Self::NONE, |mask, verb| mask.with(verb))
    }

    /// With.
    #[must_use]
    #[inline]
    pub fn with(self, verb: &str) -> Self {
        RESOURCE_VERBS
            .iter()
            .position(|known| *known == verb)
            .map_or(self, |bit| Self(self.0 | (1 << bit)))
    }
}

/// Rc color.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BazelRcColor {
    /// Configs.
    pub configs: Vec<(String, VerbMask)>,
    /// Plain.
    pub plain: VerbMask,
}

impl BazelRcColor {
    /// None.
    pub const NONE: Self = Self {
        configs: Vec::new(),
        plain: VerbMask::NONE,
    };

    /// Chosen.
    #[must_use]
    #[inline]
    pub fn chosen(&self, argv: &[String]) -> bool {
        let Some((at, verb)) = argv
            .iter()
            .enumerate()
            .skip(1)
            .find(|entry| !entry.1.starts_with('-'))
        else {
            return false;
        };
        let named = verb.as_str();
        let verb_key = if RESOURCE_VERBS.contains(&named) {
            named
        } else {
            "build"
        };
        if self.plain.contains(verb_key) {
            return true;
        }
        let mut flags = argv
            .iter()
            .skip(at.saturating_add(1))
            .take_while(|arg| *arg != "--");
        while let Some(flag) = flags.next() {
            let config_name = match flag.strip_prefix("--config=") {
                Some(config_value) => Some(config_value),
                None if flag == "--config" => flags.next().map(String::as_str),
                None => None,
            };
            if let Some(name) = config_name
                && self
                    .configs
                    .iter()
                    .any(|entry| entry.0 == name && entry.1.contains(verb_key))
            {
                return true;
            }
        }
        false
    }

    fn from_lines(lines: &[sections::Line]) -> Self {
        let configs = sections::config_names(lines)
            .into_iter()
            .filter_map(|name| {
                let verbs = RESOURCE_VERBS
                    .iter()
                    .filter(|verb| {
                        sections::config_options(lines, verb, &name)
                            .iter()
                            .any(|option| sets_flag(option, "--color"))
                    })
                    .fold(VerbMask::NONE, |mask, verb| mask.with(verb));
                (verbs != VerbMask::NONE).then_some((name, verbs))
            })
            .collect();
        Self {
            configs,
            plain: VerbMask::where_rc_sets(lines, "--color"),
        }
    }
}

/// Cache gc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CacheGc {
    /// Contents.
    pub contents: bool,
    /// Disk.
    pub disk: bool,
}

/// Rc policy.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BazelRcPolicy {
    /// Bazel disk cache.
    pub bazel_disk_cache: Option<PathBuf>,
    /// Disk cache.
    pub disk_cache: Option<String>,
    /// Gc.
    pub gc: CacheGc,
    /// Gc idle delay secs.
    pub gc_idle_delay_secs: Option<u64>,
    /// Local cpu.
    pub local_cpu: VerbMask,
    /// Local memory.
    pub local_memory: VerbMask,
    /// Profile dir.
    pub profile_dir: Option<PathBuf>,
    /// Rc color.
    pub rc_color: BazelRcColor,
    /// Lines of the bazelrc files dx reads.
    pub rc_lines: Vec<sections::Line>,
    /// Read user rc.
    pub read_user_rc: bool,
    /// Remote cache read only.
    pub remote_cache_read_only: bool,
    /// Sandbox base dx adds, when no rc file sets one and `/dev/shm` has room.
    pub sandbox_base: Option<String>,
    /// Slot heap args.
    pub slot_heap_args: Vec<String>,
    /// Slot idle secs.
    pub slot_idle_secs: Option<u64>,
    /// Persistent worker memory limit of the slot, in MiB.
    pub slot_worker_mb: Option<u64>,
}

type ShareFn = Arc<dyn Fn() -> LocalShare + Send + Sync>;

#[derive(Clone)]
enum ShareSource {
    Fixed(LocalShare),
    Live(u64, ShareFn),
}

/// Share token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareToken(u64);

/// Local share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct LocalShare {
    /// Cpus.
    pub cpus: u64,
    /// Memory mb.
    pub memory_mb: u64,
}

impl LocalShare {
    /// New.
    #[must_use]
    #[inline]
    pub const fn new(cpus: u64, memory_mb: u64) -> Self {
        Self { cpus, memory_mb }
    }

    /// Parse.
    #[must_use]
    #[inline]
    pub fn parse(text: &str) -> Option<Self> {
        let (cpu, memory) = text.trim().split_once(',')?;
        let cpus = cpu.strip_prefix("cpu=")?.parse().ok()?;
        let memory_mb = memory.strip_prefix("memory=")?.parse().ok()?;
        (cpus > 0 && memory_mb > 0).then_some(Self { cpus, memory_mb })
    }
    /// To env.
    #[must_use]
    #[inline]
    pub fn to_env(&self) -> String {
        format!("cpu={},memory={}", self.cpus, self.memory_mb)
    }
}

impl BazelRcPolicy {
    /// Ensure profile dir.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn ensure_profile_dir(&self) -> Result<(), String> {
        let Some(dir) = self.profile_dir.as_ref() else {
            return Ok(());
        };
        fs::create_dir_all(dir).map_err(|error| {
            format!(
                "cannot create {PROFILE_DIR_ENV} directory {}: {error}",
                dir.display()
            )
        })
    }

    /// From env.
    #[must_use]
    #[inline]
    pub fn from_env(
        env_get: &dyn Fn(&str) -> Option<String>,
        workspace: &Path,
        read_file: &dyn Fn(&Path) -> Option<String>,
    ) -> Self {
        Self::from_env_in(env_get, workspace, read_file, None)
    }

    /// From env in.
    #[must_use]
    #[inline]
    pub fn from_env_in(
        env_get: &dyn Fn(&str) -> Option<String>,
        workspace: &Path,
        read_file: &dyn Fn(&Path) -> Option<String>,
        lane: Option<slot_pool::Lane>,
    ) -> Self {
        Self::from_env_with(
            env_get,
            workspace,
            read_file,
            lane,
            slot_pool::available_memory(),
        )
    }

    fn from_env_with(
        env_get: &dyn Fn(&str) -> Option<String>,
        workspace: &Path,
        read_file: &dyn Fn(&Path) -> Option<String>,
        lane: Option<slot_pool::Lane>,
        memory: Option<u64>,
    ) -> Self {
        let in_bazel_test = env_get("BAZEL_TEST").is_some_and(|value| !value.is_empty());
        if in_bazel_test {
            return Self::hermetic();
        }
        let ci = is_ci_value(env_get("CI").as_deref());
        let lines = sections::load_rc(env_get, workspace, read_file, true, &[]);
        let (disk_cache, bazel_disk_cache) =
            if sections::any_line_sets(&lines, &["--disk_cache", "--nodisk_cache"]) {
                let build = sections::effective_options(&lines, "build", &[]);
                let value = sections::last_disk_cache(&build);
                (None, value.map(|raw| expand_path(raw, env_get, workspace)))
            } else if ci {
                (None, None)
            } else {
                let default = user_cache_dir(env_get).map(|cache| default_disk_cache(&cache));
                (
                    default
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned()),
                    default,
                )
            };
        let disk_cache_gc = disk_cache.is_some() && !rc_sets_disk_cache_gc(&lines);
        let contents_cache_gc = !ci && !sections::any_line_sets(&lines, &[CONTENTS_MAX_AGE_FLAG]);
        let active = lane.filter(|slot| slot.idle_secs > 0 && !ci);
        let active_idle_secs = active.map(|slot| slot.idle_secs);
        let rc_idle = rc_min_max_idle_secs(&lines);
        let gc_idle_delay_secs = if ci || sections::any_line_sets(&lines, &[GC_IDLE_DELAY_FLAG]) {
            None
        } else {
            let idle = match (rc_idle, active_idle_secs) {
                (Some(rc), Some(slot)) => Some(rc.min(slot)),
                (rc, slot) => rc.or(slot),
            };
            idle.and_then(gc_idle_delay_for)
        };
        Self {
            bazel_disk_cache,
            gc: CacheGc {
                contents: contents_cache_gc,
                disk: disk_cache_gc,
            },
            disk_cache,
            gc_idle_delay_secs,
            local_cpu: VerbMask::where_rc_leaves_free(&lines, "cpu"),
            local_memory: VerbMask::where_rc_leaves_free(&lines, "memory"),
            profile_dir: env_get(PROFILE_DIR_ENV)
                .filter(|dir| !dir.is_empty())
                .map(|dir| expand_path(&dir, env_get, workspace)),
            rc_color: BazelRcColor::from_lines(&lines),
            read_user_rc: true,
            remote_cache_read_only: is_ci_value(env_get("DX_REMOTE_CACHE_READ_ONLY").as_deref()),
            sandbox_base: choose_sandbox_base(
                &lines,
                cfg!(target_os = "linux"),
                ci,
                crate::disk_space(Path::new(SHM_DIR)).map(|space| space.free),
            ),
            slot_heap_args: active
                .map(|slot| {
                    let user = user_jvm_options(&lines, env_get);
                    slot.heap_args(memory)
                        .into_iter()
                        .filter(|arg| !user_sets_jvm_option(&user, arg))
                        .collect()
                })
                .unwrap_or_default(),
            slot_idle_secs: active_idle_secs.filter(|_| rc_idle.is_none()),
            slot_worker_mb: active.and_then(|slot| memory.map(|total| slot.worker_mb(total))),
            rc_lines: lines,
        }
    }
    /// Hermetic.
    #[must_use]
    #[inline]
    pub fn hermetic() -> Self {
        HERMETIC.clone()
    }

    /// Startup opts.
    #[must_use]
    #[inline]
    pub const fn startup_opts(&self) -> &'static [&'static str] {
        if self.read_user_rc {
            &[]
        } else {
            WORKFLOW_STARTUP_OPTS
        }
    }

    /// Verb options.
    #[must_use]
    #[inline]
    pub fn verb_options(
        &self,
        bazel_command: &str,
        share: Option<&LocalShare>,
        user_options: &[String],
    ) -> Vec<String> {
        if !matches!(bazel_command, "build" | "test" | "coverage" | "run") {
            return Vec::new();
        }
        let user_sets_flag = |name: &str| {
            user_options
                .iter()
                .any(|token| sets_flag(token.trim_start_matches(['"', '\'']), name))
        };
        let mut options = Vec::new();
        if let Some(path) = self.disk_cache.as_ref() {
            options.push(format!("--disk_cache={path}"));
            let user_sets_cache =
                user_sets_flag("--disk_cache") || user_sets_flag("--nodisk_cache");
            if self.gc.disk
                && !user_sets_cache
                && !user_sets_flag(GC_MAX_SIZE_FLAG)
                && !user_sets_flag(GC_MAX_AGE_FLAG)
            {
                options.push(format!("{GC_MAX_SIZE_FLAG}={DISK_CACHE_GC_MAX_SIZE}"));
                options.push(format!("{GC_MAX_AGE_FLAG}={DISK_CACHE_GC_MAX_AGE}"));
            }
        }
        if self.gc.contents && !user_sets_flag(CONTENTS_MAX_AGE_FLAG) {
            options.push(format!(
                "{CONTENTS_MAX_AGE_FLAG}={CONTENTS_CACHE_GC_MAX_AGE}"
            ));
        }
        if self.remote_cache_read_only
            && !user_sets_flag(UPLOAD_FLAG)
            && !user_sets_flag("--noremote_upload_local_results")
        {
            options.push("--noremote_upload_local_results".to_owned());
        }
        let in_shm = self.sandbox_base.as_ref().filter(|_| {
            !SANDBOX_BASE_FLAGS.into_iter().any(user_sets_flag)
                && share.is_none_or(|local| {
                    local.memory_mb >= SHM_SANDBOX_MB.saturating_add(MIN_ACTION_MB)
                })
        });
        if let Some(base) = in_shm {
            options.push(format!("--sandbox_base={base}"));
        }
        if let Some(limit) = self.slot_worker_mb
            && !user_sets_flag(WORKER_LIMIT_FLAG)
            && worker_limit_mb(&self.rc_lines, bazel_command, user_options).is_none()
        {
            options.push(format!("{WORKER_LIMIT_FLAG}={limit}"));
        }
        if let Some(secs) = self.gc_idle_delay_secs
            && !user_sets_flag(GC_IDLE_DELAY_FLAG)
        {
            options.push(format!("{GC_IDLE_DELAY_FLAG}={secs}s"));
        }
        if let Some(dir) = self.profile_dir.as_ref() {
            let stem = dir.join(profile_stem(bazel_command));
            if !user_sets_flag(PROFILE_FLAG) {
                options.push(format!("{PROFILE_FLAG}={}.json.gz", stem.display()));
            }
            if !EXECUTION_LOG_FLAGS.into_iter().any(user_sets_flag) {
                options.push(format!(
                    "{EXECUTION_LOG_FLAG}={}.execlog.zst",
                    stem.display()
                ));
            }
        }
        let Some(local) = share else {
            return options;
        };
        let user_sets = |resource: &str| {
            user_options.iter().enumerate().any(|(index, token)| {
                let next = user_options
                    .get(index.saturating_add(1))
                    .map(String::as_str);
                sets_local_resource(token, next, resource)
            })
        };
        if self.local_cpu.contains(bazel_command) && !user_sets("cpu") {
            options.push(format!("--local_resources=cpu={}", local.cpus));
        }
        if self.local_memory.contains(bazel_command) && !user_sets("memory") {
            let sandbox = if in_shm.is_some() { SHM_SANDBOX_MB } else { 0 };
            options.push(format!(
                "--local_resources=memory={}",
                local.memory_mb.saturating_sub(sandbox)
            ));
        }
        options
    }
}

// Any rc line counts, config sections included: a flag on the command line would beat it.
fn choose_sandbox_base(
    lines: &[sections::Line],
    linux: bool,
    ci: bool,
    shm_free: Option<u64>,
) -> Option<String> {
    let roomy = shm_free.is_some_and(|free| free >= SHM_MIN_FREE_BYTES);
    (linux && !ci && roomy && !sections::any_line_sets(lines, &SANDBOX_BASE_FLAGS))
        .then(|| SHM_DIR.to_owned())
}

fn rc_resource_in_effect(options: &[String], resource: &str) -> bool {
    let mut in_effect = false;
    for (index, token) in options.iter().enumerate() {
        let next = options.get(index.saturating_add(1)).map(String::as_str);
        if !sets_local_resource(token, next, resource) {
            continue;
        }
        in_effect = !local_resources_value(token, next)
            .is_some_and(|value| PRESET_LOCAL_RESOURCES.contains(&value));
    }
    in_effect
}

/// Set share.
#[inline]
pub fn set_share(share: Option<LocalShare>) {
    if let Ok(mut current) = SHARE.write() {
        *current = share.map(ShareSource::Fixed);
    }
}

/// Clear share.
#[inline]
pub fn clear_share(share: &LocalShare) {
    if let Ok(mut current) = SHARE.write()
        && matches!(current.as_ref(), Some(&ShareSource::Fixed(fixed)) if fixed == *share)
    {
        *current = None;
    }
}

/// Set share source.
#[must_use]
#[inline]
pub fn set_share_source<Source>(source: Source) -> ShareToken
where
    Source: Fn() -> LocalShare + Send + Sync + 'static,
{
    let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut current) = SHARE.write() {
        *current = Some(ShareSource::Live(token, Arc::new(source)));
    }
    ShareToken(token)
}

/// Clear share source.
#[inline]
pub fn clear_share_source(token: ShareToken) {
    if let Ok(mut current) = SHARE.write()
        && matches!(current.as_ref(), Some(&ShareSource::Live(live, _)) if live == token.0)
    {
        *current = None;
    }
}

/// Share.
#[must_use]
#[inline]
pub fn share() -> Option<LocalShare> {
    let source = SHARE.read().ok().and_then(|current| current.clone())?;
    Some(match source {
        ShareSource::Fixed(share) => share,
        ShareSource::Live(_, ref callback) => callback(),
    })
}

fn flag_value<'text>(flag: &'text str, next: Option<&'text str>, name: &str) -> Option<&'text str> {
    match flag.strip_prefix(name)? {
        "" => next,
        rest => rest.strip_prefix('='),
    }
}

fn sets_flag(flag: &str, name: &str) -> bool {
    flag.strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
}

fn profile_stem(bazel_command: &str) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let call = PROFILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{millis}-{}-{call}-{bazel_command}", process::id())
}

fn gc_idle_delay_for(max_idle_secs: u64) -> Option<u64> {
    let delay = max_idle_secs.checked_div(3).unwrap_or(0);
    (max_idle_secs > 0 && delay < BAZEL_GC_IDLE_DELAY_SECS).then_some(delay.max(1))
}

fn local_resources_value<'text>(flag: &'text str, next: Option<&'text str>) -> Option<&'text str> {
    flag_value(flag, next, "--local_resources")
}

fn sets_local_resource(token: &str, next: Option<&str>, resource: &str) -> bool {
    let flag = token.trim_start_matches(['"', '\'']);
    local_resources_value(flag, next)
        .and_then(|value| value.strip_prefix(resource))
        .is_some_and(|rest| rest.starts_with('='))
}

/// Configure.
#[inline]
pub fn configure(policy: BazelRcPolicy) {
    drop(CURRENT.set(policy));
}

/// Configure real.
#[inline]
pub fn configure_real(workspace: &Path) {
    configure_real_in(workspace, None);
}

/// Configure real in.
#[inline]
pub fn configure_real_in(workspace: &Path, lane: Option<slot_pool::Lane>) {
    configure(BazelRcPolicy::from_env_in(
        &|name| env::var(name).ok(),
        workspace,
        &read_file,
        lane,
    ));
}

/// Read file.
#[must_use]
#[inline]
pub fn read_file(path: &Path) -> Option<String> {
    match fs::read(path) {
        Ok(bytes) => Some(decode(&bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => {
            report_unreadable(path, &error);
            None
        }
    }
}

fn decode(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned()
}

fn report_unreadable(path: &Path, error: &Error) {
    static REPORTED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    let mut reported = REPORTED.lock().unwrap_or_else(PoisonError::into_inner);
    if reported.insert(path.to_path_buf()) {
        stdio::eprint_line(format_args!(
            "dx: cannot read rc file {}: {error}",
            path.display()
        ));
    }
}

/// Current.
#[must_use]
#[inline]
pub fn current() -> &'static BazelRcPolicy {
    CURRENT.get().unwrap_or(&HERMETIC)
}

/// Build verb options.
#[must_use]
#[inline]
pub fn build_verb_options(bazel_command: &str, user_options: &[String]) -> Vec<String> {
    current().verb_options(bazel_command, share().as_ref(), user_options)
}

/// User cache dir.
#[must_use]
#[inline]
pub fn user_cache_dir(env_get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let non_empty = |name: &str| env_get(name).filter(|value| !value.is_empty());
    let xdg = non_empty("XDG_CACHE_HOME").filter(|cache| Path::new(cache).has_root());
    xdg.map_or_else(
        || {
            non_empty("HOME").map_or_else(
                || non_empty("LOCALAPPDATA").map(PathBuf::from),
                |home| Some(PathBuf::from(home).join(".cache")),
            )
        },
        |cache| Some(PathBuf::from(cache)),
    )
}

/// Default disk cache.
#[must_use]
#[inline]
pub fn default_disk_cache(cache: &Path) -> PathBuf {
    cache.join("dx").join("disk-cache")
}

fn home_dir(env_get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    crate::home_with(env_get).map(PathBuf::from)
}

pub(crate) fn system_rc(
    env_get: &dyn Fn(&str) -> Option<String>,
    windows: bool,
) -> Option<PathBuf> {
    if windows {
        env_get("ProgramData")
            .filter(|value| !value.is_empty())
            .map(|data| PathBuf::from(data).join("bazel.bazelrc"))
    } else {
        Some(PathBuf::from("/etc/bazel.bazelrc"))
    }
}

/// Repository caches.
#[must_use]
#[inline]
pub fn repository_caches(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    startup_options: &[String],
) -> Vec<PathBuf> {
    let lines = sections::load_rc(env_get, workspace, read_file, true, startup_options);
    let mut flagged = Vec::new();
    let mut rc_user_roots = Vec::new();
    for line in &lines {
        let tokens = line.tokens();
        for (index, token) in tokens.iter().enumerate() {
            let next = tokens.get(index.saturating_add(1)).map(String::as_str);
            if line.is_startup_any() {
                rc_user_roots
                    .extend(flag_value(token, next, "--output_user_root").map(str::to_owned));
            } else {
                flagged.extend(flag_value(token, next, "--repository_cache").map(str::to_owned));
            }
        }
    }
    let expand = |value: &str| expand_path(value, env_get, workspace);
    let mut candidates: Vec<PathBuf> = flagged
        .iter()
        .filter(|value| !value.is_empty())
        .map(|value| expand(value))
        .collect();
    let dx_user_roots = startup_options
        .iter()
        .enumerate()
        .filter_map(|(index, token)| {
            let next = startup_options
                .get(index.saturating_add(1))
                .map(String::as_str);
            flag_value(token, next, "--output_user_root").map(str::to_owned)
        });
    let user_roots: Vec<String> = dx_user_roots.chain(rc_user_roots).collect();
    for root in user_roots.iter().filter(|root| !root.is_empty()) {
        candidates.push(expand(root).join("cache").join("repos").join("v1"));
    }
    let non_empty = |name: &str| env_get(name).filter(|value| !value.is_empty());
    let found_user = non_empty("USER")
        .or_else(|| non_empty("LOGNAME"))
        .or_else(|| non_empty("USERNAME"));
    if let Some(user) = found_user {
        let mut bases: Vec<PathBuf> = Vec::new();
        bases.extend(non_empty("TEST_TMPDIR").map(PathBuf::from));
        bases.extend(non_empty("XDG_CACHE_HOME").map(|cache| PathBuf::from(cache).join("bazel")));
        if let Some(home) = home_dir(env_get) {
            bases.push(home.join(".cache").join("bazel"));
            bases.push(home.join("Library").join("Caches").join("bazel"));
        }
        bases.push(PathBuf::from("/private/var/tmp"));
        bases.extend(
            non_empty("USERPROFILE")
                .filter(|_| cfg!(windows))
                .map(PathBuf::from),
        );
        for base in bases {
            candidates.push(
                base.join(format!("_bazel_{user}"))
                    .join("cache")
                    .join("repos")
                    .join("v1"),
            );
        }
    }
    let mut seen = HashSet::new();
    candidates.retain(|path| seen.insert(path.clone()));
    candidates
}

/// Downloader config.
#[must_use]
#[inline]
pub fn downloader_config(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    read_user_rc: bool,
    startup_options: &[String],
    options: &[String],
) -> Option<PathBuf> {
    let lines = sections::load_rc(env_get, workspace, read_file, read_user_rc, startup_options);
    let effective = sections::effective_options(&lines, "run", options);
    let mut last = None;
    for (index, token) in effective.iter().enumerate() {
        let next = effective.get(index.saturating_add(1)).map(String::as_str);
        if let Some(value) = flag_value(token, next, "--downloader_config")
            .or_else(|| flag_value(token, next, "--experimental_downloader_config"))
        {
            last = Some(value);
        }
    }
    last.map(unquote)
        .filter(|value| !value.is_empty())
        .map(|value| import_path(value, workspace))
}

fn expand_path(value: &str, env_get: &dyn Fn(&str) -> Option<String>, workspace: &Path) -> PathBuf {
    let expanded = match (value.strip_prefix('~'), home_dir(env_get)) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
            home.join(rest.trim_start_matches('/'))
        }
        _ => PathBuf::from(value),
    };
    import_path(&expanded.to_string_lossy(), workspace)
}

/// The worker memory limit in MiB that the user sets for `command`, through rc sections that apply to it or `options`.
fn worker_limit_mb(lines: &[sections::Line], command: &str, options: &[String]) -> Option<u64> {
    let effective = sections::effective_options(lines, command, options);
    let mut last = None;
    for (index, token) in effective.iter().enumerate() {
        let next = effective.get(index.saturating_add(1)).map(String::as_str);
        if let Some(value) = flag_value(token, next, WORKER_LIMIT_FLAG) {
            last = Some(unquote(value));
        }
    }
    let value = last.filter(|value| *value != PRESET_WORKER_LIMIT_MB)?;
    value.parse().ok()
}

/// The largest worker memory limit in MiB that the user sets for any build verb.
#[must_use]
#[inline]
pub fn user_worker_limit_mb(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    options: &[String],
) -> Option<u64> {
    let lines = sections::load_rc(env_get, workspace, read_file, true, &[]);
    RESOURCE_VERBS
        .iter()
        .filter_map(|verb| worker_limit_mb(&lines, verb, options))
        .max()
}

fn rc_sets_disk_cache_gc(lines: &[sections::Line]) -> bool {
    sections::any_line_sets(lines, &[GC_MAX_SIZE_FLAG, GC_MAX_AGE_FLAG])
}

fn user_jvm_options(
    lines: &[sections::Line],
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    let in_env = JVM_OPTION_ENV
        .iter()
        .filter_map(|name| env_get(name))
        .flat_map(|value| {
            value
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        });
    let in_rc = lines
        .iter()
        .filter(|line| line.is_startup())
        .flat_map(|line| {
            let tokens = line.tokens();
            tokens
                .iter()
                .enumerate()
                .filter_map(|(index, token)| {
                    let next = tokens.get(index.saturating_add(1)).map(String::as_str);
                    flag_value(token, next, "--host_jvm_args").map(str::to_owned)
                })
                .collect::<Vec<_>>()
        });
    in_env.chain(in_rc).collect()
}

fn user_sets_jvm_option(user: &[String], arg: &str) -> bool {
    let option = arg.strip_prefix("--host_jvm_args=").unwrap_or(arg);
    USER_HEAP_OPTIONS
        .iter()
        .filter(|group| group.iter().any(|prefix| option.starts_with(prefix)))
        .flat_map(|group| group.iter())
        .any(|prefix| user.iter().any(|value| value.starts_with(prefix)))
}

fn rc_min_max_idle_secs(lines: &[sections::Line]) -> Option<u64> {
    let mut least: Option<u64> = None;
    for line in lines.iter().filter(|line| line.is_startup()) {
        let tokens = line.tokens();
        for (index, token) in tokens.iter().enumerate() {
            let next = tokens.get(index.saturating_add(1)).map(String::as_str);
            let raw = flag_value(token, next, "--max_idle_secs");
            if let Some(secs) = raw.and_then(|text| text.parse::<u64>().ok()) {
                least = Some(least.map_or(secs, |smallest| smallest.min(secs)));
            }
        }
    }
    least
}

/// Tokenize.
#[must_use]
#[inline]
pub fn tokenize(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    for ch in line.chars() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                in_token = true;
            }
            None if ch.is_whitespace() => {
                if in_token {
                    tokens.push(mem::take(&mut current));
                    in_token = false;
                }
            }
            None => {
                current.push(ch);
                in_token = true;
            }
        }
    }
    if in_token {
        tokens.push(current);
    }
    tokens
}

pub(crate) fn unquote(token: &str) -> &str {
    token
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .or_else(|| {
            let inner = token.strip_prefix('\'')?;
            inner.strip_suffix('\'')
        })
        .unwrap_or(token)
}

pub(crate) fn import_path(raw: &str, workspace: &Path) -> PathBuf {
    let relative = match raw.strip_prefix("%workspace%") {
        Some(rest) => rest,
        None if Path::new(raw).has_root() => return PathBuf::from(raw),
        None => raw,
    };
    let mut path = workspace.to_path_buf();
    path.extend(relative.split(['/', '\\']).filter(|part| !part.is_empty()));
    path
}

#[cfg(test)]
pub(crate) static SHARE_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "test asserts the launcher head")]
#[path = "rc_tests.rs"]
mod rc_tests;
