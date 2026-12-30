use crate::rc::{BazelRcPolicy, DISK_CACHE_GC_MAX_AGE, DISK_CACHE_GC_MAX_SIZE, default_disk_cache};
use crate::slot_pool;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

mod disk_cache;
mod disk_cache_gc;
mod policy_argv;
mod rc_files;
mod remote_cache_flags;
mod repo_contents_gc;
mod repository_cache;
mod sandbox;
mod slot_resources;

const NESTED_RC: &str = "common --enable_platform_specific_config\nbuild:linux --test_env=DX_NESTED_SHARED=/var/tmp/dx-nested\nbuild:macos --test_env=DX_NESTED_SHARED=/var/tmp/dx-nested\nbuild:windows --test_env=DX_NESTED_SHARED=D:/dx-nested\n";
const SYSTEM_RC: &str = if cfg!(windows) {
    "/programdata\\bazel.bazelrc"
} else {
    "/etc/bazel.bazelrc"
};

const GIB: u64 = 1 << 30;

const LANE: slot_pool::Lane = slot_pool::Lane::new(300, slot_pool::BYTES_PER_SLOT);
const SLOT_MEMORY: Option<u64> = Some(64u64 << 30u32);

struct Machine {
    env: HashMap<&'static str, String>,
    files: HashMap<PathBuf, String>,
}

impl Machine {
    fn policy(&self) -> BazelRcPolicy {
        let mut policy = BazelRcPolicy::from_env(
            &|name| self.env.get(name).cloned(),
            Path::new("/ws"),
            &|path| self.files.get(path).cloned(),
        );
        policy.sandbox_base = None;
        policy
    }

    fn env(mut self, name: &'static str, value: &str) -> Self {
        drop(self.env.insert(name, value.to_owned()));
        self
    }

    fn file(mut self, path: &str, text: &str) -> Self {
        drop(self.files.insert(PathBuf::from(path), text.to_owned()));
        self
    }
    fn local() -> Self {
        let mut env = HashMap::new();
        drop(env.insert("HOME", "/home/u".to_owned()));
        drop(env.insert("XDG_CACHE_HOME", "/xdg".to_owned()));
        drop(env.insert("ProgramData", "/programdata".to_owned()));
        Self {
            env,
            files: HashMap::new(),
        }
    }
}

fn local_cache() -> String {
    default_disk_cache(Path::new("/xdg"))
        .to_string_lossy()
        .into_owned()
}

fn gc_pair() -> [String; 2] {
    [
        format!("--disk_cache_gc_max_size={DISK_CACHE_GC_MAX_SIZE}"),
        format!("--disk_cache_gc_max_age={DISK_CACHE_GC_MAX_AGE}"),
    ]
}

fn cache_and_gc() -> Vec<String> {
    let mut options = vec![format!("--disk_cache={}", local_cache())];
    options.extend(gc_pair());
    options
}

fn ws_policy(text: &str) -> BazelRcPolicy {
    Machine::local().file("/ws/.bazelrc", text).policy()
}
