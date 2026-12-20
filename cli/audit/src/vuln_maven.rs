use super::{VersionScope, any_scope};
use core::cmp::Ordering;
use mvn_version::ComparableVersion;

const MAX_VERSION_LEN: usize = 256;
const MAX_SCOPE_LEN: usize = 4096;

struct MavenInterval {
    lower: Option<String>,
    lower_inclusive: bool,
    upper: Option<String>,
    upper_inclusive: bool,
}

fn maven_dot_qualifiers_are_dashes(version: &str) -> String {
    let lower = version.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len().saturating_add(4));
    let mut index: usize = 0;
    while let Some(&byte) = bytes.get(index) {
        if byte == b'.'
            && bytes
                .get(index.saturating_add(1))
                .is_some_and(|next| !next.is_ascii_digit())
        {
            let mut after = index.saturating_add(1);
            while bytes
                .get(after)
                .is_some_and(|ahead| !ahead.is_ascii_digit() && *ahead != b'-')
            {
                after = after.saturating_add(1);
            }
            if bytes.get(after).is_none_or(u8::is_ascii_digit) {
                out.push(b'-');
                index = index.saturating_add(1);
                continue;
            }
        }
        out.push(byte);
        index = index.saturating_add(1);
    }
    String::from_utf8(out).unwrap_or_default()
}

fn comparable_maven(version: &str) -> ComparableVersion {
    ComparableVersion::new(maven_dot_qualifiers_are_dashes(version.trim()).as_str())
}

#[must_use]
pub(crate) fn maven_compare(left: &str, right: &str) -> Ordering {
    comparable_maven(left).cmp(&comparable_maven(right))
}

#[must_use]
#[inline]
pub fn maven_version_eq(left: &str, right: &str) -> bool {
    let left_trimmed = left.trim();
    let right_trimmed = right.trim();
    if left_trimmed.is_empty() || right_trimmed.is_empty() {
        return false;
    }
    if left_trimmed.len() > MAX_VERSION_LEN || right_trimmed.len() > MAX_VERSION_LEN {
        return false;
    }
    maven_compare(left_trimmed, right_trimmed) == Ordering::Equal
}

fn maven_interval(
    content: &str,
    lower_inclusive: bool,
    upper_inclusive: bool,
) -> Option<MavenInterval> {
    let parts: Vec<&str> = content.split(',').collect();
    let (lower, upper) = match *parts.as_slice() {
        [single] => {
            let bound = single.trim();
            if bound.is_empty() || !lower_inclusive || !upper_inclusive {
                return None;
            }
            (bound.to_owned(), bound.to_owned())
        }
        [low_raw, high_raw] => {
            let low = low_raw.trim();
            let high = high_raw.trim();
            if low.is_empty() && high.is_empty() {
                return None;
            }
            (low.to_owned(), high.to_owned())
        }
        _ => return None,
    };
    if lower.len() > MAX_VERSION_LEN || upper.len() > MAX_VERSION_LEN {
        return None;
    }
    if !lower.is_empty() && !upper.is_empty() {
        match maven_compare(&lower, &upper) {
            Ordering::Greater => return None,
            Ordering::Equal if !(lower_inclusive && upper_inclusive) => return None,
            Ordering::Less | Ordering::Equal => {}
        }
    }
    Some(MavenInterval {
        lower: maven_bound(&lower),
        lower_inclusive,
        upper: maven_bound(&upper),
        upper_inclusive,
    })
}

fn maven_bound(bound: &str) -> Option<String> {
    if bound.is_empty() {
        None
    } else {
        Some(bound.to_owned())
    }
}

fn maven_intervals(scope: &str) -> Option<Vec<Option<MavenInterval>>> {
    let chars: Vec<char> = scope.chars().collect();
    let mut intervals: Vec<Option<MavenInterval>> = Vec::new();
    let mut index: usize = 0;
    while let Some(&current) = chars.get(index) {
        if current == '[' || current == '(' {
            let mut close_index = index.saturating_add(1);
            while chars
                .get(close_index)
                .is_some_and(|ch| *ch != ']' && *ch != ')')
            {
                close_index = close_index.saturating_add(1);
            }
            let closer = chars.get(close_index)?;
            let content: String = chars
                .get(index.saturating_add(1)..close_index)?
                .iter()
                .collect();
            intervals.push(maven_interval(&content, current == '[', *closer == ']'));
            index = close_index.saturating_add(1);
        } else if current == ',' || current.is_whitespace() {
            index = index.saturating_add(1);
        } else {
            return None;
        }
    }
    if intervals.is_empty() {
        return None;
    }
    Some(intervals)
}

fn interval_matches(interval: &MavenInterval, version: &ComparableVersion) -> bool {
    if let Some(ref lower) = interval.lower {
        match version.cmp(&comparable_maven(lower)) {
            Ordering::Less => return false,
            Ordering::Equal if !interval.lower_inclusive => return false,
            Ordering::Equal | Ordering::Greater => {}
        }
    }
    if let Some(ref upper) = interval.upper {
        match version.cmp(&comparable_maven(upper)) {
            Ordering::Greater => return false,
            Ordering::Equal if !interval.upper_inclusive => return false,
            Ordering::Less | Ordering::Equal => {}
        }
    }
    true
}

#[must_use]
pub(crate) fn maven_assess(scope: &str, version: &str) -> VersionScope {
    let scope_trimmed = scope.trim();
    let version_trimmed = version.trim();
    if scope_trimmed.is_empty() {
        return VersionScope::Unaffected;
    }
    if version_trimmed.is_empty() {
        return VersionScope::Incomplete;
    }
    if scope_trimmed.len() > MAX_SCOPE_LEN || version_trimmed.len() > MAX_VERSION_LEN {
        return VersionScope::Incomplete;
    }
    if !scope_trimmed.contains(['[', '(', ']', ')']) {
        if scope_trimmed.contains(|ch: char| {
            ch.is_whitespace() || matches!(ch, '<' | '>' | '=' | ',' | '*' | '|' | '~' | '^' | '!')
        }) {
            return VersionScope::Incomplete;
        }
        if maven_version_eq(scope_trimmed, version_trimmed) {
            return VersionScope::Affected;
        }
        return VersionScope::Unaffected;
    }
    let Some(intervals) = maven_intervals(scope_trimmed) else {
        return VersionScope::Incomplete;
    };
    let comparable = comparable_maven(version_trimmed);
    any_scope(intervals.iter().map(|interval| match *interval {
        None => VersionScope::Incomplete,
        Some(ref candidate) if interval_matches(candidate, &comparable) => VersionScope::Affected,
        Some(_) => VersionScope::Unaffected,
    }))
}
