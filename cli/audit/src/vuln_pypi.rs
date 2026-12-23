use crate::vuln::{VersionScope, split_clause};
use core::str::FromStr as _;
use pep440_rs::Version;

fn single_exact_clause(scope: &str) -> bool {
    !scope.contains(',') && scope.starts_with('=')
}

#[must_use]
pub(crate) fn pypi_assess(scope: &str, version: &str) -> VersionScope {
    let scope_trimmed = scope.trim();
    if scope_trimmed.is_empty() {
        return VersionScope::Unaffected;
    }
    if scope_trimmed == "*" {
        return VersionScope::Affected;
    }
    let Ok(locked) = Version::from_str(version.trim()) else {
        return VersionScope::Incomplete;
    };
    let mut affected = true;
    for part in scope_trimmed.split(',') {
        let Some((op, text)) = split_clause(part) else {
            return VersionScope::Incomplete;
        };
        let Ok(bound) = Version::from_str(text) else {
            if single_exact_clause(scope_trimmed) {
                return VersionScope::Unaffected;
            }
            return VersionScope::Incomplete;
        };
        let holds = match op {
            ">=" => locked >= bound,
            "<=" => locked <= bound,
            "!=" => locked != bound,
            ">" => locked > bound,
            "<" => locked < bound,
            _ => locked == bound,
        };
        affected &= holds;
    }
    if affected {
        VersionScope::Affected
    } else {
        VersionScope::Unaffected
    }
}
