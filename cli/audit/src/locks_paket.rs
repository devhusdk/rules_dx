use crate::locks;
use crate::vuln;
use crate::vuln::LockedPackage;
use dx_error::DxError;

#[inline]
pub fn parse_paket_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::conflict_free(input)?;
    let mut out = Vec::new();
    let mut git_section = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = locks::indent_of(line);
        if indent == 0 {
            git_section = match trimmed {
                "NUGET" => Some(false),
                "GIT" => Some(true),
                _ => None,
            };
            continue;
        }
        let Some(is_git) = git_section else {
            continue;
        };
        if indent != 4 {
            continue;
        }
        let (name, version) = split_paket_line(trimmed).ok_or_else(|| {
            DxError::failure(format!("invalid lock: unreadable package line {trimmed:?}"))
        })?;
        out.push(LockedPackage {
            is_git,
            ..LockedPackage::new("nuget", name, version)
        });
    }
    out.sort_by_cached_key(|package| {
        (
            vuln::package_identity("nuget", &package.name),
            package.name.clone(),
            package.version.clone(),
        )
    });
    out.dedup_by(|later, earlier| {
        earlier.is_git == later.is_git
            && earlier.version == later.version
            && vuln::package_identity("nuget", &earlier.name)
                == vuln::package_identity("nuget", &later.name)
    });
    Ok(out)
}

pub(crate) fn split_paket_line(trimmed: &str) -> Option<(String, String)> {
    let package = trimmed
        .split_once(" - ")
        .map_or(trimmed, |(package, _)| package);
    let (name, version) = package.strip_suffix(')')?.split_once(" (")?;
    let malformed = |part: &str| {
        part.is_empty() || part.contains(|c: char| c.is_whitespace() || "():".contains(c))
    };
    if malformed(name) || malformed(version) {
        return None;
    }
    Some((name.to_owned(), version.to_owned()))
}
