use alloc::collections::BTreeMap;
use dx_error::DxError;
use dx_lockfiles::pnpm;

use super::is_npm_git_reference;

use yarn_lock_parser::parse_str;

use crate::locks;
use crate::vuln::LockedPackage;

const YARN_V1_HEADER: &str = "# synthetic\n# yarn lockfile v1\n\n";

fn pnpm_resolution_is_git(resolution: &BTreeMap<String, String>) -> bool {
    let field = |name: &str| resolution.get(name).map_or("", |value| value.trim());
    field("type").eq_ignore_ascii_case("git")
        || !field("commit").is_empty()
        || is_npm_git_reference(field("repo"))
        || is_npm_git_reference(field("tarball"))
}

#[inline]
pub fn parse_pnpm_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    let lock =
        pnpm::lock(text).map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let mut out: Vec<LockedPackage> = lock
        .into_iter()
        .flat_map(|found| found.packages)
        .filter(|package| {
            !package.version.starts_with("link:") && !package.version.starts_with("file:")
        })
        .map(|package| LockedPackage {
            is_git: is_npm_git_reference(&package.version)
                || pnpm_resolution_is_git(&package.resolution),
            ..LockedPackage::new("npm", package.name, package.version)
        })
        .collect();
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
        .any(|descriptor| is_npm_git_reference(descriptor.1))
        || is_npm_git_reference(version)
        || is_npm_git_reference(yarn_resolution_spec(resolved));
    let alias = entry
        .descriptors
        .iter()
        .find_map(|descriptor| yarn_alias_target(descriptor.1))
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

#[inline]
pub fn parse_yarn_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::conflict_free(input)?;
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
