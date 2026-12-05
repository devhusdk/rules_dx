use crate::locks;
use crate::locks::indent_of;
use crate::vuln::LockedPackage;
use dx_error::DxError;

/// Parse cpanfile snapshot.
#[inline]
pub fn parse_cpanfile_snapshot(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let mut in_distributions = false;
    let mut out = Vec::new();
    for raw in text.lines() {
        if raw.trim().is_empty() || raw.starts_with('#') {
            continue;
        }
        if indent_of(raw) == 0 {
            in_distributions = raw.trim() == "DISTRIBUTIONS";
            continue;
        }
        if in_distributions && indent_of(raw) == 2 {
            let (name, version) = split_distribution(raw.trim()).ok_or_else(|| {
                DxError::failure(format!("invalid lock distribution: {}", raw.trim()))
            })?;
            out.push(LockedPackage::new("cpan", name, version));
        }
    }
    if out.is_empty() {
        return Err(DxError::failure(
            "invalid lock: missing DISTRIBUTIONS entries",
        ));
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    out.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
    Ok(out)
}

fn split_distribution(entry: &str) -> Option<(String, String)> {
    let at = entry.rmatch_indices('-').find_map(|(index, _)| {
        let numeric = entry.get(index.saturating_add(1)..).is_some_and(|tail| {
            tail.trim_start_matches('v')
                .starts_with(|ch: char| ch.is_ascii_digit())
        });
        (index > 0 && numeric).then_some(index)
    })?;
    Some((
        entry.get(..at)?.to_owned(),
        entry.get(at.saturating_add(1)..)?.to_owned(),
    ))
}
