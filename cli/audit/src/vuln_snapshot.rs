use super::{Advisory, AdvisoryKind, is_version_family};
use crate::terraform_provider::provider_advisories;
use dx_error::DxError;
use osv::schema;
use osv::schema::Ecosystem;
use osv::schema::Event;
use osv::schema::RangeType;

const OPAM_SET: &str = "opam";
const PACKAGIST: &str = "Packagist";

#[inline]
pub fn parse_snapshot(text: &str) -> Result<Vec<Advisory>, DxError> {
    if let Ok(vulns) = serde_json::from_str::<Vec<schema::Vulnerability>>(text) {
        return Ok(project_osv_snapshot(&vulns));
    }
    if let Ok(advisories) = parse_with_unmodelled_ecosystems(text) {
        return Ok(advisories);
    }
    serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid advisory snapshot: {error}")))
}

fn is_packagist_repository(ecosystem: &str) -> bool {
    ecosystem
        .strip_prefix(PACKAGIST)
        .is_some_and(|rest| rest.starts_with(':'))
}

fn parse_with_unmodelled_ecosystems(text: &str) -> serde_json::Result<Vec<Advisory>> {
    let entries: Vec<serde_json::Value> = serde_json::from_str(text)?;
    let mut out = Vec::new();
    for mut entry in entries {
        let opam: Vec<serde_json::Value> = entry
            .get_mut("affected")
            .and_then(serde_json::Value::as_array_mut)
            .map(|affected| {
                for ecosystem in affected
                    .iter_mut()
                    .filter_map(|item| item.pointer_mut("/package/ecosystem"))
                {
                    if ecosystem.as_str().is_some_and(is_packagist_repository) {
                        *ecosystem = serde_json::Value::from(PACKAGIST);
                    }
                }
                let (opam, rest) = std::mem::take(affected).into_iter().partition(|item| {
                    item.pointer("/package/ecosystem")
                        .and_then(serde_json::Value::as_str)
                        == Some(OPAM_SET)
                });
                *affected = rest;
                opam
            })
            .unwrap_or_default();
        let vuln: schema::Vulnerability = serde_json::from_value(entry)?;
        out.extend(project_osv_snapshot(std::slice::from_ref(&vuln)));
        if vuln.withdrawn.is_some() {
            continue;
        }
        for mut item in opam {
            if let Some(ecosystem) = item.pointer_mut("/package/ecosystem") {
                *ecosystem = serde_json::Value::from("GHC");
            }
            let affected: schema::Affected = serde_json::from_value(item)?;
            out.extend(project_osv_affected(&vuln, &affected, OPAM_SET));
        }
    }
    Ok(out)
}

const fn ecosystem_to_set(ecosystem: &Ecosystem) -> Option<&'static str> {
    match *ecosystem {
        Ecosystem::CratesIO => Some("cargo"),
        Ecosystem::Npm => Some("npm"),
        Ecosystem::Go => Some("go"),
        Ecosystem::Maven(_) => Some("maven"),
        Ecosystem::NuGet => Some("nuget"),
        Ecosystem::RubyGems => Some("ruby"),
        Ecosystem::PyPI => Some("uv"),
        Ecosystem::Hex => Some("hex"),
        Ecosystem::Pub => Some("pub"),
        Ecosystem::Packagist => Some("packagist"),
        Ecosystem::Hackage => Some("hackage"),
        Ecosystem::SwiftURL => Some("swifturl"),
        Ecosystem::Julia => Some("julia"),
        Ecosystem::CRAN => Some("cran"),
        _ => None,
    }
}

fn known_severity_word(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "critical" | "high" | "medium" | "low" | "moderate" => Some(trimmed.to_owned()),
        _ => None,
    }
}

pub(crate) fn osv_severity_text(
    vuln: &schema::Vulnerability,
    affected: &schema::Affected,
) -> String {
    if let Some(list) = affected.severity.as_ref() {
        for entry in list {
            if let Some(word) = known_severity_word(&entry.score) {
                return word;
            }
        }
    }
    if let Some(list) = vuln.severity.as_ref() {
        for entry in list {
            if let Some(word) = known_severity_word(&entry.score) {
                return word;
            }
        }
    }
    for value in [
        affected.database_specific.as_ref(),
        affected.ecosystem_specific.as_ref(),
        vuln.database_specific.as_ref(),
    ] {
        if let Some(map) = value.and_then(serde_json::Value::as_object)
            && let Some(score) = map.get("severity").and_then(serde_json::Value::as_str)
            && let Some(word) = known_severity_word(score)
        {
            return word;
        }
    }
    String::new()
}

fn osv_kind(affected: &schema::Affected) -> AdvisoryKind {
    let Some(word) = affected
        .database_specific
        .as_ref()
        .and_then(serde_json::Value::as_object)
        .and_then(|map| map.get("informational"))
        .and_then(serde_json::Value::as_str)
        .map(|word| word.trim().to_ascii_lowercase())
    else {
        return AdvisoryKind::Vulnerability;
    };
    match word.as_str() {
        "unmaintained" => AdvisoryKind::Unmaintained,
        "unsound" => AdvisoryKind::Unsound,
        _ => AdvisoryKind::Notice,
    }
}

pub(crate) fn range_events_to_intervals(
    events: &[Event],
) -> Vec<(Option<String>, Option<String>, bool)> {
    let mut out: Vec<(Option<String>, Option<String>, bool)> = Vec::new();
    let mut open: Option<Option<String>> = None;
    for event in events {
        match *event {
            Event::Introduced(ref version) => {
                if let Some(prev) = open.take() {
                    out.push((prev, None, false));
                }
                let trimmed = version.trim();
                if trimmed == "0" || trimmed.is_empty() {
                    open = Some(None);
                } else {
                    open = Some(Some(trimmed.to_owned()));
                }
            }
            Event::Fixed(ref version) | Event::Limit(ref version) => {
                let upper = version.trim().to_owned();
                if let Some(lower) = open.take() {
                    out.push((lower, Some(upper), false));
                } else {
                    out.push((None, Some(upper), false));
                }
            }
            Event::LastAffected(ref version) => {
                let upper = version.trim().to_owned();
                if let Some(lower) = open.take() {
                    out.push((lower, Some(upper), true));
                } else {
                    out.push((None, Some(upper), true));
                }
            }
            _ => {}
        }
    }
    if let Some(lower) = open.take() {
        out.push((lower, None, false));
    }
    out
}

fn range_scope(lower: Option<&str>, upper: Option<&str>, upper_inclusive: bool) -> String {
    match (lower, upper) {
        (None, None) => "*".to_owned(),
        (None, Some(upper)) => {
            if upper_inclusive {
                format!("<={upper}")
            } else {
                format!("<{upper}")
            }
        }
        (Some(lower), None) => format!(">={lower}"),
        (Some(lower), Some(upper)) => {
            if upper_inclusive {
                format!(">={lower}, <={upper}")
            } else {
                format!(">={lower}, <{upper}")
            }
        }
    }
}

pub(crate) fn interval_to_scope(
    set: &str,
    lower_raw: Option<&String>,
    upper_raw: Option<&String>,
    upper_inclusive: bool,
) -> Option<String> {
    let lower = lower_raw
        .map(|value| value.trim())
        .filter(|value| !value.is_empty());
    let upper = upper_raw
        .map(|value| value.trim())
        .filter(|value| !value.is_empty());
    match set {
        "cargo" | "npm" | "go" | "ruby" | "uv" | "cpan" => {
            Some(range_scope(lower, upper, upper_inclusive))
        }
        _ if is_version_family(set) => Some(range_scope(lower, upper, upper_inclusive)),
        "maven" | "nuget" => match (lower, upper) {
            (None, None) => Some("[0,)".to_owned()),
            (None, Some(upper)) => {
                if upper_inclusive {
                    Some(format!("(,{upper}]"))
                } else {
                    Some(format!("(,{upper})"))
                }
            }
            (Some(lower), None) => Some(format!("[{lower},)")),
            (Some(lower), Some(upper)) => {
                if upper_inclusive {
                    Some(format!("[{lower},{upper}]"))
                } else {
                    Some(format!("[{lower},{upper})"))
                }
            }
        },
        _ => None,
    }
}

fn first_unaffected(affected: &schema::Affected) -> Option<String> {
    affected
        .database_specific
        .as_ref()
        .and_then(|value| value.get("last_known_affected_version_range"))
        .and_then(serde_json::Value::as_str)
        .and_then(|range| range.trim().strip_prefix('<'))
        .filter(|version| !version.starts_with('='))
        .map(|version| version.trim().to_owned())
        .filter(|version| !version.is_empty())
}

fn project_osv_affected(
    vuln: &schema::Vulnerability,
    affected: &schema::Affected,
    set: &str,
) -> Vec<Advisory> {
    let id = vuln.id.trim();
    if id.is_empty() {
        return Vec::new();
    }
    let Some(package) = affected.package.as_ref() else {
        return Vec::new();
    };
    let name = package.name.trim();
    if name.is_empty() {
        return Vec::new();
    }
    let severity = osv_severity_text(vuln, affected);
    let kind = osv_kind(affected);
    let mut fixed: Vec<String> = Vec::new();
    if let Some(ranges) = affected.ranges.as_ref() {
        for range in ranges {
            if matches!(range.range_type, RangeType::Git) {
                continue;
            }
            for event in &range.events {
                if let Event::Fixed(version) = event {
                    let trimmed = version.trim();
                    if !trimmed.is_empty() && !fixed.iter().any(|seen| seen == trimmed) {
                        fixed.push(trimmed.to_owned());
                    }
                }
            }
        }
    }
    let mut scopes: Vec<String> = Vec::new();
    if let Some(versions) = affected.versions.as_ref() {
        for version in versions {
            let trimmed = version.trim();
            if trimmed.is_empty() {
                continue;
            }
            let exact_prefix = matches!(set, "cargo" | "go" | "uv") || is_version_family(set);
            let scope = if exact_prefix && !trimmed.starts_with('=') {
                format!("={trimmed}")
            } else {
                trimmed.to_owned()
            };
            if !scopes.iter().any(|seen| seen == &scope) {
                scopes.push(scope);
            }
        }
    }
    if let Some(ranges) = affected.ranges.as_ref() {
        for range in ranges {
            if matches!(range.range_type, RangeType::Git) {
                continue;
            }
            for (lower, closed, inclusive) in range_events_to_intervals(&range.events) {
                let upper = closed.or_else(|| first_unaffected(affected));
                if let Some(scope) =
                    interval_to_scope(set, lower.as_ref(), upper.as_ref(), inclusive)
                    && !scope.trim().is_empty()
                    && !scopes.iter().any(|seen| seen == &scope)
                {
                    scopes.push(scope);
                }
            }
        }
    }
    scopes
        .into_iter()
        .map(|versions| Advisory {
            aliases: vuln.aliases.clone().unwrap_or_default(),
            fixed: fixed.clone(),
            id: id.to_owned(),
            kind,
            package: name.to_owned(),
            set: set.to_owned(),
            severity: severity.clone(),
            versions,
        })
        .collect()
}

pub(crate) fn project_osv_snapshot(vulns: &[schema::Vulnerability]) -> Vec<Advisory> {
    let mut out = Vec::new();
    for vuln in vulns {
        if vuln.withdrawn.is_some() {
            continue;
        }
        if let Some(entries) = vuln.affected.as_ref() {
            for affected in entries {
                if let Some(set) = affected
                    .package
                    .as_ref()
                    .and_then(|package| ecosystem_to_set(&package.ecosystem))
                {
                    let advisories = project_osv_affected(vuln, affected, set);
                    if set == "go" {
                        out.extend(provider_advisories(&advisories));
                    }
                    out.extend(advisories);
                }
            }
        }
    }
    out
}
