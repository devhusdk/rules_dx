use crate::locks;
use crate::locks::{indent_of, split_paren_spec};
use crate::vuln::{LockedPackage, split_gem_lock_version};
use dx_error::DxError;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Source {
    Git,
    Path,
    Registry,
}

#[inline]
pub fn parse_gemfile_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::conflict_free(input)?;
    let mut source: Option<Source> = None;
    let mut in_specs = false;
    let mut saw_section = false;
    let mut out = Vec::new();
    for raw in text.lines() {
        if raw.trim().is_empty() {
            continue;
        }
        let indent = indent_of(raw);
        let trimmed = raw.trim();
        if indent == 0 {
            source = match trimmed {
                "GEM" => {
                    saw_section = true;
                    Some(Source::Registry)
                }
                "GIT" => {
                    saw_section = true;
                    Some(Source::Git)
                }
                "PATH" => {
                    saw_section = true;
                    Some(Source::Path)
                }
                _ => None,
            };
            in_specs = false;
            continue;
        }
        if source.is_none() {
            continue;
        }
        if indent == 2 {
            in_specs = trimmed == "specs:";
            continue;
        }
        if !in_specs || indent != 4 {
            continue;
        }
        let (name, locked) = split_gem_spec(trimmed).ok_or_else(|| {
            DxError::failure(format!("invalid lock: unreadable spec line {trimmed:?}"))
        })?;
        let (version, platform) = split_gem_lock_version(&locked);
        let (version_owned, platform_owned) = (version.to_owned(), platform.map(str::to_owned));
        out.push(LockedPackage {
            is_git: source == Some(Source::Git),
            is_private: source == Some(Source::Path),
            platform: platform_owned,
            ..LockedPackage::new("ruby", name, version_owned)
        });
    }
    if !saw_section {
        return Err(DxError::failure("invalid lock: missing GEM section"));
    }
    out.sort_by(|left, right| {
        (&left.name, &left.version, &left.platform).cmp(&(
            &right.name,
            &right.version,
            &right.platform,
        ))
    });
    out.dedup_by(|later, earlier| {
        earlier.name == later.name
            && earlier.version == later.version
            && earlier.platform == later.platform
    });
    Ok(out)
}

fn split_gem_spec(trimmed: &str) -> Option<(String, String)> {
    let (name, version) = split_paren_spec(trimmed)?;
    if name.contains(char::is_whitespace) || version.contains(char::is_whitespace) {
        return None;
    }
    Some((name.to_owned(), version.to_owned()))
}
