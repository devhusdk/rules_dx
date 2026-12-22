use crate::discover::{Candidate, Fetch, Registry};
use crate::pins;
use alloc::collections::BTreeMap;
use alloc::collections::BTreeSet;
use core::fmt::Write as _;
use dx_error::DxError;
use std::path::Path;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Scope {
    sets: Vec<String>,
}

impl Scope {
    #[must_use]
    #[inline]
    pub fn covers(&self, branch: &str) -> bool {
        self.sets
            .iter()
            .any(|set| branch == format!("dx-update/{}", slug(set)))
    }
    #[must_use]
    #[inline]
    pub const fn new(sets: Vec<String>) -> Self {
        Self { sets }
    }

    #[must_use]
    #[inline]
    pub fn without<'input>(mut self, sets: impl IntoIterator<Item = &'input str>) -> Self {
        for set in sets {
            self.sets.retain(|kept| kept != set);
        }
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Item {
    pub candidate: Candidate,
    pub registry: Registry,
    pub untagged: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GroupPlan {
    pub branch: String,
    pub items: Vec<Item>,
    pub title: String,
}

#[must_use]
#[inline]
pub fn plan(items: &[Item], by_package: &[String]) -> Vec<GroupPlan> {
    let mut plans: BTreeMap<String, GroupPlan> = BTreeMap::new();
    for item in items {
        let set = &item.candidate.set;
        let (branch, title) = if by_package.contains(set) {
            let package = &item.candidate.package;
            (
                package_branch(set, package),
                format!("Update {set}:{package}"),
            )
        } else {
            (
                format!("dx-update/{}", slug(set)),
                format!("Update {set} dependencies"),
            )
        };
        plans
            .entry(branch.clone())
            .or_insert_with(|| GroupPlan {
                branch,
                items: Vec::new(),
                title,
            })
            .items
            .push(item.clone());
    }
    plans.into_values().collect()
}

#[must_use]
#[inline]
pub fn package_branch(set: &str, package: &str) -> String {
    format!("dx-update/{}--{}", slug(set), slug(package))
}

#[must_use]
#[inline]
pub fn leave_out(plans: &[GroupPlan], open: &[String]) -> Vec<GroupPlan> {
    plans
        .iter()
        .filter_map(|group| {
            let items: Vec<Item> = group
                .items
                .iter()
                .filter(|item| {
                    let own = package_branch(&item.candidate.set, &item.candidate.package);
                    own == group.branch || !open.contains(&own)
                })
                .cloned()
                .collect();
            (!items.is_empty()).then(|| GroupPlan {
                items,
                ..group.clone()
            })
        })
        .collect()
}

#[must_use]
#[inline]
pub fn longest_waiting_first(
    mut groups: Vec<GroupPlan>,
    last_update: &dyn Fn(&GroupPlan) -> Option<i64>,
    day: usize,
) -> Vec<GroupPlan> {
    let Some(turn) = day.checked_rem(groups.len()) else {
        return groups;
    };
    let first = groups.remove(turn);
    groups.sort_by_cached_key(last_update);
    groups.insert(0, first);
    groups
}

fn slug(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                ch
            } else {
                '-'
            }
        })
        .collect()
}

#[must_use]
#[inline]
pub fn change(candidate: &Candidate) -> String {
    format!(
        "{}:{} {} -> {}",
        candidate.set, candidate.package, candidate.current, candidate.latest
    )
}

#[must_use]
#[inline]
pub fn left_out<'input>(failed: impl IntoIterator<Item = &'input Candidate>) -> String {
    let mut lines = String::new();
    for candidate in failed {
        writeln!(lines, "- {}", change(candidate)).unwrap_or_default();
    }
    if lines.is_empty() {
        return lines;
    }
    format!(
        "\nLeft out, because applying or checking them failed; the output of the run says why:\n\n{lines}"
    )
}

#[inline]
pub fn changed_sources(
    plan: &GroupPlan,
    workspace: &Path,
    before: &dyn Fn(&str) -> Result<String, DxError>,
) -> Result<String, DxError> {
    let lines = pin_lines(plan, |package| {
        pins::changed_sources(workspace, package, before).map(|changed| changed.join(", "))
    })?;
    if lines.is_empty() {
        return Ok(lines);
    }
    Ok(format!(
        "\nThe checksums of these downloads come from another source than before:\n\n{lines}"
    ))
}

#[inline]
pub fn digest_sources(
    plan: &GroupPlan,
    workspace: &Path,
    fetch: &dyn Fetch,
) -> Result<String, DxError> {
    let lines = pin_lines(plan, |package| {
        pins::digest_sources(workspace, package, fetch).map(|sources| sources.to_string())
    })?;
    if lines.is_empty() {
        return Ok(lines);
    }
    Ok(format!(
        "\nWhere the digest of each download comes from:\n\n{lines}"
    ))
}

fn pin_lines(
    plan: &GroupPlan,
    note: impl Fn(&str) -> Result<String, DxError>,
) -> Result<String, DxError> {
    let mut lines = String::new();
    for item in &plan.items {
        let cand = &item.candidate;
        if cand.set != pins::SET {
            continue;
        }
        let found = note(&cand.package)?;
        if !found.is_empty() {
            writeln!(lines, "- {}: {found}", change(cand)).unwrap_or_default();
        }
    }
    Ok(lines)
}

#[must_use]
#[inline]
pub fn body(plan: &GroupPlan, numstat: &[(String, u64, u64)]) -> String {
    let mut text = String::new();
    for item in &plan.items {
        let cand = &item.candidate;
        write!(text, "- {}", change(cand)).unwrap_or_default();
        let notes: Vec<String> = [
            item.registry.url(&cand.package),
            cand.published.is_none().then(|| "age unknown".to_owned()),
            cand.prerelease.then(|| "prerelease".to_owned()),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !notes.is_empty() {
            write!(text, " ({})", notes.join(", ")).unwrap_or_default();
        }
        if let (Some(repo), true) = (cand.repo.as_deref(), item.untagged) {
            write!(text, ": [releases](https://github.com/{repo}/releases)").unwrap_or_default();
        } else if let Some(repo) = cand.repo.as_deref() {
            let (old, new) = cand
                .tags
                .clone()
                .unwrap_or_else(|| (cand.current.clone(), cand.latest.clone()));
            write!(
                text,
                ": [compare](https://github.com/{repo}/compare/{old}...{new}), [release](https://github.com/{repo}/releases/tag/{new})"
            ).unwrap_or_default();
        }
        text.push('\n');
    }
    if !numstat.is_empty() {
        text.push_str("\n| Lock file | Added | Removed |\n| --- | --- | --- |\n");
        for entry in numstat {
            writeln!(text, "| {} | {} | {} |", entry.0, entry.1, entry.2).unwrap_or_default();
        }
    }
    text
}

#[must_use]
#[inline]
pub fn pick_tags(listing: &str, package: &str, old: &str, new: &str) -> Option<(String, String)> {
    let tags: BTreeSet<&str> = listing
        .lines()
        .filter_map(|line| line.split_once("refs/tags/").map(|(_, tag)| tag.trim()))
        .collect();
    let name = package.rsplit('/').next().unwrap_or(package);
    let forms: [fn(&str, &str) -> String; 5] = [
        |_, version| version.to_owned(),
        |_, version| format!("v{version}"),
        |tag, version| format!("{tag}@{version}"),
        |tag, version| format!("{tag}-v{version}"),
        |tag, version| format!("{tag}-{version}"),
    ];
    forms.iter().find_map(|form| {
        let (old_tag, new_tag) = (form(name, old), form(name, new));
        (tags.contains(old_tag.as_str()) && tags.contains(new_tag.as_str()))
            .then_some((old_tag, new_tag))
    })
}

#[must_use]
#[inline]
pub fn lock_numstat(text: &str, locks: &[String]) -> Vec<(String, u64, u64)> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let added = parts.next()?.parse().ok()?;
            let removed = parts.next()?.parse().ok()?;
            let file = parts.next()?;
            locks
                .iter()
                .any(|lock| lock == file)
                .then(|| (file.to_owned(), added, removed))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_adopt::dependency_sets::Ecosystem;

    const LISTING: &str = "a\trefs/tags/v1.0.0\nb\trefs/tags/v1.1.0\nc\trefs/tags/pkg@1.0.0\nd\trefs/tags/pkg@1.1.0\n";

    fn cargo_lock() -> &'static str {
        Ecosystem::Cargo.lockfiles()[0].as_str()
    }

    fn resolved() -> &'static str {
        Ecosystem::SwiftPm.lockfiles()[0].as_str()
    }

    fn sets(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn scope_covers_full_sets_only() {
        let scope = Scope::new(sets(&["cargo"]));
        assert!(scope.covers("dx-update/cargo"));
        assert!(!scope.covers("dx-update/npm"));
        assert!(!scope.covers("dx-update/cargo--serde"));
        assert!(!scope.covers("dx-update/all"));
    }

    fn item(set: &str, package: &str, latest: &str, registry: Registry) -> Item {
        Item {
            candidate: Candidate {
                current: "1.0.0".into(),
                latest: latest.into(),
                package: package.into(),
                prerelease: false,
                published: None,
                repo: None,
                set: set.into(),
                tags: None,
            },
            registry,
            untagged: false,
        }
    }

    fn items() -> Vec<Item> {
        vec![
            item("cargo", "serde", "2.0.0", Registry::Crates),
            item("cargo", "anyhow", "1.1.0", Registry::Crates),
            item("bazel", "rules_go", "0.5.0", Registry::Bcr),
        ]
    }

    #[test]
    fn set_groups_share_a_branch() {
        let got = plan(&items(), &[]);
        let names: Vec<_> = got.iter().map(|group| group.branch.as_str()).collect();
        assert_eq!(names, ["dx-update/bazel", "dx-update/cargo"]);
        assert_eq!(got[1].items.len(), 2);
        assert_eq!(got[1].title, "Update cargo dependencies");
    }

    #[test]
    fn every_group_is_first_once_in_as_many_days_as_there_are_groups() {
        let groups = plan(
            &["a", "b", "c", "d"].map(|set| item(set, "pkg", "2.0.0", Registry::Npm)),
            &[],
        );
        let waited = |group: &GroupPlan| match group.branch.as_str() {
            "dx-update/a" => Some(30),
            "dx-update/b" => Some(10),
            "dx-update/d" => Some(20),
            _ => None,
        };
        let orders: Vec<String> = (0..groups.len())
            .map(|day| {
                longest_waiting_first(groups.clone(), &waited, day)
                    .iter()
                    .filter_map(|group| group.branch.strip_prefix("dx-update/"))
                    .collect()
            })
            .collect();
        assert_eq!(orders, ["acbd", "bcda", "cbda", "dcba"]);
        assert_eq!(longest_waiting_first(Vec::new(), &waited, 3), []);
    }

    #[test]
    fn odd_characters_become_dashes() {
        let got = plan(&[item("c++/x", "pkg", "2.0.0", Registry::Npm)], &[]);
        assert_eq!(got[0].branch, "dx-update/c---x");
        assert_eq!(plan(&[], &[]), Vec::<GroupPlan>::new());
    }

    #[test]
    fn a_package_selector_gets_its_own_branch() {
        let got = plan(&items(), &sets(&["bazel"]));
        let names: Vec<_> = got.iter().map(|group| group.branch.as_str()).collect();
        assert_eq!(names, ["dx-update/bazel--rules_go", "dx-update/cargo"]);
        assert_eq!(got[0].title, "Update bazel:rules_go");
        assert_eq!(package_branch("npm", "@s/pkg"), "dx-update/npm---s-pkg");
        assert!(!Scope::new(sets(&["bazel"])).covers("dx-update/bazel--rules_go"));
    }

    #[test]
    fn the_full_set_leaves_out_packages_with_their_own_pull_request() {
        let full = plan(&items(), &[]);
        let open = sets(&["dx-update/bazel--rules_go", "dx-update/cargo--serde"]);
        let got = leave_out(&full, &open);
        let names: Vec<_> = got.iter().map(|group| group.branch.as_str()).collect();
        assert_eq!(names, ["dx-update/cargo"]);
        assert_eq!(got[0].items.len(), 1);
        assert_eq!(got[0].items[0].candidate.package, "anyhow");
        let own = plan(&items(), &sets(&["bazel"]));
        assert_eq!(
            leave_out(&own, &open)[0].branch,
            "dx-update/bazel--rules_go"
        );
    }

    #[test]
    fn body_lists_packages_and_lock_changes() {
        let got = plan(&items()[..1], &[]);
        let text = body(&got[0], &[(cargo_lock().into(), 4, 2)]);
        assert!(text.contains(
            "- cargo:serde 1.0.0 -> 2.0.0 (https://crates.io/crates/serde, age unknown)"
        ));
        assert!(text.contains(&format!("| {} | 4 | 2 |", cargo_lock())));
        assert!(!body(&got[0], &[]).contains("Lock file"));
    }

    #[test]
    fn body_links_compare_and_release_when_the_repo_is_known() {
        let mut one = plan(&[item("npm", "left-pad", "2.0.0", Registry::Npm)], &[]);
        one[0].items[0].candidate.repo = Some("o/left-pad".into());
        assert!(body(&one[0], &[]).contains(
            ": [compare](https://github.com/o/left-pad/compare/1.0.0...2.0.0), [release](https://github.com/o/left-pad/releases/tag/2.0.0)\n"
        ));
        let plain = plan(&[item("npm", "left-pad", "2.0.0", Registry::Npm)], &[]);
        assert!(!body(&plain[0], &[]).contains("compare"));
    }

    #[test]
    fn body_leaves_out_the_link_an_image_does_not_have() {
        let mut one = plan(&[item("containers", "base", "2", Registry::Image)], &[]);
        assert_eq!(
            body(&one[0], &[]),
            "- containers:base 1.0.0 -> 2 (age unknown)\n"
        );
        one[0].items[0].candidate.published = Some("2026-01-14".into());
        assert_eq!(body(&one[0], &[]), "- containers:base 1.0.0 -> 2\n");
    }

    #[test]
    fn body_uses_the_tags_when_set() {
        let mut one = plan(
            &[item("go", "github.com/o/r/sub", "2.0.0", Registry::Npm)],
            &[],
        );
        one[0].items[0].candidate.repo = Some("o/r".into());
        one[0].items[0].candidate.tags = Some(("sub/v1.0.0".into(), "sub/v2.0.0".into()));
        assert!(body(&one[0], &[]).contains(
            "[compare](https://github.com/o/r/compare/sub/v1.0.0...sub/v2.0.0), [release](https://github.com/o/r/releases/tag/sub/v2.0.0)\n"
        ));
    }

    #[test]
    fn body_marks_prereleases() {
        let mut one = items()[..1].to_vec();
        one[0].candidate.prerelease = true;
        let got = plan(&one, &[]);
        assert!(body(&got[0], &[]).contains(", age unknown, prerelease)"));
    }

    #[test]
    fn numstat_keeps_the_locks_sets_own() {
        let (cargo, swift) = (cargo_lock(), format!("ios/{}", resolved()));
        let listing = format!(
            "4\t2\t{cargo}\n10\t1\tsrc/main.rs\n-\t-\timg.lock\n\
            3\t0\tweb/package-lock.json\n2\t1\t{swift}\n"
        );
        let text = listing.as_str();
        let owned = sets(&[cargo, swift.as_str()]);
        assert_eq!(
            lock_numstat(text, &owned),
            vec![(cargo.to_owned(), 4, 2), (swift, 2, 1)]
        );
        assert_eq!(lock_numstat(text, &[]), Vec::<(String, u64, u64)>::new());
    }

    #[test]
    fn picks_the_first_matching_tag_form() {
        let pick = |pkg, old, new| pick_tags(LISTING, pkg, old, new);
        assert_eq!(
            pick("other", "1.0.0", "1.1.0"),
            Some(("v1.0.0".into(), "v1.1.0".into()))
        );
        assert_eq!(
            pick("pkg", "1.0.0", "1.1.0").map(|tags| tags.0),
            Some("v1.0.0".into())
        );
        let scoped = "a\trefs/tags/pkg@1.0.0\nb\trefs/tags/pkg@2.0.0\n";
        assert_eq!(
            pick_tags(scoped, "@s/pkg", "1.0.0", "2.0.0"),
            Some(("pkg@1.0.0".into(), "pkg@2.0.0".into()))
        );
        assert_eq!(pick_tags(LISTING, "pkg", "1.0.0", "3.0.0"), None);
    }

    #[test]
    fn an_untagged_repository_links_releases_only() {
        let mut item = item("npm", "left-pad", "2.0.0", Registry::Crates);
        item.candidate.repo = Some("o/r".into());
        item.untagged = true;
        let plan = GroupPlan {
            branch: "b".into(),
            items: vec![item],
            title: "t".into(),
        };
        let text = body(&plan, &[]);
        assert!(text.contains("[releases](https://github.com/o/r/releases)"));
        assert!(!text.contains("compare"));
    }
}
