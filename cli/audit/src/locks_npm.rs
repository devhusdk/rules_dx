use crate::locks;
use crate::vuln::LockedPackage;
use dx_error::DxError;
use std::collections;
use std::path::Path;

const PACKAGE_LOCK_VERSION: u64 = 3;

#[must_use]
pub(in crate) fn is_npm_git_reference(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("git+")
        || lower.contains("git://")
        || lower.starts_with("git@")
        || lower.contains("://git@")
    {
        return true;
    }
    for prefix in [
        "github:",
        "gitlab:",
        "bitbucket:",
        "gist:",
        "git://",
        "git+",
    ] {
        if lower.starts_with(prefix) {
            return true;
        }
    }
    if lower.contains("codeload.github.com") || lower.contains("/tarball/") {
        return true;
    }
    let without_fragment = lower.split(['#', '?']).next().unwrap_or(&lower);
    if Path::new(without_fragment)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("git"))
        || without_fragment.contains(".git/")
    {
        return true;
    }
    false
}

pub(in crate) fn package_lock_name(path: &str) -> Option<String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let last = trimmed.rsplit("node_modules/").next()?.trim();
    if last.is_empty() {
        return None;
    }
    if last.starts_with('@') && !last.contains('/') {
        return None;
    }
    if last.contains('/') && !last.starts_with('@') {
        let segment = last.rsplit('/').next()?.trim();
        if segment.is_empty() {
            return None;
        }
        return Some(segment.to_owned());
    }
    if last.contains('/') {
        let parts: Vec<&str> = last.split('/').collect();
        if let &[ref scope, ref name] = parts.as_slice()
            && !scope.is_empty()
            && !name.is_empty()
        {
            return Some(last.to_owned());
        }
        let segment = parts.last()?.trim();
        if segment.is_empty() {
            return None;
        }
        return Some(segment.to_owned());
    }
    Some(last.to_owned())
}

pub(in crate) fn valid_package_name(name: &str) -> bool {
    let unscoped = |part: &str| {
        !part.is_empty()
            && !part.starts_with(['.', '_'])
            && !part.contains(['/', '\\', ' ', '@', ':', '#', '?'])
    };
    match name.strip_prefix('@') {
        Some(rest) => match rest.split_once('/') {
            Some((scope, package)) => unscoped(scope) && unscoped(package),
            None => false,
        },
        None => unscoped(name),
    }
}

pub(in crate) fn package_lock_identity(
    path: &str,
    detail: &serde_json::Map<String, serde_json::Value>,
) -> Result<Option<String>, DxError> {
    match detail.get("name") {
        None => Ok(package_lock_name(path)),
        Some(value) => {
            let name = value
                .as_str()
                .ok_or_else(|| {
                    DxError::failure(format!(
                        "invalid package-lock.json: name of {path} is not a string"
                    ))
                })?
                .trim();
            if !valid_package_name(name) {
                return Err(DxError::failure(format!(
                    "invalid package-lock.json: invalid package name {name:?} for {path}"
                )));
            }
            Ok(Some(name.to_owned()))
        }
    }
}

fn entry_text(
    detail: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    path: &str,
) -> Result<String, DxError> {
    match detail.get(key) {
        None => Ok(String::new()),
        Some(value) => value
            .as_str()
            .map(|text| text.trim().to_owned())
            .ok_or_else(|| {
                DxError::failure(format!(
                    "invalid package-lock.json: {key} of {path} is not a string"
                ))
            }),
    }
}

fn check_package_lock_version(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), DxError> {
    match object
        .get("lockfileVersion")
        .and_then(serde_json::Value::as_u64)
    {
        Some(PACKAGE_LOCK_VERSION) => Ok(()),
        found => Err(DxError::failure(format!(
            "invalid package-lock.json: unsupported lockfileVersion {}; dx reads lockfileVersion {PACKAGE_LOCK_VERSION}",
            found.map_or_else(|| "(missing)".to_owned(), |value| value.to_string())
        ))),
    }
}

/// Parse package lock.
#[inline]
pub fn parse_package_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid package-lock.json: {error}")))?;
    let object = value
        .as_object()
        .ok_or_else(|| DxError::failure("invalid package-lock.json: expected object"))?;
    check_package_lock_version(object)?;
    let mut out = Vec::new();
    if let Some(packages) = object.get("packages") {
        let packages_object = packages.as_object().ok_or_else(|| {
            DxError::failure("invalid package-lock.json: packages is not an object")
        })?;
        let linked: collections::HashSet<&str> = packages_object
            .values()
            .filter_map(|detail| detail.as_object())
            .filter(|detail| {
                detail
                    .get("link")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
            })
            .filter_map(|detail| detail.get("resolved").and_then(|json| json.as_str()))
            .collect();
        for (path, detail) in packages_object {
            if path.trim().is_empty() || linked.contains(path.as_str()) {
                continue;
            }
            let detail_object = detail.as_object().ok_or_else(|| {
                DxError::failure(format!(
                    "invalid package-lock.json: entry {path} is not an object"
                ))
            })?;
            let Some(name) = package_lock_identity(path, detail_object)? else {
                continue;
            };
            if detail_object
                .get("link")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            {
                continue;
            }
            let version = entry_text(detail_object, "version", path)?;
            let resolved = entry_text(detail_object, "resolved", path)?;
            let from = entry_text(detail_object, "from", path)?;
            if version.is_empty() {
                continue;
            }
            if version.starts_with("file:") || version.starts_with("link:") {
                continue;
            }
            if resolved.starts_with("file:") {
                continue;
            }
            let is_git = is_npm_git_reference(&version)
                || is_npm_git_reference(&resolved)
                || is_npm_git_reference(&from);
            out.push(LockedPackage {
                is_git,
                location: Some(path.trim().to_owned()),
                ..LockedPackage::new("npm", name, version)
            });
        }
    }
    out.sort_by(|left, right| {
        (&left.name, &left.version, left.is_git).cmp(&(&right.name, &right.version, right.is_git))
    });
    out.dedup_by(|later, earlier| {
        earlier.name == later.name
            && earlier.version == later.version
            && earlier.is_git == later.is_git
    });
    Ok(out)
}
