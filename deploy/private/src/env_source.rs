use std::env;
use std::ffi::{OsStr, OsString};

#[derive(Clone, Debug, Default)]
pub struct Env {
    vars: Vec<(OsString, OsString)>,
}

impl Env {
    #[inline]
    #[must_use]
    pub fn process() -> Self {
        env::vars_os().collect()
    }

    #[inline]
    #[must_use]
    pub fn var_os(&self, key: &str) -> Option<&OsStr> {
        self.vars
            .iter()
            .find(|pair| same_key(&pair.0, key))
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
        Self {
            vars: iter
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect(),
        }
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

fn same_key(name: &OsStr, key: &str) -> bool {
    if cfg!(windows) {
        name.eq_ignore_ascii_case(key)
    } else {
        name == key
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
        assert_eq!(env.var("dx_env_a").is_some(), cfg!(windows));
    }
}
