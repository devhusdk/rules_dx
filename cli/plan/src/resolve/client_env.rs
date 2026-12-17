use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::{self, Write as _};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};

use super::graph_cache::par_map;

const SALT_BYTES: usize = 16;

const MEMORY_KIB: u32 = 4096;

const PASSES: u32 = 1;

const OUTPUT_BYTES: usize = 32;

const WHOLE: &str = "\0whole";

const DOMAIN: &[u8] = b"dx-repo-env\0";

type Memo = HashMap<(String, String), (Option<String>, String)>;

static DIGESTS: LazyLock<Mutex<Memo>> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone, Default, PartialEq, Eq)]
pub struct ClientEnv {
    vars: BTreeMap<String, String>,
}

impl fmt::Debug for ClientEnv {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.vars.keys()).finish()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvSeen {
    digest: String,
    salt: String,
}

impl ClientEnv {
    #[inline]
    #[must_use]
    pub fn host() -> Self {
        Self {
            vars: dx_process_core::bazel_child_env(),
        }
    }

    #[inline]
    #[must_use]
    pub fn new(vars: BTreeMap<String, String>) -> Self {
        Self { vars }
    }

    #[inline]
    #[must_use]
    pub fn reported(self, reports: &[Self]) -> Self {
        if reports.is_empty() {
            return self;
        }
        let names: BTreeSet<&String> = self
            .vars
            .keys()
            .chain(reports.iter().flat_map(|env| env.vars.keys()))
            .collect();
        let vars = names
            .into_iter()
            .filter_map(|name| {
                let values: BTreeSet<Option<&str>> = reports
                    .iter()
                    .map(|env| {
                        env.vars
                            .get(name)
                            .or_else(|| self.vars.get(name))
                            .map(String::as_str)
                    })
                    .collect();
                let value = if values.len() == 1 {
                    values.into_iter().next().flatten().map(str::to_owned)
                } else {
                    let all: Vec<&str> = values
                        .into_iter()
                        .map(|value| value.unwrap_or("\0"))
                        .collect();
                    Some(all.join("\0"))
                };
                value.map(|value| (name.clone(), value))
            })
            .collect();
        Self { vars }
    }

    #[inline]
    #[must_use]
    pub fn from_reported(pairs: Vec<(String, String)>) -> Self {
        Self {
            vars: pairs.into_iter().collect(),
        }
    }

    #[inline]
    #[must_use]
    pub fn var(&self, name: &str) -> Option<String> {
        self.vars.get(name).cloned()
    }

    #[inline]
    #[must_use]
    pub fn seen(&self, salt: Option<&str>) -> EnvSeen {
        let salt = salt.map_or_else(new_salt, str::to_owned);
        let mut whole = String::new();
        for (name, value) in &self.vars {
            whole.push_str(name);
            whole.push('\0');
            whole.push_str(value);
            whole.push('\0');
        }
        EnvSeen {
            digest: env_digest(&salt, WHOLE, Some(&whole)),
            salt,
        }
    }
}

impl EnvSeen {
    #[inline]
    #[must_use]
    pub fn salt(&self) -> &str {
        &self.salt
    }

    #[inline]
    #[must_use]
    pub fn matches(&self, env: &ClientEnv) -> bool {
        env.seen(Some(&self.salt)) == *self
    }
}

pub(crate) fn new_salt() -> String {
    let mut bytes = [0u8; SALT_BYTES];
    if getrandom::fill(&mut bytes).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |at| at.as_nanos());
        return dx_digest::sha256_hex(format!("{nanos}\0{}", std::process::id()).as_bytes())
            .chars()
            .take(SALT_BYTES * 2)
            .collect();
    }
    hex(&bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _written = write!(out, "{byte:02x}");
        out
    })
}

pub(crate) fn env_digests<'name>(
    salt: &str,
    names: impl IntoIterator<Item = &'name str>,
    get: &dyn Fn(&str) -> Option<String>,
) -> BTreeMap<&'name str, String> {
    let wanted: Vec<(&str, Option<String>)> =
        names.into_iter().map(|name| (name, get(name))).collect();
    let digests = par_map(&wanted, |(name, value)| {
        env_digest(salt, name, value.as_deref())
    });
    wanted
        .into_iter()
        .map(|(name, _)| name)
        .zip(digests)
        .collect()
}

fn env_digest(salt: &str, name: &str, value: Option<&str>) -> String {
    let key = (salt.to_owned(), name.to_owned());
    if let Some((known, digest)) = DIGESTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        && known.as_deref() == value
    {
        return digest.clone();
    }
    let mut password = Vec::new();
    match value {
        Some(value) => {
            password.push(1u8);
            password.extend_from_slice(value.as_bytes());
        }
        None => password.push(0u8),
    }
    let mut seasoned = DOMAIN.to_vec();
    seasoned.extend_from_slice(salt.as_bytes());
    seasoned.push(0);
    seasoned.extend_from_slice(name.as_bytes());
    let mut out = [0u8; OUTPUT_BYTES];
    let hashed = Params::new(MEMORY_KIB, PASSES, 1, Some(OUTPUT_BYTES))
        .map(|params| Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
        .and_then(|kdf| kdf.hash_password_into(&password, &seasoned, &mut out));
    let digest = if hashed.is_ok() {
        hex(&out)
    } else {
        seasoned.extend_from_slice(&password);
        dx_digest::sha256_hex(&seasoned)
    };
    drop(
        DIGESTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, (value.map(str::to_owned), digest.clone())),
    );
    digest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_digests_are_salted_and_memory_hard() {
        let get = |name: &str| (name == "TOKEN").then(|| "abc".to_owned());
        let salt = new_salt();
        assert_ne!(salt, new_salt());
        let digests = env_digests(&salt, ["TOKEN", "UNSET"], &get);
        let token = &digests["TOKEN"];
        assert_eq!(env_digests(&salt, ["TOKEN"], &get)["TOKEN"], *token);
        assert_ne!(env_digests(&new_salt(), ["TOKEN"], &get)["TOKEN"], *token);
        assert_ne!(digests["UNSET"], *token);
        for plain in [
            dx_digest::sha256_hex(b"abc"),
            dx_digest::sha256_hex(b"dx-repo-env\0abc"),
        ] {
            assert_ne!(*token, plain);
        }
        let mut seasoned = DOMAIN.to_vec();
        seasoned.extend_from_slice(salt.as_bytes());
        seasoned.extend_from_slice(b"\0TOKEN");
        let mut out = [0u8; OUTPUT_BYTES];
        Argon2::new(
            Algorithm::Argon2id,
            Version::V0x13,
            Params::new(MEMORY_KIB, PASSES, 1, Some(OUTPUT_BYTES)).unwrap(),
        )
        .hash_password_into(b"\x01abc", &seasoned, &mut out)
        .unwrap();
        assert_eq!(*token, hex(&out));
    }

    #[test]
    fn the_whole_env_seen_changes_with_any_var_and_keeps_its_salt() {
        let env = |pairs: &[(&str, &str)]| {
            ClientEnv::new(
                pairs
                    .iter()
                    .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                    .collect(),
            )
        };
        let before = env(&[("A", "1"), ("B", "2")]);
        let seen = before.seen(None);
        assert!(seen.matches(&before));
        assert_eq!(before.seen(Some(seen.salt())), seen);
        assert_ne!(before.seen(None), seen);
        for after in [
            env(&[("A", "1"), ("B", "3")]),
            env(&[("A", "1")]),
            env(&[("A", "1"), ("B", "2"), ("C", "")]),
        ] {
            assert!(!seen.matches(&after), "{after:?}");
        }
    }

    #[test]
    fn a_wrapper_reported_env_wins_over_the_host_and_verbs_that_disagree_all_count() {
        let host = ClientEnv::new(BTreeMap::from([
            ("CC".to_owned(), "gcc".to_owned()),
            ("HOME".to_owned(), "/h".to_owned()),
        ]));
        let pairs = |list: &[(&str, &str)]| {
            ClientEnv::from_reported(
                list.iter()
                    .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                    .collect(),
            )
        };
        let one =
            host.clone()
                .reported(&[pairs(&[("CC", "cc"), ("EXPORTED", "1"), ("CC", "clang")])]);
        assert_eq!(one.var("CC").as_deref(), Some("clang"));
        assert_eq!(one.var("EXPORTED").as_deref(), Some("1"));
        assert_eq!(one.var("HOME").as_deref(), Some("/h"));
        let two = host.clone().reported(&[
            pairs(&[("CC", "clang")]),
            pairs(&[("CC", "gcc"), ("ONLY_TEST", "1")]),
        ]);
        assert_eq!(two.var("CC").as_deref(), Some("clang\0gcc"));
        assert_eq!(two.var("ONLY_TEST").as_deref(), Some("\0\u{0}1"));
        assert_eq!(host.clone().reported(&[]), host);
        assert_eq!(format!("{one:?}"), r#"{"CC", "EXPORTED", "HOME"}"#);
    }
}
