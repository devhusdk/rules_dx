use super::{
    Advisory, LockedPackage, PackageSource, UNKNOWN_SEVERITY, Unassessed, UnassessedReason,
    VersionScope, VulnFinding, canonical_severity, family_assess, go_assess, is_version_family,
    maven_assess, normalize_level, nuget_assess, precedence_assess, pypi_assess, ruby_assess,
};
use crate::exception;
use crate::exception::{
    ExceptionProblem, ExceptionTarget, FindingRef, RiskException, cargo_assess, check_expiry,
    npm_assess, validate_exception,
};
use crate::terraform_provider;
use alloc::collections::BTreeMap;
use dx_lockfiles::gemfile_lock::split_platform;

fn version_syntax(set: &str) -> &str {
    dx_ecosystems::Ecosystem::parse(set)
        .and_then(dx_ecosystems::Ecosystem::advisory_family)
        .filter(|family| is_version_family(family))
        .unwrap_or(set)
}

#[must_use]
pub(crate) fn version_assess(set: &str, scope: &str, version: &str) -> VersionScope {
    match version_syntax(set) {
        "cargo" => cargo_assess(scope, version),
        "npm" => npm_assess(scope, version),
        "go" => go_assess(scope, version),
        "maven" => maven_assess(scope, version),
        "nuget" => nuget_assess(scope, version),
        "ruby" => {
            let (bare, platform) = split_platform(version.trim());
            ruby_assess(scope, bare, platform)
        }
        "uv" => pypi_assess(scope, version),
        "cpan" => family_assess("cpan", scope, version),
        family if is_version_family(family) => family_assess(family, scope, version),
        _ => literal_assess(scope, version),
    }
}

fn advisory_assess(set: &str, scope: &str, version: &str) -> VersionScope {
    let assessed = version_assess(set, scope, version);
    let skips_prereleases = matches!(version_syntax(set), "cargo" | "npm");
    if skips_prereleases
        && assessed == VersionScope::Unaffected
        && precedence_assess(scope, version) == VersionScope::Affected
    {
        VersionScope::Affected
    } else {
        assessed
    }
}

fn literal_assess(scope: &str, version: &str) -> VersionScope {
    let scope_trimmed = scope.trim();
    if scope_trimmed.is_empty() {
        return VersionScope::Unaffected;
    }
    if scope_trimmed == "*" {
        return VersionScope::Affected;
    }
    let exact = scope_trimmed
        .strip_prefix("==")
        .or_else(|| scope_trimmed.strip_prefix('='))
        .unwrap_or(scope_trimmed)
        .trim();
    if exact.is_empty()
        || exact.contains(|ch: char| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '<' | '>' | '=' | '!' | '~' | '^' | ',' | '|' | '*' | '[' | ']' | '(' | ')'
                )
        })
    {
        return VersionScope::Incomplete;
    }
    if exact == version.trim() {
        VersionScope::Affected
    } else {
        VersionScope::Unaffected
    }
}

#[must_use]
#[inline]
pub fn exact_scope(set: &str, version: &str) -> String {
    let version_trimmed = version.trim();
    if version_trimmed.is_empty() {
        return "*".to_owned();
    }
    match version_syntax(set) {
        "nuget" | "maven" => version_trimmed.to_owned(),
        "cargo" | "go" => format!(
            "={}",
            version_trimmed.split('+').next().unwrap_or(version_trimmed)
        ),
        "npm" | "ruby" | "uv" | "cpan" => format!("={version_trimmed}"),
        family if is_version_family(family) => format!("={version_trimmed}"),
        _ => version_trimmed.to_owned(),
    }
}

#[must_use]
pub(crate) fn version_affected(set: &str, scope: &str, version: &str) -> bool {
    version_assess(set, scope, version) == VersionScope::Affected
}

fn affects(advisory: &Advisory, version: &str) -> bool {
    advisory_assess(&advisory.set, &advisory.versions, version) == VersionScope::Affected
}

#[must_use]
#[inline]
pub fn fixes_advisory(advisories: &[Advisory], package: &str, current: &str, latest: &str) -> bool {
    advisories.iter().any(|advisory| {
        !advisory.id.trim().is_empty()
            && same_package(&advisory.set, &advisory.package, package)
            && affects(advisory, current)
            && !affects(advisory, latest)
    })
}

#[must_use]
#[inline]
pub fn package_identity(set: &str, name: &str) -> String {
    if is_nuget_set(set) {
        name.trim().to_lowercase()
    } else if set == "uv" {
        dx_ecosystems::pep503_name(name)
    } else if set == terraform_provider::SET {
        terraform_provider::address(name)
    } else {
        name.to_owned()
    }
}

fn is_nuget_set(set: &str) -> bool {
    set == "nuget" || set.starts_with("nuget-")
}

fn matchable_identity(set: &str, name: &str) -> Option<String> {
    let unnamed = (is_nuget_set(set) || set == "uv") && name.trim().is_empty();
    (!unnamed).then(|| package_identity(set, name))
}

#[must_use]
pub(crate) fn same_package(set: &str, left: &str, right: &str) -> bool {
    match (
        matchable_identity(set, left),
        matchable_identity(set, right),
    ) {
        (Some(left_identity), Some(right_identity)) => left_identity == right_identity,
        _ => false,
    }
}

type AdvisoryIndex<'adv> = BTreeMap<(&'adv str, String), Vec<&'adv Advisory>>;

fn index_advisories<'adv>(
    advisories: impl IntoIterator<Item = &'adv Advisory>,
) -> AdvisoryIndex<'adv> {
    let mut index = AdvisoryIndex::new();
    for advisory in advisories {
        if advisory.id.trim().is_empty() {
            continue;
        }
        if let Some(identity) = matchable_identity(&advisory.set, &advisory.package) {
            index
                .entry((advisory.set.as_str(), identity))
                .or_default()
                .push(advisory);
        }
    }
    index
}

fn pins_content(revision: &str) -> bool {
    let is_commit =
        matches!(revision.len(), 40 | 64) && revision.bytes().all(|byte| byte.is_ascii_hexdigit());
    let is_hash = ["sha1", "sha256", "sha384", "sha512"].iter().any(|kind| {
        revision
            .strip_prefix(kind)
            .is_some_and(|rest| rest.starts_with(['-', ':']))
    });
    is_commit || is_hash
}

#[must_use]
#[inline]
pub fn match_packages<'adv>(
    packages: &[LockedPackage],
    advisories: impl IntoIterator<Item = &'adv Advisory>,
) -> (Vec<VulnFinding>, Vec<Unassessed>) {
    let index = index_advisories(advisories);
    let mut findings = Vec::new();
    let mut unassessed = Vec::new();
    for package in packages {
        if package.source != PackageSource::Registry {
            let revision = package
                .revision
                .clone()
                .or_else(|| Some(package.displayed_version()))
                .filter(|revision| !revision.is_empty());
            let source = if package.revision.as_deref().is_some_and(pins_content) {
                package.source.without_query()
            } else {
                package.source.clone()
            };
            unassessed.push(Unassessed {
                package: package.name.clone(),
                reason: UnassessedReason::Source(source),
                revision,
                set: package.set.clone(),
            });
            continue;
        }
        let matching = matchable_identity(&package.set, &package.name)
            .and_then(|identity| index.get(&(package.set.as_str(), identity)));
        for &advisory in matching.into_iter().flatten() {
            let scope = if package.set == "ruby" {
                ruby_assess(
                    &advisory.versions,
                    &package.version,
                    package.platform.as_deref(),
                )
            } else {
                advisory_assess(&package.set, &advisory.versions, &package.version)
            };
            match scope {
                VersionScope::Unaffected => continue,
                VersionScope::Incomplete => {
                    unassessed.push(Unassessed {
                        package: package.name.clone(),
                        reason: UnassessedReason::VersionSyntax,
                        revision: None,
                        set: package.set.clone(),
                    });
                    continue;
                }
                VersionScope::Affected => {}
            }
            let severity = canonical_severity(&advisory.severity);
            findings.push(VulnFinding {
                advisory: advisory.id.clone(),
                aliases: advisory.aliases.clone(),
                fixed: advisory.fixed.clone(),
                kind: advisory.kind,
                level: normalize_level(&severity),
                package: package.name.clone(),
                set: package.set.clone(),
                severity,
                version: package.displayed_version(),
            });
        }
    }
    merge_aliases(&mut findings);
    unassessed.sort_by(|left, right| {
        (&left.set, &left.package, &left.reason, &left.revision).cmp(&(
            &right.set,
            &right.package,
            &right.reason,
            &right.revision,
        ))
    });
    unassessed.dedup();
    (findings, unassessed)
}

fn merge_aliases(findings: &mut Vec<VulnFinding>) {
    fn preference(finding: &VulnFinding) -> (&str, &str, bool, &str, &str) {
        (
            &finding.set,
            &finding.package,
            finding.severity == UNKNOWN_SEVERITY,
            &finding.advisory,
            &finding.version,
        )
    }
    findings.sort_by(|left, right| preference(left).cmp(&preference(right)));
    let mut merged: Vec<VulnFinding> = Vec::new();
    for mut finding in core::mem::take(findings) {
        let mut linked = None;
        let mut index = 0;
        while let Some(kept) = merged.get(index) {
            if !kept.same_vulnerability(&finding) {
                index += 1;
            } else if let Some(first) = linked {
                let bridged = merged.remove(index);
                if let Some(target) = merged.get_mut::<usize>(first) {
                    target.absorb(bridged);
                }
            } else {
                linked = Some(index);
                index += 1;
            }
        }
        if let Some(target) = linked.and_then(|first| merged.get_mut(first)) {
            target.absorb(finding);
        } else {
            finding.aliases.sort();
            finding.aliases.dedup();
            finding.aliases.retain(|alias| *alias != finding.advisory);
            merged.push(finding);
        }
    }
    merged.sort_by(|left, right| preference(left).cmp(&preference(right)));
    *findings = merged;
}

#[must_use]
#[inline]
pub fn apply_exceptions(
    findings: &[VulnFinding],
    exceptions: &[RiskException],
    today: &str,
) -> (Vec<VulnFinding>, Vec<ExceptionProblem>) {
    let mut problems = Vec::new();
    let mut valid: Vec<&RiskException> = Vec::new();
    for exception in exceptions {
        match validate_exception(exception, today) {
            Ok(()) => valid.push(exception),
            Err(problem) => problems.push(problem),
        }
    }
    let finding_refs: Vec<FindingRef> = findings
        .iter()
        .flat_map(|finding| {
            core::iter::once(&finding.advisory)
                .chain(&finding.aliases)
                .map(|advisory| FindingRef {
                    advisory: advisory.clone(),
                    package: package_identity(&finding.set, &finding.package),
                })
        })
        .collect();
    let mut active: Vec<&RiskException> = Vec::new();
    for exception in valid {
        let mut canonical = exception.clone();
        if let ExceptionTarget::Set(set) = &exception.target {
            canonical.package = package_identity(set, &exception.package);
        }
        match exception::check_applies(&canonical, &finding_refs) {
            Ok(()) => active.push(exception),
            Err(problem) => problems.push(problem),
        }
    }
    let unexempted: Vec<VulnFinding> = findings
        .iter()
        .filter(|finding| {
            !active.iter().any(|exception| {
                finding.is_named(&exception.advisory)
                    && same_package(&finding.set, &exception.package, &finding.package)
                    && version_affected(&finding.set, &exception.versions, &finding.version)
                    && check_expiry(&exception.expires, today).is_ok()
            })
        })
        .cloned()
        .collect();
    (unexempted, problems)
}
