use std::env;
use std::ffi::{OsStr, OsString};

use dx_path::host::Os;

#[derive(Clone, Debug)]
pub struct Env {
    os: Os,
    vars: Vec<(OsString, OsString)>,
}

impl Default for Env {
    #[inline]
    fn default() -> Self {
        Self::from_pairs(host_os(), Vec::<(OsString, OsString)>::new())
    }
}

impl Env {
    #[inline]
    #[must_use]
    pub fn process() -> Self {
        env::vars_os().collect()
    }

    pub(crate) fn from_pairs<K, V>(os: Os, pairs: impl IntoIterator<Item = (K, V)>) -> Self
    where
        K: Into<OsString>,
        V: Into<OsString>,
    {
        Self {
            os,
            vars: pairs
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect(),
        }
    }

    pub(crate) const fn os(&self) -> Os {
        self.os
    }

    #[inline]
    #[must_use]
    pub fn var_os(&self, key: &str) -> Option<&OsStr> {
        self.vars
            .iter()
            .find(|pair| same_key(self.os, &pair.0, key))
            .map(|pair| pair.1.as_os_str())
    }

    #[inline]
    #[must_use]
    pub fn var(&self, key: &str) -> Option<&str> {
        self.var_os(key).and_then(OsStr::to_str)
    }

    pub(crate) fn or_empty(&self, key: &str) -> String {
        self.var(key).unwrap_or_default().to_owned()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&OsStr, &OsStr)> {
        self.vars
            .iter()
            .map(|pair| (pair.0.as_os_str(), pair.1.as_os_str()))
    }
}

impl<K, V> FromIterator<(K, V)> for Env
where
    K: Into<OsString>,
    V: Into<OsString>,
{
    #[inline]
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        Self::from_pairs(host_os(), iter)
    }
}

impl<K, V, const N: usize> From<[(K, V); N]> for Env
where
    K: Into<OsString>,
    V: Into<OsString>,
{
    #[inline]
    fn from(pairs: [(K, V); N]) -> Self {
        pairs.into_iter().collect()
    }
}

fn host_os() -> Os {
    if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::Macos
    } else {
        Os::Linux
    }
}

pub(crate) fn names_match(os: Os, left: &str, right: &str) -> bool {
    match os {
        Os::Windows => left.eq_ignore_ascii_case(right),
        _ => left == right,
    }
}

fn same_key(os: Os, name: &OsStr, key: &str) -> bool {
    match os {
        Os::Windows => name.eq_ignore_ascii_case(key),
        _ => name == key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn var_reads_the_given_pairs_only() {
        let env = Env::from([("DX_ENV_A", "a"), ("DX_ENV_EMPTY", "")]);
        assert_eq!(env.var("DX_ENV_A"), Some("a"));
        assert_eq!(env.var("DX_ENV_EMPTY"), Some(""));
        assert_eq!(env.var("DX_ENV_ABSENT"), None);
    }

    #[test]
    fn windows_keys_ignore_case() {
        let env = Env::from_pairs(Os::Windows, [("DX_ENV_A", "a")]);
        assert_eq!(env.var("dx_env_a"), Some("a"));
        assert_eq!(env.var("DX_ENV_B"), None);
    }

    #[test]
    fn unix_keys_are_case_sensitive() {
        for os in [Os::Linux, Os::Macos] {
            let env = Env::from_pairs(os, [("DX_ENV_A", "a")]);
            assert_eq!(env.var("DX_ENV_A"), Some("a"));
            assert_eq!(env.var("dx_env_a"), None);
        }
    }
}
