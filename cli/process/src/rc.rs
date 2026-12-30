use alloc::collections::BTreeSet;
use core::fmt;
use core::iter;
use core::sync::atomic::{AtomicU64, Ordering};
use dx_env_vars::PROFILE_DIR;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::remote_cache::{
    Credential, ReadKey, RemoteCache, RemoteProblem, RemoteState, RemoteStatus, endpoint,
};
use crate::{BazelHead, DiskSpace, WORKFLOW_STARTUP_OPTS, is_ci_value, slot_pool};

use dx_atomic_fs::path_io::read_to_string_if_exists;
use dx_error::{DxError, stdio};
use dx_http::credential_helper::{CredentialHelpers, select};
use dx_path::host::Os;
use dx_rc::{REGISTRY_FLAG, flag_value, import_path, sets_flag, unquote};
use std::env;
use std::fs;
use std::io::Error;
use std::io::ErrorKind;
use std::process;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

pub const DISK_CACHE_GC_MAX_SIZE: &str = "40G";

pub const DISK_CACHE_GC_MAX_AGE: &str = "14d";

const GC_MAX_SIZE_FLAG: &str = "--disk_cache_gc_max_size";
const GC_MAX_AGE_FLAG: &str = "--disk_cache_gc_max_age";
const UPLOAD_FLAG: &str = "--remote_upload_local_results";
const NO_UPLOAD_FLAG: &str = "--noremote_upload_local_results";
const REMOTE_CACHE_FLAG: &str = "--remote_cache";
const REMOTE_CACHE_CONFIG_FLAG: &str = "--config=dx_remote_cache";
const REMOTE_DOWNLOADER_FLAG: &str = "--remote_downloader";
const CREDENTIAL_HELPER_FLAG: &str = "--credential_helper";
const REMOTE_HEADER_FLAGS: [&str; 2] = ["--remote_header", "--remote_cache_header"];
const DISK_CACHE_FLAGS: &[&str] = &["--disk_cache", "--nodisk_cache"];
const GC_IDLE_DELAY_FLAG: &str = "--disk_cache_gc_idle_delay";
const SANDBOX_BASE_FLAGS: [&str; 2] = ["--sandbox_base", "--experimental_sandbox_base"];
const REPO_CONTENTS_CACHE_FLAG: &str = "--repo_contents_cache";
const REPOSITORY_CACHE_FLAG: &str = "--repository_cache";
const OUTPUT_USER_ROOT_FLAG: &str = "--output_user_root";
const REPO_CONTENTS_GC_MAX_SIZE_FLAG: &str = "--repo_contents_cache_gc_max_size";
const REPO_CONTENTS_GC_FREE_FLOOR_FLAG: &str = "--repo_contents_cache_gc_min_free_space";
const REPOSITORY_CACHE_GC_MAX_SIZE_FLAG: &str = "--experimental_repository_cache_gc_max_size";
const SHM_DIR: &str = "/dev/shm";
const SHM_MIN_FREE_BYTES: u64 = 8 << 30u32;
const WORKER_LIMIT_FLAG: &str = "--experimental_total_worker_memory_limit_mb";
const PRESET_WORKER_LIMIT: &str = "HOST_RAM*.5";
const PROFILE_FLAG: &str = "--profile";
const EXECUTION_LOG_FLAG: &str = "--execution_log_compact_file";
const EXECUTION_LOG_FLAGS: [&str; 3] = [
    EXECUTION_LOG_FLAG,
    "--execution_log_json_file",
    "--execution_log_binary_file",
];

const NESTED_SHARED_ENV: &str = "DX_NESTED_SHARED";
const NESTED_REMOTE_RC: &str = "remote.bazelrc";
const WRITABLE_PATH_FLAG: &str = "--sandbox_writable_path";

static PROFILE_COUNTER: AtomicU64 = AtomicU64::new(0);

const BAZEL_GC_IDLE_DELAY_SECS: u64 = 300;

const BAZEL_COMMANDS: [&str; 10] = [
    "aquery", "build", "coverage", "cquery", "fetch", "info", "mod", "query", "run", "test",
];

const RESOURCE_VERBS: [&str; 4] = ["build", "test", "coverage", "run"];

const TEST_CONFIG_LISTS: [&str; 4] = [
    "default_test_resources",
    "runs_per_test",
    "test_arg",
    "test_env",
];

const TEST_CONFIG_VALUE_OPTIONS: [&str; 10] = [
    "coverage_output_generator",
    "coverage_report_generator",
    "coverage_support",
    "default_test_resources",
    "runs_per_test",
    "test_arg",
    "test_env",
    "test_filter",
    "test_sharding_strategy",
    "test_timeout",
];

const TEST_CONFIG_SWITCHES: [&str; 10] = [
    "allow_local_tests",
    "cache_test_results",
    "experimental_cancel_concurrent_tests",
    "experimental_fetch_all_coverage_outputs",
    "experimental_retain_test_configuration_across_testonly",
    "experimental_split_coverage_postprocessing",
    "incompatible_exclusive_test_sandboxed",
    "runs_per_test_detects_flakes",
    "test_runner_fail_fast",
    "trim_test_configuration",
];

static HERMETIC: BazelRcPolicy = BazelRcPolicy {
    bazel_disk_cache: None,
    ci: false,
    gc: CacheGc { disk: false },
    disk_cache: None,
    download_cache: Ok(None),
    download_space: Ok(None),
    floor_dirs: Vec::new(),
    gc_idle_delay_secs: None,
    nested_remote_root: None,
    nested_shared: None,
    profile_dir: None,
    rc_color: BazelRcColor::NONE,
    rc_lines: Vec::new(),
    read_user_rc: false,
    remote: Ok(None),
    remote_cache_read_only: false,
    repo_contents_cache: Ok(None),
    repo_contents_space: Ok(None),
    sandbox_base: None,
    slot_heap_args: Vec::new(),
    slot_idle_secs: None,
    slot_worker_mb: None,
};

static CURRENT: OnceLock<BazelRcPolicy> = OnceLock::new();

const JVM_OPTION_ENV: [&str; 3] = ["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS"];
const USER_HEAP_OPTIONS: [&[&str]; 3] = [
    &["-Xmx"],
    &["-XX:MinHeapFreeRatio=", "-XX:MaxHeapFreeRatio="],
    &["-XX:G1PeriodicGCInterval="],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerbMask(u8);

impl VerbMask {
    pub const ALL: Self = Self(0b1111);
    pub const NONE: Self = Self(0);

    #[must_use]
    #[inline]
    pub fn contains(self, verb: &str) -> bool {
        RESOURCE_VERBS
            .iter()
            .position(|known| *known == verb)
            .is_some_and(|bit| self.0 & (1 << bit) != 0)
    }

    fn where_rc_sets(lines: &[dx_rc::Line], flag: &str) -> Self {
        RESOURCE_VERBS
            .iter()
            .filter(|verb| {
                dx_rc::effective_options(lines, verb, &[])
                    .iter()
                    .any(|option| sets_flag(option, flag))
            })
            .fold(Self::NONE, |mask, verb| mask.with(verb))
    }

    #[must_use]
    #[inline]
    pub fn with(self, verb: &str) -> Self {
        RESOURCE_VERBS
            .iter()
            .position(|known| *known == verb)
            .map_or(self, |bit| Self(self.0 | (1 << bit)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BazelRcColor {
    pub configs: Vec<(String, VerbMask)>,
    pub plain: VerbMask,
}

impl BazelRcColor {
    pub const NONE: Self = Self {
        configs: Vec::new(),
        plain: VerbMask::NONE,
    };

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

    fn from_lines(lines: &[dx_rc::Line]) -> Self {
        let configs = dx_rc::config_names(lines)
            .into_iter()
            .filter_map(|name| {
                let verbs = RESOURCE_VERBS
                    .iter()
                    .filter(|verb| {
                        dx_rc::config_options(lines, verb, &name)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CacheGc {
    pub disk: bool,
}

pub type HelperHasKey<'call> = dyn Fn(&str, &str) -> bool + 'call;
pub type NestedHelper<'call> = dyn Fn(&str, &str) -> Option<PathBuf> + 'call;
pub type KeyHeader<'call> = dyn Fn() -> Result<Option<String>, DxError> + 'call;

#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct RemoteSetup<'call> {
    pub bazel_options: &'call [String],
    pub helper_has_key: &'call HelperHasKey<'call>,
    pub key_header: &'call KeyHeader<'call>,
    pub nested_helper: Option<&'call NestedHelper<'call>>,
}

impl fmt::Debug for RemoteSetup<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteSetup")
            .field("bazel_options", &self.bazel_options)
            .finish_non_exhaustive()
    }
}

impl<'call> RemoteSetup<'call> {
    #[must_use]
    #[inline]
    pub const fn new(
        bazel_options: &'call [String],
        helper_has_key: &'call HelperHasKey<'call>,
        key_header: &'call KeyHeader<'call>,
    ) -> Self {
        Self {
            bazel_options,
            helper_has_key,
            key_header,
            nested_helper: None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn with_nested_helper(self, nested_helper: &'call NestedHelper<'call>) -> Self {
        Self {
            nested_helper: Some(nested_helper),
            ..self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct UnknownDisk;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeFloor {
    pub bytes: u64,
    pub dirs: Vec<PathBuf>,
    pub option: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BazelRcPolicy {
    pub bazel_disk_cache: Option<PathBuf>,
    pub ci: bool,
    pub disk_cache: Option<String>,
    pub download_cache: Result<Option<PathBuf>, UnknownDisk>,
    pub download_space: Result<Option<DiskSpace>, UnknownDisk>,
    pub floor_dirs: Vec<PathBuf>,
    pub gc: CacheGc,
    pub gc_idle_delay_secs: Option<u64>,
    pub nested_remote_root: Option<PathBuf>,
    pub nested_shared: Option<PathBuf>,
    pub profile_dir: Option<PathBuf>,
    pub rc_color: BazelRcColor,
    pub rc_lines: Vec<dx_rc::Line>,
    pub read_user_rc: bool,
    pub remote: Result<Option<RemoteState>, RemoteProblem>,
    pub remote_cache_read_only: bool,
    pub repo_contents_cache: Result<Option<PathBuf>, UnknownDisk>,
    pub repo_contents_space: Result<Option<DiskSpace>, UnknownDisk>,
    pub sandbox_base: Option<String>,
    pub slot_heap_args: Vec<String>,
    pub slot_idle_secs: Option<u64>,
    pub slot_worker_mb: Option<u64>,
}

impl BazelRcPolicy {
    #[must_use]
    #[inline]
    pub fn defines_config(&self, bazel_command: &str, name: &str) -> bool {
        !dx_rc::config_options(&self.rc_lines, bazel_command, name).is_empty()
    }

    #[inline]
    pub fn ensure_profile_dir(&self) -> Result<(), String> {
        let Some(dir) = self.profile_dir.as_ref() else {
            return Ok(());
        };
        fs::create_dir_all(dir).map_err(|error| {
            format!(
                "cannot create {PROFILE_DIR} directory {}: {error}",
                dir.display()
            )
        })
    }

    #[inline]
    pub fn ensure_nested_shared_dir(&mut self) {
        let Some(dir) = self.nested_shared.as_ref() else {
            return;
        };
        if let Err(error) = fs::create_dir_all(dir) {
            stdio::eprint_line(format_args!(
                "dx: warning: cannot create {NESTED_SHARED_ENV} directory {}, nested tests use private caches: {error}",
                dir.display()
            ));
            self.nested_shared = None;
        }
    }

    #[inline]
    pub fn write_nested_remote_rc(&self, clear: bool) {
        let Some(root) = self.nested_remote_root.as_ref() else {
            return;
        };
        let path = root.join(NESTED_REMOTE_RC);
        let text = self.nested_remote_rc();
        if (text.is_empty() && !clear) || fs::read_to_string(&path).unwrap_or_default() == text {
            return;
        }
        if let Err(error) = fs::create_dir_all(root)
            .and_then(|()| dx_atomic_fs::write_dx_file(&path, text.as_bytes()))
        {
            stdio::eprint_line(format_args!(
                "dx: warning: cannot write {}, nested tests keep their previous remote cache: {error}",
                path.display()
            ));
        }
    }

    fn nested_remote_rc(&self) -> String {
        let Ok(Some(state)) = self.remote.as_ref() else {
            return String::new();
        };
        let helper = match &state.status {
            RemoteStatus::Active(Credential::NotNeeded) => None,
            RemoteStatus::Active(Credential::File(_)) if state.helper.is_some() => {
                state.helper_flag()
            }
            RemoteStatus::Active(_) if state.nested_helper.is_some() => state.nested_helper_flag(),
            _ => return String::new(),
        };
        iter::once(format!("{REMOTE_CACHE_FLAG}={}", state.cache.url))
            .chain(helper)
            .chain((self.ci && !self.remote_cache_read_only).then(|| UPLOAD_FLAG.to_owned()))
            .map(|flag| format!("{}\n", rc_line("common", &flag)))
            .collect::<Vec<_>>()
            .concat()
    }

    #[inline]
    pub fn use_remote_cache(
        &mut self,
        setup: &RemoteSetup<'_>,
        env_get: &dyn Fn(&str) -> Option<String>,
        read_key: &ReadKey<'_>,
    ) {
        self.remote = self.resolve_remote_cache(setup, env_get, read_key);
    }

    fn resolve_remote_cache(
        &self,
        setup: &RemoteSetup<'_>,
        env_get: &dyn Fn(&str) -> Option<String>,
        read_key: &ReadKey<'_>,
    ) -> Result<Option<RemoteState>, RemoteProblem> {
        if !self.read_user_rc {
            return Ok(None);
        }
        let mut flags = config_flags(setup.bazel_options);
        let address = |named: &[String]| {
            let options = dx_rc::effective_options(&self.rc_lines, "build", named);
            last_url(&options, REMOTE_CACHE_FLAG)
        };
        let mut found = address(&flags);
        let needs_config = found.is_none();
        if needs_config {
            flags.push(REMOTE_CACHE_CONFIG_FLAG.to_owned());
            found = address(&flags);
        }
        let Some(url) = found.filter(|url| !url.is_empty()) else {
            return Ok(None);
        };
        let (host, _) = endpoint(&url).ok_or(RemoteProblem::NoHost)?;
        let header = (setup.key_header)().map_err(|_unreadable| RemoteProblem::Settings)?;
        flags.extend(setup.bazel_options.iter().cloned());
        let options = dx_rc::effective_options(&self.rc_lines, "build", &flags);
        let helpers = flag_values(&options, CREDENTIAL_HELPER_FLAG);
        let helper = select(&helpers, &host);
        let rc_has_key = || {
            header
                .as_deref()
                .is_some_and(|name| sends_header(&options, name))
                || helper.is_some_and(|program| (setup.helper_has_key)(program, &host))
        };
        let cache = RemoteCache::new(url, header.clone(), needs_config);
        let mut state = RemoteState::resolve(cache, env_get, read_key, rc_has_key)
            .ok_or(RemoteProblem::NoHost)?;
        if self.nested_remote_root.is_some()
            && matches!(
                state.status,
                RemoteStatus::Active(Credential::Env(_) | Credential::RcFiles)
            )
        {
            state.nested_helper = setup
                .nested_helper
                .zip(helper)
                .and_then(|(resolve, program)| resolve(program, &host));
        }
        Ok(Some(state))
    }

    #[inline]
    pub fn ensure_remote_cache_helper(&mut self, cache_dir: Option<&Path>) {
        let Ok(Some(state)) = self.remote.as_mut() else {
            return;
        };
        if let Err(error) = state.ensure_helper(cache_dir) {
            stdio::eprint_line(format_args!(
                "dx: warning: cannot write the remote cache credential helper, building without the remote cache: {error}"
            ));
            state.status = RemoteStatus::HelperFailed(error.to_string());
        }
    }

    #[must_use]
    #[inline]
    pub fn remote_cache_gap(&self, bazel_command: &str, user_options: &[String]) -> Option<String> {
        if names_remote_cache(user_options) {
            return None;
        }
        match self.remote.as_ref() {
            Ok(_) => self
                .remote_cache_use(bazel_command, user_options)?
                .state
                .gap(),
            Err(problem) => Some(format!("{problem}; {}", problem.hint())),
        }
    }

    #[must_use]
    #[inline]
    pub fn test_only_option_warning(&self) -> Option<String> {
        let build = dx_rc::effective_options(&self.rc_lines, "build", &[]);
        let test = dx_rc::effective_options(&self.rc_lines, "test", &[]);
        self.rc_lines
            .iter()
            .filter(|line| line.is_user_test())
            .find_map(|line| {
                line.tokens().iter().find_map(|token| {
                    let (written, canonical) = test_config_option(token)?;
                    (test_config_settings(&build, canonical) != test_config_settings(&test, canonical))
                        .then(|| {
                            format!(
                                "dx: warning: {}:{}: `test {written}` makes build and test re-analyse each other; use `common {written}` or set it on the test target",
                                line.source().display(),
                                line.number()
                            )
                        })
                })
            })
    }

    #[must_use]
    #[inline]
    pub fn from_env(
        env_get: &dyn Fn(&str) -> Option<String>,
        workspace: &Path,
        read_file: &dyn Fn(&Path) -> Option<String>,
    ) -> Self {
        Self::from_env_in(env_get, workspace, read_file, None)
    }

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
        let lines = dx_rc::load_rc(env_get, workspace, read_file, true, &[]);
        let build = dx_rc::effective_options(&lines, "build", &[]);
        let (disk_cache, bazel_disk_cache) =
            if dx_rc::any_unscoped_line_sets(&lines, DISK_CACHE_FLAGS)
                || DISK_CACHE_FLAGS
                    .iter()
                    .any(|name| options_set(&build, name))
            {
                let value = dx_rc::last_disk_cache(&build);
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
        let nested_root = nested_root_dir(&lines);
        let disk_cache_gc = disk_cache.is_some() && !rc_sets_disk_cache_gc(&lines);
        let active = lane.filter(|slot| slot.idle_secs > 0 && !ci);
        let active_idle_secs = active.map(|slot| slot.idle_secs);
        let rc_idle = rc_min_max_idle_secs(&lines);
        let gc_idle_delay_secs = if ci || dx_rc::any_line_sets(&lines, &[GC_IDLE_DELAY_FLAG]) {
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
            ci,
            gc: CacheGc {
                disk: disk_cache_gc,
            },
            disk_cache,
            download_cache: download_cache_dir(&lines, env_get, workspace, Os::host()),
            download_space: Err(UnknownDisk),
            floor_dirs: [repo_contents_dir, download_dir]
                .into_iter()
                .filter_map(|dir| dir(&lines, env_get, workspace, Os::host()).ok().flatten())
                .collect(),
            gc_idle_delay_secs,
            nested_shared: nested_shared_dir(&lines, nested_root.as_deref(), Os::host()),
            nested_remote_root: nested_root,
            profile_dir: env_get(PROFILE_DIR)
                .filter(|dir| !dir.is_empty())
                .map(|dir| expand_path(&dir, env_get, workspace)),
            rc_color: BazelRcColor::from_lines(&lines),
            read_user_rc: true,
            remote: Ok(None),
            remote_cache_read_only: match env_get(dx_env_vars::REMOTE_CACHE_READ_ONLY) {
                Some(value) if !value.is_empty() => is_ci_value(Some(&value)),
                _ => lane.is_some() && !ci,
            },
            repo_contents_cache: repo_contents_cache_dir(&lines, env_get, workspace, Os::host()),
            repo_contents_space: Err(UnknownDisk),
            sandbox_base: choose_sandbox_base(
                &lines,
                Os::host(),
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
    #[must_use]
    #[inline]
    pub fn real(
        workspace: &Path,
        lane: Option<slot_pool::Lane>,
        remote: Option<&RemoteSetup<'_>>,
    ) -> Self {
        let env_get = |name: &str| env::var(name).ok();
        let mut policy = Self::from_env_in(&env_get, workspace, &read_file, lane);
        policy.probe_cache_disks(&crate::local_disk_space);
        let cache_dir = user_cache_dir(&env_get);
        if let Some(setup) = remote {
            let read = |path: &Path| fs::read_to_string(path).ok();
            policy.use_remote_cache(setup, &env_get, &read_to_string_if_exists);
            if let Ok(Some(state)) = policy.remote.as_mut() {
                state.check_key(&env_get, &read);
            }
        }
        policy.ensure_remote_cache_helper(cache_dir.as_deref());
        policy
    }

    fn probe_cache_disks(&mut self, probe: &dyn Fn(&Path) -> Option<DiskSpace>) {
        self.repo_contents_space = cache_disk(&self.repo_contents_cache, probe);
        self.download_space = cache_disk(&self.download_cache, probe);
    }

    #[must_use]
    #[inline]
    pub fn hermetic() -> Self {
        HERMETIC.clone()
    }

    #[must_use]
    #[inline]
    pub const fn startup_opts(&self) -> &'static [&'static str] {
        if self.read_user_rc {
            &[]
        } else {
            WORKFLOW_STARTUP_OPTS
        }
    }

    #[must_use]
    #[inline]
    pub fn slot_startup_options(&self) -> Vec<String> {
        self.slot_idle_secs
            .map(|secs| format!("--max_idle_secs={secs}"))
            .into_iter()
            .chain(self.slot_heap_args.iter().cloned())
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn slot_rc(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .slot_startup_options()
            .iter()
            .map(|option| rc_line("startup", option))
            .collect();
        let build = self.slot_options("build", &[]);
        lines.extend(build.iter().map(|option| rc_line("build", option)));
        for verb in RESOURCE_VERBS.into_iter().filter(|verb| *verb != "build") {
            lines.extend(
                self.slot_options(verb, &[])
                    .iter()
                    .filter(|option| !build.contains(option))
                    .map(|option| rc_line(verb, option)),
            );
        }
        lines
    }

    fn slot_options(&self, bazel_command: &str, user_options: &[String]) -> Vec<String> {
        let user_sets_flag = |name: &str| options_set(user_options, name);
        let enabled =
            dx_rc::effective_options(&self.rc_lines, bazel_command, &config_flags(user_options));
        let mut options = Vec::new();
        if let Some(path) = self.disk_cache.as_ref().filter(|_| {
            !DISK_CACHE_FLAGS
                .iter()
                .any(|name| options_set(&enabled, name))
        }) {
            options.push(format!("--disk_cache={path}"));
            let user_sets_cache = DISK_CACHE_FLAGS.iter().any(|name| user_sets_flag(name));
            if self.gc.disk
                && !user_sets_cache
                && !user_sets_flag(GC_MAX_SIZE_FLAG)
                && !user_sets_flag(GC_MAX_AGE_FLAG)
            {
                options.push(format!("{GC_MAX_SIZE_FLAG}={DISK_CACHE_GC_MAX_SIZE}"));
                options.push(format!("{GC_MAX_AGE_FLAG}={DISK_CACHE_GC_MAX_AGE}"));
            }
        }
        if let Some(limit) = self.slot_worker_mb
            && !user_sets_flag(WORKER_LIMIT_FLAG)
            && !sets_worker_limit(&self.rc_lines, bazel_command, user_options)
        {
            options.push(format!("{WORKER_LIMIT_FLAG}={limit}"));
        }
        if let Some(secs) = self.gc_idle_delay_secs
            && !user_sets_flag(GC_IDLE_DELAY_FLAG)
        {
            options.push(format!("{GC_IDLE_DELAY_FLAG}={secs}s"));
        }
        let effective = dx_rc::effective_options(&self.rc_lines, bazel_command, user_options);
        options.retain(|option| !effective.contains(option));
        options
    }

    #[must_use]
    #[inline]
    pub fn command_with(
        &self,
        startup_options: &[String],
        bazel_command: &str,
        user_options: &[String],
    ) -> Vec<String> {
        self.verb_argv(startup_options, bazel_command, user_options)
    }

    pub(crate) fn verb_argv(
        &self,
        startup_options: &[String],
        bazel_command: &str,
        user_options: &[String],
    ) -> Vec<String> {
        let mut argv = crate::launcher_head(self, startup_options);
        argv.push(bazel_command.to_owned());
        argv.extend(self.verb_options(bazel_command, user_options));
        argv.extend(user_options.iter().cloned());
        argv.extend(self.remote_cache_off(bazel_command, user_options));
        argv
    }

    #[must_use]
    #[inline]
    pub fn verb_options(&self, bazel_command: &str, user_options: &[String]) -> Vec<String> {
        let mut options = self.cache_gc_options(bazel_command, user_options);
        if !matches!(bazel_command, "build" | "test" | "coverage" | "run") {
            return options;
        }
        let user_sets_flag = |name: &str| options_set(user_options, name);
        options.extend(self.slot_options(bazel_command, user_options));
        if self.remote_cache_read_only
            && !user_sets_flag(UPLOAD_FLAG)
            && !user_sets_flag(NO_UPLOAD_FLAG)
        {
            options.push(NO_UPLOAD_FLAG.to_owned());
        }
        let in_shm = self
            .sandbox_base
            .as_ref()
            .filter(|_| !SANDBOX_BASE_FLAGS.iter().any(|flag| user_sets_flag(flag)));
        if let Some(base) = in_shm {
            options.push(format!("--sandbox_base={base}"));
        }
        if let Some(cache) = self
            .remote_cache_use(bazel_command, user_options)
            .filter(|cache| cache.state.active())
        {
            if cache.needs_config {
                options.push(REMOTE_CACHE_CONFIG_FLAG.to_owned());
                // Why: a key that only the rc files hold may serve another purpose, so it reads but never starts to upload.
                if cache.state.status == RemoteStatus::Active(Credential::RcFiles)
                    && !self.remote_cache_read_only
                    && ![UPLOAD_FLAG, NO_UPLOAD_FLAG]
                        .into_iter()
                        .any(|name| options_set(&cache.effective, name))
                {
                    options.push(NO_UPLOAD_FLAG.to_owned());
                }
            }
            options.extend(
                cache
                    .state
                    .options(&|name: &str| options_set(&cache.effective, name)),
            );
        }
        if let Some(dir) = self.profile_dir.as_ref() {
            let stem = dir.join(profile_stem(bazel_command));
            if !user_sets_flag(PROFILE_FLAG) {
                options.push(format!("{PROFILE_FLAG}={}.json.gz", stem.display()));
            }
            let effective = dx_rc::effective_options(&self.rc_lines, bazel_command, user_options);
            if !EXECUTION_LOG_FLAGS
                .into_iter()
                .any(|name| options_set(&effective, name))
            {
                options.push(format!(
                    "{EXECUTION_LOG_FLAG}={}.execlog.zst",
                    stem.display()
                ));
            }
        }
        if let Some(dir) = self.nested_shared.as_ref()
            && matches!(bazel_command, "test" | "coverage")
            && !user_sets_flag(WRITABLE_PATH_FLAG)
        {
            options.push(format!("{WRITABLE_PATH_FLAG}={}", dir.display()));
        }
        options
    }
}

struct RemoteCacheUse<'policy> {
    effective: Vec<String>,
    needs_config: bool,
    state: &'policy RemoteState,
}

impl BazelRcPolicy {
    fn remote_cache_use(
        &self,
        bazel_command: &str,
        user_options: &[String],
    ) -> Option<RemoteCacheUse<'_>> {
        let state = self.remote.as_ref().ok()?.as_ref()?;
        let options =
            |flags: &[String]| dx_rc::effective_options(&self.rc_lines, bazel_command, flags);
        let effective = options(user_options);
        match last_url(&effective, REMOTE_CACHE_FLAG) {
            Some(url) => (url.trim_end_matches('/') == state.cache.url.trim_end_matches('/'))
                .then_some(RemoteCacheUse {
                    effective,
                    needs_config: false,
                    state,
                }),
            None => state.cache.needs_config.then(|| {
                let mut flags = vec![REMOTE_CACHE_CONFIG_FLAG.to_owned()];
                flags.extend(user_options.iter().cloned());
                RemoteCacheUse {
                    effective: options(&flags),
                    needs_config: true,
                    state,
                }
            }),
        }
    }

    // Why: a `--config` in the user options can name the cache, so only a later flag turns it off.
    #[must_use]
    #[inline]
    pub fn remote_cache_off(&self, bazel_command: &str, user_options: &[String]) -> Vec<String> {
        if !RESOURCE_VERBS.contains(&bazel_command) || names_remote_cache(user_options) {
            return Vec::new();
        }
        let Some(cache) = self
            .remote_cache_use(bazel_command, user_options)
            .filter(|cache| !cache.needs_config && !cache.state.active())
        else {
            return Vec::new();
        };
        let downloads =
            last_url(&cache.effective, REMOTE_DOWNLOADER_FLAG).is_some_and(|url| !url.is_empty());
        iter::once(REMOTE_CACHE_FLAG)
            .chain(downloads.then_some(REMOTE_DOWNLOADER_FLAG))
            .map(|flag| format!("{flag}="))
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn free_floor(&self, argv: &[String]) -> Option<FreeFloor> {
        let at = argv
            .iter()
            .position(|word| BAZEL_COMMANDS.contains(&word.as_str()))?;
        let (command, rest) = argv.get(at..)?.split_first()?;
        let user_options: Vec<String> = rest
            .iter()
            .take_while(|word| *word != "--")
            .cloned()
            .collect();
        let effective = dx_rc::effective_options(&self.rc_lines, command, &user_options);
        let setting = last_flag_value(&effective, REPO_CONTENTS_GC_FREE_FLOOR_FLAG)?;
        Some(FreeFloor {
            bytes: byte_size(setting)?,
            option: format!("{REPO_CONTENTS_GC_FREE_FLOOR_FLAG}={setting}"),
            dirs: self.floor_dirs.clone(),
        })
    }

    fn cache_gc_options(&self, bazel_command: &str, user_options: &[String]) -> Vec<String> {
        let contents = self.repo_contents_space.ok().flatten();
        let smallest = self
            .repo_contents_space
            .and_then(|space| Ok(space.into_iter().chain(self.download_space?)))
            .ok()
            .and_then(|spaces| spaces.min_by_key(|space| space.total));
        let effective = dx_rc::effective_options(&self.rc_lines, bazel_command, user_options);
        [
            (REPO_CONTENTS_GC_MAX_SIZE_FLAG, contents, 4u64, true),
            (REPO_CONTENTS_GC_FREE_FLOOR_FLAG, smallest, 20u64, false),
            (GC_MAX_SIZE_FLAG, contents, 4u64, false),
            (REPOSITORY_CACHE_GC_MAX_SIZE_FLAG, contents, 8u64, false),
        ]
        .into_iter()
        .filter(|&(flag, _, _, _)| {
            !options_set(user_options, flag) && !dx_rc::any_user_line_sets(&self.rc_lines, &[flag])
        })
        .filter_map(|(flag, space, divisor, without_preset)| {
            let share = space?.total.checked_div(divisor)?;
            last_flag_value(&effective, flag)
                .and_then(byte_size)
                .map_or(without_preset, |preset| share < preset)
                .then(|| format!("{flag}={}G", (share >> 30u32).max(1)))
        })
        .collect()
    }
}

fn byte_size(value: &str) -> Option<u64> {
    let (digits, shift) = [("K", 10u32), ("M", 20u32), ("G", 30u32), ("T", 40u32)]
        .into_iter()
        .find_map(|(unit, shift)| value.strip_suffix(unit).map(|digits| (digits, shift)))
        .unwrap_or((value, 0u32));
    digits.parse::<u64>().ok()?.checked_mul(1u64 << shift)
}

fn cache_disk(
    dir: &Result<Option<PathBuf>, UnknownDisk>,
    probe: &dyn Fn(&Path) -> Option<DiskSpace>,
) -> Result<Option<DiskSpace>, UnknownDisk> {
    dir.as_ref()
        .map_err(|unknown| *unknown)?
        .as_deref()
        .map(|dir| probe(dir).ok_or(UnknownDisk))
        .transpose()
}

fn repo_contents_cache_dir(
    lines: &[dx_rc::Line],
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    os: Os,
) -> Result<Option<PathBuf>, UnknownDisk> {
    let user_sets = |flag: &str| dx_rc::any_user_line_sets(lines, &[flag]);
    if user_sets(REPO_CONTENTS_GC_MAX_SIZE_FLAG) && user_sets(REPO_CONTENTS_GC_FREE_FLOOR_FLAG) {
        return Err(UnknownDisk);
    }
    repo_contents_dir(lines, env_get, workspace, os)
}

fn repo_contents_dir(
    lines: &[dx_rc::Line],
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    os: Os,
) -> Result<Option<PathBuf>, UnknownDisk> {
    let options = dx_rc::effective_options(lines, "build", &[]);
    if let Some(dir) = last_flag_value(&options, REPO_CONTENTS_CACHE_FLAG) {
        return Ok((!dir.is_empty()).then(|| expand_path(dir, env_get, workspace)));
    }
    let root = repository_cache_root(lines, &options, env_get, workspace, os)?;
    Ok(root.map(|root| root.join("contents")))
}

fn download_cache_dir(
    lines: &[dx_rc::Line],
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    os: Os,
) -> Result<Option<PathBuf>, UnknownDisk> {
    if dx_rc::any_user_line_sets(lines, &[REPO_CONTENTS_GC_FREE_FLOOR_FLAG]) {
        return Err(UnknownDisk);
    }
    download_dir(lines, env_get, workspace, os)
}

fn download_dir(
    lines: &[dx_rc::Line],
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    os: Os,
) -> Result<Option<PathBuf>, UnknownDisk> {
    let options = dx_rc::effective_options(lines, "build", &[]);
    let root = repository_cache_root(lines, &options, env_get, workspace, os)?;
    Ok(root.map(|root| root.join("content_addressable")))
}

fn repository_cache_root(
    lines: &[dx_rc::Line],
    options: &[String],
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    os: Os,
) -> Result<Option<PathBuf>, UnknownDisk> {
    let expand = |value: &str| expand_path(value, env_get, workspace);
    if let Some(dir) = last_flag_value(options, REPOSITORY_CACHE_FLAG) {
        return Ok((!dir.is_empty()).then(|| expand(dir)));
    }
    let startup: Vec<String> = lines
        .iter()
        .filter(|line| line.is_startup_any())
        .filter(|line| line.config().is_none_or(|config| config == os.as_str()))
        .flat_map(|line| line.tokens().to_vec())
        .collect();
    let root = last_flag_value(&startup, OUTPUT_USER_ROOT_FLAG)
        .filter(|root| !root.is_empty())
        .map(expand)
        .or_else(|| default_output_user_root(env_get, os))
        .ok_or(UnknownDisk)?;
    Ok(Some(root.join("cache").join("repos").join("v1")))
}

fn default_output_user_root(env_get: &dyn Fn(&str) -> Option<String>, os: Os) -> Option<PathBuf> {
    let non_empty = |name: &str| env_get(name).filter(|value| !value.is_empty());
    let base = if os == Os::Windows {
        dx_host_env::home_path_with(env_get)?
    } else if os == Os::Macos {
        PathBuf::from("/private/var/tmp")
    } else {
        user_cache_dir(env_get)?.join("bazel")
    };
    let user = non_empty("USER")
        .or_else(|| non_empty("LOGNAME"))
        .or_else(|| non_empty("USERNAME"));
    Some(user.map_or_else(|| base.clone(), |user| base.join(format!("_bazel_{user}"))))
}

fn last_flag_value<'opts>(options: &'opts [String], name: &str) -> Option<&'opts str> {
    let mut last = None;
    for (index, token) in options.iter().enumerate() {
        if sets_flag(token, name) {
            let next = options.get(index.saturating_add(1)).map(String::as_str);
            last = flag_value(token, next, name);
        }
    }
    last
}

fn nested_shared_dir(lines: &[dx_rc::Line], root: Option<&Path>, os: Os) -> Option<PathBuf> {
    root.filter(|_| os != Os::Windows && !dx_rc::any_line_sets(lines, &[WRITABLE_PATH_FLAG]))
        .map(Path::to_path_buf)
}

fn nested_root_dir(lines: &[dx_rc::Line]) -> Option<PathBuf> {
    let test = dx_rc::effective_options(lines, "test", &[]);
    let prefix = format!("{NESTED_SHARED_ENV}=");
    let mut winner = None;
    for (index, option) in test.iter().enumerate() {
        let next = test.get(index.saturating_add(1)).map(String::as_str);
        if let Some(value) = flag_value(option, next, "--test_env")
            .and_then(|value| value.strip_prefix(prefix.as_str()))
        {
            winner = Some(value);
        }
    }
    winner
        .filter(|path| Path::new(path).is_absolute())
        .map(PathBuf::from)
}

fn choose_sandbox_base(
    lines: &[dx_rc::Line],
    os: Os,
    ci: bool,
    shm_free: Option<u64>,
) -> Option<String> {
    let roomy = shm_free.is_some_and(|free| free >= SHM_MIN_FREE_BYTES);
    (os == Os::Linux && !ci && roomy && !dx_rc::any_line_sets(lines, &SANDBOX_BASE_FLAGS))
        .then(|| SHM_DIR.to_owned())
}

fn flag_values(options: &[String], name: &str) -> Vec<String> {
    let bare = |token: &String| token.trim_matches(['"', '\'']).to_owned();
    let tokens: Vec<String> = options.iter().map(bare).collect();
    tokens
        .iter()
        .enumerate()
        .filter_map(|(index, token)| {
            let next = tokens.get(index.saturating_add(1)).map(String::as_str);
            flag_value(token, next, name).map(str::to_owned)
        })
        .collect()
}

fn last_url(options: &[String], name: &str) -> Option<String> {
    flag_values(options, name).pop()
}

fn names_remote_cache(user_options: &[String]) -> bool {
    options_set(user_options, REMOTE_CACHE_FLAG)
}

fn sends_header(options: &[String], name: &str) -> bool {
    REMOTE_HEADER_FLAGS
        .into_iter()
        .flat_map(|flag| flag_values(options, flag))
        .any(|header| {
            header
                .split_once('=')
                .is_some_and(|(sent, key)| sent.eq_ignore_ascii_case(name) && !key.is_empty())
        })
}

fn test_config_option(token: &str) -> Option<(&str, &'static str)> {
    let written = token.split_once('=').map_or(token, |(name, _)| name);
    let bare = written.strip_prefix("--")?;
    let switch = bare.strip_prefix("no").unwrap_or(bare);
    TEST_CONFIG_VALUE_OPTIONS
        .into_iter()
        .find(|name| *name == bare)
        .or_else(|| {
            TEST_CONFIG_SWITCHES
                .into_iter()
                .find(|name| *name == switch)
        })
        .map(|canonical| (written, canonical))
}

fn test_config_settings<'opts>(options: &'opts [String], canonical: &str) -> Vec<&'opts str> {
    let takes_value = TEST_CONFIG_VALUE_OPTIONS.contains(&canonical);
    let mut settings = Vec::new();
    for (index, token) in options.iter().enumerate() {
        let Some((written, _)) = test_config_option(token).filter(|(_, found)| *found == canonical)
        else {
            continue;
        };
        let value = match token.split_once('=') {
            Some((_, value)) => Some(value),
            None if takes_value => options.get(index.saturating_add(1)).map(String::as_str),
            None if written.strip_prefix("--") == Some(canonical) => Some("true"),
            None => Some("false"),
        };
        settings.extend(value);
    }
    if !TEST_CONFIG_LISTS.contains(&canonical) {
        settings = settings.split_off(settings.len().saturating_sub(1));
    }
    settings
}

fn rc_line(command: &str, option: &str) -> String {
    format!("{command} {}", dx_rc::quote(option))
}

fn config_flags(options: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut iter = options.iter();
    while let Some(option) = iter.next() {
        if option.starts_with("--config=") {
            out.push(option.clone());
        } else if option == "--config"
            && let Some(name) = iter.next()
        {
            out.push(option.clone());
            out.push(name.clone());
        }
    }
    out
}

fn options_set(options: &[String], name: &str) -> bool {
    options
        .iter()
        .any(|token| sets_flag(token.trim_start_matches(['"', '\'']), name))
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

#[inline]
pub fn configure(policy: BazelRcPolicy) {
    drop(CURRENT.set(policy));
}

#[inline]
pub fn configure_real(workspace: &Path) {
    configure_real_in(workspace, None, None);
}

#[inline]
pub fn configure_real_in(
    workspace: &Path,
    lane: Option<slot_pool::Lane>,
    remote: Option<&RemoteSetup<'_>>,
) {
    let mut policy = BazelRcPolicy::real(workspace, lane, remote);
    policy.ensure_nested_shared_dir();
    if let Some(setup) = remote {
        policy.write_nested_remote_rc(!policy.ci && setup.nested_helper.is_some());
    }
    configure(policy);
}

#[must_use]
#[inline]
pub fn read_file(path: &Path) -> Option<String> {
    let bytes = fs::metadata(path).and_then(|metadata| {
        if metadata.is_file() {
            fs::read(path)
        } else {
            Err(Error::new(ErrorKind::InvalidInput, "not a regular file"))
        }
    });
    match bytes {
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

#[must_use]
#[inline]
pub fn current() -> &'static BazelRcPolicy {
    CURRENT.get().unwrap_or(&HERMETIC)
}

#[must_use]
#[inline]
pub fn build_verb_options(bazel_command: &str, user_options: &[String]) -> Vec<String> {
    current().verb_options(bazel_command, user_options)
}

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

#[must_use]
#[inline]
pub fn default_disk_cache(cache: &Path) -> PathBuf {
    cache.join("dx").join("disk-cache")
}

#[must_use]
#[inline]
pub fn repository_caches(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    read_user_rc: bool,
    startup_options: &[String],
    os: Os,
) -> Vec<PathBuf> {
    let lines = dx_rc::load_rc(env_get, workspace, read_file, read_user_rc, startup_options);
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
        .or_else(|| non_empty("USERNAME"))
        .or_else(|| passwd_user(env_get, read_file, os));
    if let Some(user) = found_user {
        let mut bases: Vec<PathBuf> = Vec::new();
        bases.extend(non_empty("TEST_TMPDIR").map(PathBuf::from));
        bases.extend(non_empty("XDG_CACHE_HOME").map(|cache| PathBuf::from(cache).join("bazel")));
        if let Some(home) = dx_host_env::home_path_with(env_get) {
            bases.push(home.join(".cache").join("bazel"));
            bases.push(home.join("Library").join("Caches").join("bazel"));
        }
        bases.push(PathBuf::from("/private/var/tmp"));
        bases.extend(
            non_empty("USERPROFILE")
                .filter(|_| os == Os::Windows)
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

fn passwd_user(
    env_get: &dyn Fn(&str) -> Option<String>,
    read_file: &dyn Fn(&Path) -> Option<String>,
    os: Os,
) -> Option<String> {
    if os == Os::Windows {
        return None;
    }
    let home = dx_host_env::home_path_with(env_get)?;
    read_file(Path::new("/etc/passwd"))?
        .lines()
        .find_map(|entry| {
            let fields: Vec<&str> = entry.split(':').collect();
            match fields.as_slice() {
                [name, _, _, _, _, directory, _] if Path::new(directory) == home => {
                    Some((*name).to_owned())
                }
                _ => None,
            }
        })
}

#[must_use]
#[inline]
pub fn credential_helpers(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    read_user_rc: bool,
    startup_options: &[String],
    options: &[String],
) -> Option<CredentialHelpers> {
    let lines = dx_rc::load_rc(env_get, workspace, read_file, read_user_rc, startup_options);
    let effective = dx_rc::effective_options(&lines, "run", options);
    CredentialHelpers::new(
        workspace,
        flag_values(&effective, CREDENTIAL_HELPER_FLAG),
        last_value(&effective, "--credential_helper_timeout"),
    )
}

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
    let lines = dx_rc::load_rc(env_get, workspace, read_file, read_user_rc, startup_options);
    let effective = dx_rc::effective_options(&lines, "run", options);
    last_value(&effective, "--downloader_config")
        .filter(|value| !value.is_empty())
        .map(|value| import_path(value, workspace))
}

fn last_value<'options>(options: &'options [String], flag: &str) -> Option<&'options str> {
    options
        .iter()
        .enumerate()
        .filter_map(|(index, option)| {
            let next = options.get(index.saturating_add(1)).map(String::as_str);
            flag_value(option, next, flag)
        })
        .next_back()
        .map(unquote)
}

fn registries(lines: &[dx_rc::Line], verb: &str, flags: &[String]) -> Vec<String> {
    let options = dx_rc::effective_options(lines, verb, flags);
    options
        .iter()
        .enumerate()
        .filter_map(|(index, option)| {
            let next = options.get(index.saturating_add(1)).map(String::as_str);
            flag_value(option, next, REGISTRY_FLAG).map(|url| unquote(url).to_owned())
        })
        .collect()
}

#[must_use]
#[inline]
pub fn outside_registry(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    git_ignores: &dyn Fn(&Path) -> bool,
    head: &BazelHead,
    verb: &str,
) -> Option<String> {
    let every = dx_rc::load_rc(env_get, workspace, read_file, true, &head.startup);
    let used = registries(&every, verb, &head.options);
    if used.is_empty() {
        return None;
    }
    let own = dx_rc::own_rc(workspace, read_file, git_ignores);
    let wanted = registries(&own, verb, &[]);
    if used == wanted || (!wanted.is_empty() && used.starts_with(&wanted)) {
        return None;
    }
    let own_files: HashSet<&Path> = own.iter().map(dx_rc::Line::source).collect();
    let adds_registry = |index: usize| {
        let mut others = every.clone();
        drop(others.remove(index));
        registries(&others, verb, &head.options) != used
    };
    let line = every
        .iter()
        .enumerate()
        .filter(|entry| !own_files.contains(entry.1.source()) && adds_registry(entry.0))
        .map(|entry| entry.1)
        .min_by_key(|line| {
            !line
                .tokens()
                .iter()
                .any(|token| sets_flag(token, REGISTRY_FLAG))
        });
    Some(line.map_or_else(
        || "the command line".to_owned(),
        |found| format!("{}:{}", found.source().display(), found.number()),
    ))
}

#[must_use]
#[inline]
pub fn creates_lock(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    head: &BazelHead,
    verb: &str,
) -> bool {
    let lines = dx_rc::load_rc(env_get, workspace, read_file, true, &head.startup);
    let options = dx_rc::effective_options(&lines, verb, &head.options);
    !matches!(
        last_value(&options, "--lockfile_mode"),
        Some("off" | "error")
    )
}

const OVERRIDE_FLAGS: [&str; 3] = [
    "--override_module",
    "--override_repository",
    "--inject_repository",
];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ResolutionPaths {
    pub override_dirs: Vec<PathBuf>,
    pub downloader_configs: Vec<PathBuf>,
}

#[must_use]
#[inline]
pub fn resolution_paths(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    startup_options: &[String],
    options: &[String],
) -> Option<ResolutionPaths> {
    let lines = dx_rc::load_rc(env_get, workspace, read_file, true, startup_options);
    let mut paths = ResolutionPaths::default();
    for tokens in lines.iter().map(dx_rc::Line::tokens).chain([options]) {
        for (index, token) in tokens.iter().enumerate() {
            if sets_flag(token, "--flagfile") {
                return None;
            }
            let next = tokens.get(index.saturating_add(1)).map(String::as_str);
            if flag_value(token, next, REGISTRY_FLAG)
                .is_some_and(|url| unquote(url).starts_with("file:"))
            {
                return None;
            }
            if let Some(value) = OVERRIDE_FLAGS
                .iter()
                .find_map(|flag| flag_value(token, next, flag))
            {
                let (_, dir) = unquote(value).split_once('=')?;
                paths
                    .override_dirs
                    .push(expand_path(dir, env_get, workspace));
            }
            if let Some(value) = flag_value(token, next, "--downloader_config")
                .or_else(|| flag_value(token, next, "--experimental_downloader_config"))
                .map(unquote)
                .filter(|value| !value.is_empty())
            {
                paths.downloader_configs.push(import_path(value, workspace));
            }
        }
    }
    Some(paths)
}

fn expand_path(value: &str, env_get: &dyn Fn(&str) -> Option<String>, workspace: &Path) -> PathBuf {
    let expanded = match (
        value.strip_prefix('~'),
        dx_host_env::home_path_with(env_get),
    ) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
            home.join(rest.trim_start_matches('/'))
        }
        _ => PathBuf::from(value),
    };
    import_path(&expanded.to_string_lossy(), workspace)
}

fn sets_worker_limit(lines: &[dx_rc::Line], command: &str, options: &[String]) -> bool {
    let effective = dx_rc::effective_options(lines, command, options);
    let mut last = None;
    for (index, token) in effective.iter().enumerate() {
        let next = effective.get(index.saturating_add(1)).map(String::as_str);
        if let Some(value) = flag_value(token, next, WORKER_LIMIT_FLAG) {
            last = Some(unquote(value));
        }
    }
    last.is_some_and(|value| value != PRESET_WORKER_LIMIT)
}

fn rc_sets_disk_cache_gc(lines: &[dx_rc::Line]) -> bool {
    dx_rc::any_line_sets(lines, &[GC_MAX_SIZE_FLAG, GC_MAX_AGE_FLAG])
}

fn user_jvm_options(
    lines: &[dx_rc::Line],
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
        .filter(|line| line.is_user_startup())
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

fn rc_min_max_idle_secs(lines: &[dx_rc::Line]) -> Option<u64> {
    let mut least: Option<u64> = None;
    for line in lines.iter().filter(|line| line.is_user_startup()) {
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

#[cfg(test)]
#[path = "rc_tests/mod.rs"]
mod rc_tests;
