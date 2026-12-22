#[path = "locks_bazel.rs"]
mod locks_bazel;

#[path = "locks_cabal.rs"]
mod locks_cabal;

#[path = "locks_cargo.rs"]
mod locks_cargo;

#[path = "locks_composer.rs"]
mod locks_composer;

#[path = "locks_cpan.rs"]
mod locks_cpan;

#[path = "locks_dub.rs"]
mod locks_dub;

#[path = "locks_fpm.rs"]
mod locks_fpm;

#[path = "locks_hex.rs"]
mod locks_hex;

#[path = "locks_julia.rs"]
mod locks_julia;

#[path = "locks_licenses.rs"]
mod locks_licenses;

#[path = "locks_luarocks.rs"]
mod locks_luarocks;

#[path = "locks_npm.rs"]
mod locks_npm;

#[path = "locks_opam.rs"]
mod locks_opam;

#[path = "locks_paket.rs"]
mod locks_paket;

#[path = "locks_pnpm.rs"]
mod locks_pnpm;

#[path = "locks_pub.rs"]
mod locks_pub;

#[path = "locks_ruby.rs"]
mod locks_ruby;

#[path = "locks_swift.rs"]
mod locks_swift;

#[cfg(test)]
#[path = "locks_tests/mod.rs"]
mod locks_tests;

#[path = "locks_uv.rs"]
mod locks_uv;

use crate::vuln::LockedPackage;
use dx_error::DxError;
use dx_gomod::GoReplacementTarget;

pub use locks_bazel::*;
pub use locks_cabal::*;
pub use locks_cargo::*;
pub use locks_composer::*;
pub use locks_cpan::*;
pub use locks_dub::*;
pub use locks_fpm::*;
pub use locks_hex::*;
pub use locks_julia::*;
pub use locks_licenses::*;
pub use locks_luarocks::*;
pub use locks_npm::*;
pub use locks_opam::*;
pub use locks_paket::*;
pub use locks_pnpm::*;
pub use locks_pub::*;
pub use locks_ruby::*;
pub use locks_swift::*;
pub use locks_uv::*;

#[cfg(test)]
pub(crate) use locks_npm::package_lock_name;
#[cfg(test)]
pub(crate) use locks_paket::split_paket_line;
#[cfg(test)]
pub(crate) use locks_pnpm::{split_pnpm_scoped_fallback, split_pnpm_unscoped_fallback};

#[inline]
pub fn go_locked_packages(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let file = dx_gomod::parse_mod(text).map_err(DxError::failure)?;
    if file.module.is_empty() {
        return Err(DxError::failure("invalid lock: missing module directive"));
    }
    let mut out = Vec::new();
    for requirement in &file.require {
        match file
            .replacement_for(&requirement.module, &requirement.version)
            .map(|replacement| &replacement.target)
        {
            Some(GoReplacementTarget::Module { module, version }) => {
                out.push(LockedPackage::new("go", module, version));
            }
            Some(GoReplacementTarget::FilePath(_) | _) => {}
            None => out.push(LockedPackage::new(
                "go",
                &requirement.module,
                &requirement.version,
            )),
        }
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    out.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
    Ok(out)
}

#[inline]
pub fn parse_maven_install(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = strip_bom(input);
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let artifacts = value
        .get("artifacts")
        .and_then(|json| json.as_object())
        .ok_or_else(|| DxError::failure("invalid lock: missing artifacts"))?;
    let mut out = Vec::new();
    for (key, detail) in artifacts {
        let version = detail
            .get("version")
            .and_then(|json| json.as_str())
            .unwrap_or("")
            .trim();
        if key.trim().is_empty() || version.is_empty() {
            return Err(DxError::failure(format!(
                "invalid lock: artifact {key:?} without a version"
            )));
        }
        out.push(LockedPackage::new("maven", key.as_str(), version));
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    Ok(out)
}

#[inline]
pub fn parse_psgallery_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = strip_bom(input);
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let packages = value
        .get("packages")
        .and_then(|json| json.as_array())
        .ok_or_else(|| DxError::failure("invalid lock: missing packages"))?;
    let mut out = Vec::new();
    for package in packages {
        let field = |key: &str| {
            package
                .get(key)
                .and_then(|json| json.as_str())
                .unwrap_or("")
                .trim()
        };
        let (name, version) = (field("name"), field("version"));
        if name.is_empty() || version.is_empty() {
            return Err(DxError::failure("invalid lock: package without a version"));
        }
        out.push(LockedPackage::new("powershell", name, version));
    }
    sort_unique(&mut out);
    Ok(out)
}

pub(crate) fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

pub(crate) fn conflict_free(input: &str) -> Result<&str, DxError> {
    let text = strip_bom(input);
    text.lines()
        .position(is_conflict_marker)
        .map_or(Ok(text), |index| {
            Err(DxError::failure(format!(
                "invalid lock: line {} is a merge conflict marker",
                index.saturating_add(1)
            )))
        })
}

pub(crate) fn is_conflict_marker(line: &str) -> bool {
    ["<<<<<<<", "|||||||", "=======", ">>>>>>>"]
        .into_iter()
        .filter_map(|marker| line.strip_prefix(marker))
        .any(|rest| rest.is_empty() || rest.starts_with(' '))
}

pub(crate) fn sort_unique(out: &mut Vec<LockedPackage>) {
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    out.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
}

pub(crate) fn indent_of(line: &str) -> usize {
    line.len().saturating_sub(line.trim_start().len())
}

pub(crate) fn split_paren_spec(line: &str) -> Option<(&str, &str)> {
    for (open, _) in line.rmatch_indices('(') {
        let Some((name_part, tail)) = line.split_at_checked(open) else {
            continue;
        };
        let Some(rest) = tail.strip_prefix('(') else {
            continue;
        };
        let Some(close) = rest.find(['(', ')']) else {
            continue;
        };
        let Some((version_part, after)) = rest.split_at_checked(close) else {
            continue;
        };
        if close == 0 || !after.starts_with(')') {
            continue;
        }
        let name = name_part.trim();
        let version = version_part.trim();
        if name.is_empty() || version.is_empty() {
            return None;
        }
        return Some((name, version));
    }
    None
}
