use dx_digest::sha256_hex;

use crate::config::{boolean, flag_pairs};
use crate::proto::Digest;

const DOMAIN: &str = "dx-affected-baseline";

// Flags that only say where caches live, how large they may grow or how the
// run reaches them. None changes what a target builds to, and CI derives some
// from the runner (free disk, RAM), so keying on them would turn every runner
// difference into a full run.
const TRANSPORT_FLAGS: [&str; 25] = [
    "announce_rc",
    "bes_",
    "build_event_",
    "build_metadata",
    "color",
    "credential_helper",
    "curses",
    "disk_cache",
    "execution_log_",
    "experimental_disk_cache_gc",
    "experimental_execution_log",
    "experimental_remote",
    "experimental_total_worker_memory_limit_mb",
    "google_",
    "invocation_id",
    "jobs",
    "keep_going",
    "local_resources",
    "profile",
    "progress_",
    "remote_",
    "repo_contents_cache",
    "repository_cache",
    "sandbox_base",
    "tls_",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyParts<'parts> {
    pub baseline: &'parts str,
    pub bazel_version: &'parts str,
    pub env: &'parts [(String, String)],
    pub options: &'parts [String],
    pub workspace: &'parts str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    material: Vec<u8>,
}

fn transport_flag(name: &str) -> bool {
    let bare = name.strip_prefix("no").filter(|rest| {
        TRANSPORT_FLAGS
            .iter()
            .any(|prefix| rest.starts_with(prefix))
    });
    let name = bare.unwrap_or(name);
    TRANSPORT_FLAGS
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

#[must_use]
#[inline]
pub fn keyed_flags(options: &[String]) -> Vec<(String, Option<String>)> {
    flag_pairs(options)
        .into_iter()
        .filter(|(name, _)| !transport_flag(name))
        .collect()
}

#[must_use]
#[inline]
pub fn inherited_env(
    options: &[String],
    bazel_version: &str,
    get: &dyn Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    let pairs = flag_pairs(options);
    let strict_by_default = major_version(bazel_version).is_some_and(|major| major >= 9);
    let loose = !boolean(&pairs, "incompatible_strict_action_env", strict_by_default);
    let host = loose
        .then_some(["PATH", "LD_LIBRARY_PATH"])
        .into_iter()
        .flatten()
        .map(str::to_owned);
    let mut env: Vec<(String, String)> = pairs
        .into_iter()
        .filter(|(name, _)| matches!(name.as_str(), "action_env" | "repo_env" | "test_env"))
        .filter_map(|(_, value)| value.filter(|name| !name.is_empty() && !name.contains('=')))
        .chain(host)
        .map(|name| {
            let value = get(&name).unwrap_or_default();
            (name, value)
        })
        .collect();
    env.sort();
    env.dedup();
    env
}

fn major_version(version: &str) -> Option<u32> {
    let release = version.rsplit('/').next().unwrap_or(version);
    let digits: String = release.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn push_field(material: &mut Vec<u8>, field: &str) {
    material.extend_from_slice(field.len().to_string().as_bytes());
    material.push(b':');
    material.extend_from_slice(field.as_bytes());
}

impl Key {
    #[must_use]
    #[inline]
    pub fn new(parts: &KeyParts<'_>) -> Self {
        let mut material = Vec::new();
        push_field(&mut material, DOMAIN);
        push_field(&mut material, parts.baseline);
        push_field(&mut material, parts.workspace);
        push_field(&mut material, parts.bazel_version);
        for (name, value) in keyed_flags(parts.options) {
            push_field(&mut material, &format!("--{name}"));
            push_field(&mut material, value.as_deref().unwrap_or(""));
        }
        let mut env: Vec<&(String, String)> = parts.env.iter().collect();
        env.sort();
        for (name, value) in env {
            push_field(&mut material, &format!("env {name}"));
            push_field(&mut material, value);
        }
        Self { material }
    }

    #[must_use]
    #[inline]
    pub fn hash(&self) -> String {
        sha256_hex(&self.material)
    }

    pub(crate) fn digest(&self) -> Digest {
        Digest {
            hash: self.hash(),
            size_bytes: i64::try_from(self.material.len()).unwrap_or(i64::MAX),
        }
    }
}
