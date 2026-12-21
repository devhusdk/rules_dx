use crate::env_inputs::env_text;
use crate::runfiles::resolve_runfiles;
use core::fmt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RootPath(String);

impl RootPath {
    #[must_use]
    #[inline]
    pub fn new(text: &str) -> Self {
        Self(text.replace('\\', "/"))
    }

    #[must_use]
    #[inline]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    #[inline]
    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or_default()
    }

    #[must_use]
    #[inline]
    pub fn file_stem(&self) -> &str {
        let name = self.file_name();
        match name.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() => stem,
            _ => name,
        }
    }

    #[must_use]
    #[inline]
    pub fn extension(&self) -> Option<&str> {
        match self.file_name().rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => Some(extension),
            _ => None,
        }
    }

    #[must_use]
    #[inline]
    pub fn parent(&self) -> Option<Self> {
        self.0
            .rsplit_once('/')
            .map(|(parent, _)| Self(parent.to_owned()))
    }

    #[must_use]
    #[inline]
    pub fn join(&self, rel: &str) -> Self {
        Self::new(&format!("{}/{rel}", self.0))
    }

    #[must_use]
    #[inline]
    pub fn ends_with(&self, suffix: &str) -> bool {
        self.0.ends_with(&suffix.replace('\\', "/"))
    }

    #[must_use]
    #[track_caller]
    #[inline]
    pub fn resolve(&self) -> PathBuf {
        resolve_runfiles(&self.0)
    }
}

impl fmt::Display for RootPath {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<str> for RootPath {
    #[inline]
    fn eq(&self, other: &str) -> bool {
        *self == Self::new(other)
    }
}

impl PartialEq<&str> for RootPath {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        *self == Self::new(other)
    }
}

#[must_use]
#[inline]
pub fn parse_rootpaths(text: &str) -> Vec<RootPath> {
    text.split_whitespace().map(RootPath::new).collect()
}

#[must_use]
#[track_caller]
#[inline]
pub fn env_rootpaths(var: &str) -> Vec<RootPath> {
    parse_rootpaths(&env_text(var))
}

#[must_use]
#[track_caller]
#[inline]
pub fn env_rootpath_ending(var: &str, suffix: &str) -> RootPath {
    env_rootpaths(var)
        .into_iter()
        .find(|path| path.ends_with(suffix))
        .unwrap_or_else(|| panic!("{var} lists no file ending in {suffix}"))
}
