use dx_digest::sha256_hex;

use crate::config::flag_pairs;
use crate::proto::Digest;

const DOMAIN: &str = "dx-affected-baseline";

// Flags that only say where caches live, how large they may grow or how the
// run reaches them. None changes what a target builds to, and CI derives some
// from the runner (free disk, RAM), so keying on them would turn every runner
// difference into a full run.
const TRANSPORT_FLAGS: [&str; 53] = [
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
    "experimental_remote_analysis",
    "experimental_remote_cache",
    "experimental_remote_capture",
    "experimental_remote_discard",
    "experimental_remote_downloader",
    "experimental_remote_execution_keepalive",
    "experimental_remote_failure",
    "experimental_remote_include_extraction",
    "experimental_remote_output_service",
    "experimental_remote_repo_contents_cache",
    "experimental_remote_require_cached",
    "experimental_total_worker_memory_limit_mb",
    "google_",
    "invocation_id",
    "jobs",
    "keep_going",
    "local_resources",
    "profile",
    "progress_",
    "remote_accept_cached",
    "remote_analysis",
    "remote_build_event_upload",
    "remote_bytestream_uri_prefix",
    "remote_cache",
    "remote_download",
    "remote_exec",
    "remote_grpc",
    "remote_header",
    "remote_local_fallback",
    "remote_max_",
    "remote_output_checker",
    "remote_print_execution_messages",
    "remote_proxy",
    "remote_result_cache_priority",
    "remote_retr",
    "remote_timeout",
    "remote_upload_local_results",
    "remote_verify_downloads",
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
pub fn reruns_every_test(options: &[String]) -> Option<&'static str> {
    let options: Vec<String> = options
        .iter()
        .map(|token| match token.as_str() {
            "-t" => "--cache_test_results".to_owned(),
            "-t-" => "--nocache_test_results".to_owned(),
            _ => token.clone(),
        })
        .collect();
    let pairs = flag_pairs(&options);
    let cache = pairs
        .iter()
        .rev()
        .find_map(|(name, value)| match name.as_str() {
            "nocache_test_results" => Some("no".to_owned()),
            "cache_test_results" => Some(
                value
                    .as_deref()
                    .map_or_else(|| "yes".to_owned(), str::to_ascii_lowercase),
            ),
            _ => None,
        });
    match cache.as_deref() {
        None | Some("auto") => {}
        Some("yes" | "true" | "1" | "y" | "t") => return None,
        Some(_) => return Some("--cache_test_results=no reruns every test"),
    }
    let mut repeated = false;
    for (_, value) in pairs
        .iter()
        .rev()
        .filter(|(name, _)| name == "runs_per_test")
    {
        let value = value.as_deref().unwrap_or_default();
        let (pattern, count) = value
            .rsplit_once('@')
            .map_or((None, value), |(pattern, count)| (Some(pattern), count));
        repeated |= count.trim().parse::<u32>().is_ok_and(|count| count > 1);
        if pattern.is_none() {
            break;
        }
    }
    repeated.then_some("--runs_per_test above 1 reruns every test")
}

#[must_use]
#[inline]
pub fn inherited_env(
    options: &[String],
    get: &dyn Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = flag_pairs(options)
        .into_iter()
        .filter(|(name, _)| {
            matches!(
                name.as_str(),
                "action_env" | "host_action_env" | "repo_env" | "test_env"
            )
        })
        .filter_map(|(_, value)| value.filter(|name| !name.is_empty() && !name.contains('=')))
        .map(|name| {
            let digest = env_digest(get(&name).as_deref());
            (name, digest)
        })
        .collect();
    env.sort();
    env.dedup();
    env
}

#[must_use]
#[inline]
pub fn env_digest(value: Option<&str>) -> String {
    value
        .map(|value| sha256_hex(value.as_bytes()))
        .unwrap_or_default()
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
