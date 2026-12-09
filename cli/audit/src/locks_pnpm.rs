use dx_error::DxError;
use regex::Regex;
use std::sync::LazyLock;

use super::is_npm_git_reference;

use yarn_lock_parser::parse_str;

use crate::locks;
use crate::vuln::LockedPackage;
use core::mem;

const PNPM_LOCKFILE_MAJOR: u64 = 9;

const YARN_V1_HEADER: &str = "# synthetic\n# yarn lockfile v1\n\n";

fn pnpm_resolution_is_git(resolution: &yaml_serde::Value) -> bool {
    let Some(mapping) = resolution.as_mapping() else {
        return false;
    };
    let get_str = |key: &str| -> Option<String> {
        mapping.iter().find_map(|(key_value, value)| {
            if key_value.as_str()? == key {
                value.as_str().map(str::to_owned)
            } else {
                None
            }
        })
    };
    if let Some(kind) = get_str("type")
        && kind.trim().eq_ignore_ascii_case("git")
    {
        return true;
    }
    if let Some(commit) = get_str("commit")
        && !commit.trim().is_empty()
    {
        return true;
    }
    if let Some(repo) = get_str("repo")
        && is_npm_git_reference(&repo)
    {
        return true;
    }
    if let Some(tarball) = get_str("tarball")
        && is_npm_git_reference(&tarball)
    {
        return true;
    }
    false
}

fn check_pnpm_lockfile_version(value: &yaml_serde::Value) -> Result<(), DxError> {
    let unsupported = |found: String| {
        DxError::failure(format!(
            "invalid lock: unsupported pnpm lockfileVersion {found}; dx reads lockfileVersion {PNPM_LOCKFILE_MAJOR}.0"
        ))
    };
    let version = match value.get("lockfileVersion") {
        None | Some(&yaml_serde::Value::Null) => return Err(unsupported("(missing)".to_owned())),
        Some(version) => version,
    };
    let major = if let Some(text) = version.as_str() {
        text.trim()
            .split('.')
            .next()
            .and_then(|major| major.parse::<u64>().ok())
    } else {
        version
            .as_f64()
            .filter(|number| number.is_finite() && *number >= 0.0f64)
            .and_then(|number| number.floor().to_string().parse::<u64>().ok())
    };
    if major == Some(PNPM_LOCKFILE_MAJOR) {
        Ok(())
    } else {
        Err(unsupported(format!("{version:?}")))
    }
}

fn resolve_pnpm_key(key: &str, detail: &yaml_serde::Value) -> Result<(String, String), DxError> {
    let unresolved =
        || DxError::failure(format!("invalid lock: cannot resolve package key `{key}`"));
    let detail_str = |field: &str| {
        detail
            .get(field)
            .and_then(yaml_serde::Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let detail_identity = || Some((detail_str("name")?, detail_str("version")?));
    match split_pnpm_key(key).or_else(detail_identity) {
        Some((name, version)) if !name.is_empty() && !version.is_empty() => Ok((name, version)),
        _ => Err(unresolved()),
    }
}

fn pnpm_packages_from_value(
    value: &yaml_serde::Value,
    out: &mut Vec<LockedPackage>,
) -> Result<(), DxError> {
    let packages = match value.get("packages") {
        None | Some(&yaml_serde::Value::Null) => return Ok(()),
        Some(packages) => packages,
    };
    let Some(mapping) = packages.as_mapping() else {
        return Ok(());
    };
    for (key_value, detail) in mapping {
        let key = match key_value.as_str().map(str::trim) {
            Some(key) if !key.is_empty() => key.to_owned(),
            _ => {
                return Err(DxError::failure(format!(
                    "invalid lock: unusable package key {key_value:?}"
                )));
            }
        };
        if key.contains("link:") || key.contains("file:") {
            continue;
        }
        let (name, version) = resolve_pnpm_key(&key, detail)?;
        if version.starts_with("link:") || version.starts_with("file:") {
            continue;
        }
        let is_git = is_npm_git_reference(&version)
            || detail.get("resolution").is_some_and(pnpm_resolution_is_git);
        out.push(LockedPackage {
            is_git,
            ..LockedPackage::new("npm", name, version)
        });
    }
    Ok(())
}

fn split_pnpm_documents(text: &str) -> Vec<String> {
    if !text
        .lines()
        .any(|line| line.trim_start().starts_with("---"))
    {
        return vec![text.to_owned()];
    }
    let mut documents = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        if line.trim() == "---" || line.trim_start().starts_with("--- ") {
            if !current.trim().is_empty() {
                documents.push(mem::take(&mut current));
            }
            continue;
        }
        current.push_str(line);
        current.push('\n');
    }
    if !current.trim().is_empty() {
        documents.push(current);
    }
    if documents.is_empty() {
        documents.push(text.to_owned());
    }
    documents
}

/// Parse pnpm lock.
#[inline]
pub fn parse_pnpm_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let mut parsed_any = false;
    for document in split_pnpm_documents(text) {
        if document.trim().is_empty() {
            continue;
        }
        let value: yaml_serde::Value = yaml_serde::from_str(&document)
            .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
        if value.is_null() {
            continue;
        }
        parsed_any = true;
        if value.get("packages").is_some() {
            check_pnpm_lockfile_version(&value)?;
            pnpm_packages_from_value(&value, &mut out)?;
        } else if value.as_mapping().is_none() {
            return Err(DxError::failure("invalid lock: missing packages"));
        }
    }
    if !parsed_any {
        return Ok(Vec::new());
    }
    if out.is_empty() {
        let single: Result<yaml_serde::Value, _> = yaml_serde::from_str(text);
        if let Ok(value) = single
            && let Some(packages) = value.get("packages")
            && !packages.is_null()
            && packages.as_mapping().is_none()
        {
            return Err(DxError::failure("invalid lock: missing packages"));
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

fn yarn_stanzas(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with([' ', '\t']) {
            out.push(line.to_owned());
        } else if let Some(last) = out.last_mut() {
            last.push('\n');
            last.push_str(line);
        }
    }
    out
}

fn yarn_field_value(line: &str) -> Option<(&str, String)> {
    let body = line.trim_start();
    for key in ["resolution", "resolved", "version"] {
        let Some(rest) = body.strip_prefix(key) else {
            continue;
        };
        let rest_trimmed = match rest.strip_prefix(':') {
            Some(after) => after.trim_start(),
            None if rest.starts_with(char::is_whitespace) => rest.trim_start(),
            None => continue,
        };
        if rest_trimmed.is_empty() {
            continue;
        }
        let value = match rest_trimmed.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next().unwrap_or_default(),
            None => rest_trimmed.split_whitespace().next().unwrap_or_default(),
        };
        return Some((key, value.to_owned()));
    }
    None
}

fn yarn_entry_text(stanza: &str) -> String {
    let mut out = String::from(YARN_V1_HEADER);
    for (index, raw) in stanza.lines().enumerate() {
        let line = raw.trim_end();
        if index == 0 {
            let head = line.trim().trim_end_matches(':');
            if head.contains('@') {
                out.push_str(line);
            } else {
                out.push_str(head);
                out.push_str("@npm:0.0.0:");
            }
        } else if let Some((key, value)) = yarn_field_value(line) {
            out.push_str(
                line.get(..line.len().saturating_sub(line.trim_start().len()))
                    .unwrap_or_default(),
            );
            out.push_str(key);
            out.push_str(" \"");
            out.push_str(&value);
            out.push('"');
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn yarn_is_local_protocol(value: &str) -> bool {
    let value_trimmed = value.trim();
    value_trimmed.starts_with("file:")
        || value_trimmed.starts_with("link:")
        || value_trimmed.starts_with("portal:")
        || value_trimmed.starts_with("workspace:")
        || value_trimmed.contains("@workspace:")
}

fn yarn_entry_package(entry: &yarn_lock_parser::Entry<'_>) -> Option<LockedPackage> {
    let name = entry.name.trim();
    let version = entry.version.trim();
    let resolved = entry.resolved.trim();
    if name.is_empty() || version.is_empty() {
        return None;
    }
    let is_workspace = entry
        .descriptors
        .iter()
        .any(|descriptor| descriptor.1.trim().starts_with("workspace:"));
    if yarn_is_local_protocol(version) || yarn_is_local_protocol(resolved) || is_workspace {
        return None;
    }
    let is_git = entry
        .descriptors
        .iter()
        .any(|descriptor| is_npm_git_reference(&descriptor.1))
        || is_npm_git_reference(version)
        || is_npm_git_reference(yarn_resolution_spec(resolved));
    let alias = entry
        .descriptors
        .iter()
        .find_map(|descriptor| yarn_alias_target(&descriptor.1))
        .filter(|real| real != name);
    let mut package = LockedPackage {
        is_git,
        ..LockedPackage::new("npm", alias.as_deref().unwrap_or(name), version)
    };
    if alias.is_some() {
        package.location = Some(name.to_owned());
    }
    Some(package)
}

fn yarn_resolution_spec(resolved: &str) -> &str {
    if resolved.starts_with("git@") {
        return resolved;
    }
    match resolved.char_indices().skip(1).find(|&(_, ch)| ch == '@') {
        Some((at, _)) => match resolved.split_at_checked(at) {
            Some((name, tail)) if super::locks_npm::valid_package_name(name) => {
                tail.get(1..).unwrap_or(resolved)
            }
            _ => resolved,
        },
        None => resolved,
    }
}

fn yarn_alias_target(range: &str) -> Option<String> {
    let spec = range.trim().strip_prefix("npm:")?;
    let split = spec.char_indices().skip(1).find(|&(_, ch)| ch == '@')?.0;
    let real = spec.get(..split)?;
    super::locks_npm::valid_package_name(real).then(|| real.to_owned())
}

/// Parse yarn lock.
#[inline]
pub fn parse_yarn_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let mut out = Vec::new();
    for stanza in yarn_stanzas(text) {
        let head = stanza.lines().next().unwrap_or_default();
        if head.trim_end().trim_end_matches(':').trim() == "__metadata" {
            continue;
        }
        if !stanza.lines().skip(1).any(|line| {
            yarn_field_value(line).is_some_and(|(key, value)| key == "version" && !value.is_empty())
        }) {
            continue;
        }
        let entry_text = yarn_entry_text(&stanza);
        let lock = parse_str(&entry_text).map_err(|error| {
            DxError::failure(format!(
                "invalid yarn.lock: cannot parse entry {}: {error}",
                head.trim()
            ))
        })?;
        for entry in &lock.entries {
            if let Some(package) = yarn_entry_package(entry) {
                out.push(package);
            }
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

fn scoped_pnpm_re() -> Option<&'static Regex> {
    static RE: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new("^@(?P<scope>[^/]+)/(?P<name>.+)@(?P<version>[^@]+)$").ok());
    RE.as_ref()
}

fn unscoped_pnpm_re() -> Option<&'static Regex> {
    static RE: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new("^(?P<name>.+)@(?P<version>[^@]+)$").ok());
    RE.as_ref()
}

pub(crate) fn split_pnpm_key(key: &str) -> Option<(String, String)> {
    let base = key.split_once('(').map_or(key, |(stem, _)| stem).trim();
    if base.is_empty() {
        return None;
    }
    if base.starts_with('@') {
        if let Some(re) = scoped_pnpm_re() {
            if let Some(caps) = re.captures(base) {
                let scope = caps.name("scope")?.as_str();
                let package = caps.name("name")?.as_str();
                let name = format!("@{scope}/{package}").trim().to_owned();
                let version = caps.name("version")?.as_str().trim().to_owned();
                if !name.is_empty() && !version.is_empty() {
                    return Some((name, version));
                }
                return None;
            }
            return split_pnpm_scoped_fallback(base);
        }
        return split_pnpm_scoped_fallback(base);
    }
    if let Some(re) = unscoped_pnpm_re() {
        if let Some(caps) = re.captures(base) {
            let name = caps.name("name")?.as_str().trim().to_owned();
            let version = caps.name("version")?.as_str().trim().to_owned();
            if !name.is_empty() && !version.is_empty() {
                return Some((name, version));
            }
            return None;
        }
        return None;
    }
    split_pnpm_unscoped_fallback(base)
}

pub(crate) fn split_pnpm_scoped_fallback(base: &str) -> Option<(String, String)> {
    let slash = base.find('/')?;
    let scope = base.get(..slash)?;
    let rest = base.get(slash.saturating_add(1)..)?;
    let at = rest.rfind('@')?;
    let name_base = rest.get(..at)?;
    let version = rest.get(at.saturating_add(1)..)?;
    let name = format!("{scope}/{name_base}").trim().to_owned();
    let version_trimmed = version.trim().to_owned();
    if name.is_empty() || version_trimmed.is_empty() {
        return None;
    }
    Some((name, version_trimmed))
}

pub(crate) fn split_pnpm_unscoped_fallback(base: &str) -> Option<(String, String)> {
    let at = base.rfind('@')?;
    let name = base.get(..at)?.trim().to_owned();
    let version = base.get(at.saturating_add(1)..)?.trim().to_owned();
    if name.is_empty() || version.is_empty() {
        return None;
    }
    Some((name, version))
}
