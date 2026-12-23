use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::protocol::{EnvGet, LaunchError, utf8_env};

const ENV: &str = "DX_SHA256";
const LOCK: &str = "MODULE.bazel.lock";

#[derive(Default, Deserialize)]
struct Facts {
    #[serde(default, rename = "@@rules_dx+//core:extensions.bzl%dx_prebuilt")]
    dx_prebuilt: HashMap<String, HashMap<String, String>>,
}

#[derive(Deserialize)]
struct Lock {
    #[serde(default)]
    facts: Facts,
}

pub(crate) fn from_env(
    env_get: EnvGet<'_>,
    version: &str,
    asset: &str,
) -> Result<String, LaunchError> {
    let Some(value) = utf8_env(env_get, ENV)? else {
        return Err(LaunchError::usage(format!(
            "DX_VERSION={version} needs {ENV}, the sha256 of {asset}; copy it from dx-sha256sums.txt of that release"
        )));
    };
    parse(&value).ok_or_else(|| {
        LaunchError::usage(format!(
            "{ENV} must be the 64 hex digits of a sha256, got '{value}'"
        ))
    })
}

pub(crate) fn from_lock(module_file: &Path, version: &str, asset: &str) -> Option<String> {
    let text = fs::read_to_string(module_file.with_file_name(LOCK)).ok()?;
    let lock: Lock = serde_json::from_str(&text).ok()?;
    parse(lock.facts.dx_prebuilt.get(version)?.get(asset)?)
}

pub(crate) fn parse(text: &str) -> Option<String> {
    dx_digest::is_sha256_hex_any_case(text).then(|| text.to_ascii_lowercase())
}
