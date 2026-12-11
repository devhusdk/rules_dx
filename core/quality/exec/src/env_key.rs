use std::ffi::{OsStr, OsString};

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
