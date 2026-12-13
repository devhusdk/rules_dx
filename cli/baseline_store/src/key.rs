use dx_digest::sha256_hex;

use crate::config::flag_pairs;
use crate::proto::Digest;

const DOMAIN: &str = "dx-affected-baseline";

const TRANSPORT_FLAGS: [&str; 22] = [
    "announce_rc",
    "bes_",
    "build_event_",
    "build_metadata",
    "color",
    "credential_helper",
    "curses",
    "disk_cache",
    "execution_log_",
    "experimental_execution_log",
    "experimental_remote",
    "google_",
    "invocation_id",
    "jobs",
    "keep_going",
    "local_resources",
    "profile",
    "progress_",
    "remote_",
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
    get: &dyn Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = flag_pairs(options)
        .into_iter()
        .filter(|(name, _)| matches!(name.as_str(), "action_env" | "repo_env" | "test_env"))
        .filter_map(|(_, value)| value.filter(|name| !name.is_empty() && !name.contains('=')))
        .map(|name| {
            let value = get(&name).unwrap_or_default();
            (name, value)
        })
        .collect();
    env.sort();
    env.dedup();
    env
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
