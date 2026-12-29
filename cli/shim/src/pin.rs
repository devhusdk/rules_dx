use std::collections::HashMap;
use std::path::Path;

use dx_atomic_fs::path_io::read_if_exists;
use serde::Deserialize;

use dx_error::code::ErrorCode;

use crate::protocol::{EnvGet, LaunchError, utf8_env};

const ENV: &str = dx_env_vars::SHA256;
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

pub(crate) fn from_lock(
    module_file: &Path,
    version: &str,
    asset: &str,
) -> Result<Option<String>, LaunchError> {
    let path = module_file.with_file_name(LOCK);
    let Some(text) =
        read_if_exists(&path).map_err(|error| LaunchError::failure(error.to_string()))?
    else {
        return Ok(None);
    };
    let broken = |cause: String| {
        LaunchError::of(
            ErrorCode::InvalidConfig,
            format!(
                "{}: {cause}; restore it from version control, or delete it and run `bazel mod deps`",
                path.display()
            ),
        )
    };
    let lock: Lock = serde_json::from_slice(&text).map_err(|error| broken(error.to_string()))?;
    let Some(value) = lock
        .facts
        .dx_prebuilt
        .get(version)
        .and_then(|assets| assets.get(asset))
    else {
        return Ok(None);
    };
    parse(value).map(Some).ok_or_else(|| {
        broken(format!(
            "the sha256 of {asset} {version} is '{value}', not 64 hex digits"
        ))
    })
}

pub(crate) fn parse(text: &str) -> Option<String> {
    dx_digest::is_sha256_hex_any_case(text).then(|| text.to_ascii_lowercase())
}
