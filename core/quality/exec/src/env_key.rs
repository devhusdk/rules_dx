use std::env::{self, JoinPathsError};
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

pub type Env = Vec<(OsString, OsString)>;

#[must_use]
#[inline]
pub fn is(key: &OsStr, name: &str) -> bool {
    key.to_string_lossy().eq_ignore_ascii_case(name)
}

#[must_use]
#[inline]
pub fn has(env: &[(OsString, OsString)], name: &str) -> bool {
    env.iter().any(|pair| is(&pair.0, name))
}

#[inline]
pub fn set(env: &mut Env, name: &str, value: OsString) {
    env.retain(|pair| !is(&pair.0, name));
    env.push((OsString::from(name), value));
}

#[inline]
pub fn prepend_paths(
    env: &mut Env,
    name: &str,
    dirs: impl IntoIterator<Item = PathBuf>,
) -> Result<(), JoinPathsError> {
    let mut all: Vec<PathBuf> = dirs.into_iter().collect();
    if let Some(pair) = env.iter().find(|pair| is(&pair.0, name)) {
        all.extend(env::split_paths(&pair.1));
    }
    set(env, name, env::join_paths(all)?);
    Ok(())
}
