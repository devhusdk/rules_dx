use crate::discover::Candidate;
use crate::pr::GroupPlan;
use dx_semver::Version;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
/// The level type.
pub enum Level {
    /// The major case.
    Major = 2,
    /// The minor case.
    Minor = 1,
    /// The patch case.
    Patch = 0,
}

impl Level {
    #[must_use]
    /// Limit.
    #[inline]
    pub fn limit(text: &str) -> Option<Self> {
        match text {
            "patch" => Some(Self::Patch),
            "minor" => Some(Self::Minor),
            "all" => Some(Self::Major),
            _ => None,
        }
    }
}

fn numbers(version: &str) -> Option<(u64, u64)> {
    let start = version.find(|ch: char| ch.is_ascii_digit())?;
    let tail = version.get(start..)?;
    let end = tail
        .find(|ch: char| !ch.is_ascii_digit() && ch != '.')
        .unwrap_or(tail.len());
    let dotted = tail.get(..end)?.trim_end_matches('.');
    let parsed = Version::parse(dotted).ok()?;
    Some((parsed.major(), parsed.minor()))
}

#[must_use]
/// Level.
#[inline]
pub fn level(current: &str, latest: &str) -> Level {
    let (Some((cur_major, cur_minor)), Some((new_major, new_minor))) =
        (numbers(current), numbers(latest))
    else {
        return Level::Major;
    };
    if cur_major != new_major || (cur_major == 0 && cur_minor != new_minor) {
        Level::Major
    } else if cur_minor != new_minor {
        Level::Minor
    } else {
        Level::Patch
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
/// The policy type.
pub struct Policy {
    /// The allow major field.
    pub allow_major: bool,
    /// The cutoff field.
    pub cutoff: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The skip type.
pub struct Skip {
    /// The candidate field.
    pub candidate: Candidate,
    /// The reason field.
    pub reason: &'static str,
}

/// Filter.
#[inline]
pub fn filter(
    candidates: &[Candidate],
    policy: &Policy,
    urgent: &mut dyn FnMut(&Candidate) -> bool,
) -> (Vec<Candidate>, Vec<Skip>) {
    let mut kept = Vec::new();
    let mut skipped = Vec::new();
    for candidate in candidates {
        let verdict = if !policy.allow_major
            && level(&candidate.current, &candidate.latest) == Level::Major
        {
            Some("major")
        } else if too_new(candidate, policy.cutoff.as_deref()) && !urgent(candidate) {
            Some("too new")
        } else {
            None
        };
        match verdict {
            Some(reason) => skipped.push(Skip {
                candidate: candidate.clone(),
                reason,
            }),
            None => kept.push(candidate.clone()),
        }
    }
    (kept, skipped)
}

fn too_new(candidate: &Candidate, cutoff: Option<&str>) -> bool {
    let (Some(limit), Some(published)) = (cutoff, candidate.published.as_deref()) else {
        return false;
    };
    let Some(date) = published.get(..10) else {
        return false;
    };
    let iso = date.len() == 10
        && date.bytes().enumerate().all(|(index, byte)| {
            if index == 4 || index == 7 {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        });
    iso && date > limit
}

#[must_use]
/// Automerge.
#[inline]
pub fn automerge(limit: Option<Level>, plan: &GroupPlan) -> bool {
    let Some(ceiling) = limit else {
        return false;
    };
    plan.items.iter().all(|item| {
        !item.candidate.prerelease
            && level(&item.candidate.current, &item.candidate.latest) <= ceiling
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Registry;
    use crate::pr::{Item, plan};

    fn candidate(package: &str, current: &str, latest: &str, published: Option<&str>) -> Candidate {
        Candidate {
            set: "cargo".into(),
            package: package.into(),
            current: current.into(),
            latest: latest.into(),
            published: published.map(str::to_owned),
            prerelease: false,
            repo: None,
            tags: None,
        }
    }

    #[test]
    fn sizes_updates() {
        assert_eq!(level("^1.2.0", "2.0.0"), Level::Major);
        assert_eq!(level("0.3", "0.4.1"), Level::Major);
        assert_eq!(level("0.3.1", "0.3.9"), Level::Patch);
        assert_eq!(level("4.12", "4.13.2"), Level::Minor);
        assert_eq!(level("1.2.3", "1.2.4"), Level::Patch);
        assert_eq!(level(">=1,<2", "2.0.0"), Level::Major);
        assert_eq!(level(">=1,<2", "1.4.0"), Level::Minor);
        assert_eq!(level("v1.2.3", "v1.3.0"), Level::Minor);
        assert_eq!(level("latest", "1.0.0"), Level::Major);
        assert_eq!(level("1.0.0", ""), Level::Major);
        assert_eq!(level("1.2", "1.2.0"), Level::Patch);
        assert_eq!(level("1.3.0-rc1", "1.3.0"), Level::Patch);
        assert_eq!(level("1.2.0", "1.3.0-rc1"), Level::Minor);
    }

    #[test]
    fn drops_major_and_new() {
        let all = [
            candidate("a", "1.0.0", "1.0.1", Some("2026-01-01T00:00:00Z")),
            candidate("b", "1.0.0", "1.0.1", None),
            candidate("c", "1.0.0", "2.0.0", None),
            candidate("d", "1.0.0", "1.0.1", Some("2026-02-01")),
            candidate("e", "1.0.0", "1.0.1", Some("soon")),
        ];
        let policy = Policy {
            allow_major: false,
            cutoff: Some("2026-01-31".into()),
        };
        let (kept, skipped) = filter(&all, &policy, &mut |_| false);
        let names: Vec<_> = kept.iter().map(|item| item.package.as_str()).collect();
        assert_eq!(names, ["a", "b", "e"]);
        let why: Vec<_> = skipped.iter().map(|skip| skip.reason).collect();
        assert_eq!(why, ["major", "too new"]);
    }

    #[test]
    fn the_cutoff_day_is_kept_and_majors_can_be_allowed() {
        let all = [
            candidate("a", "1.0.0", "2.0.0", Some("2026-01-31T23:00:00Z")),
            candidate("b", "1.0.0", "1.1.0", Some("2026-02-01T00:00:00Z")),
        ];
        let policy = Policy {
            allow_major: true,
            cutoff: Some("2026-01-31".into()),
        };
        let (kept, skipped) = filter(&all, &policy, &mut |_| false);
        assert_eq!(kept.len(), 1);
        assert_eq!(skipped[0].candidate.package, "b");
    }

    #[test]
    fn an_urgent_candidate_ignores_the_min_age_but_not_the_major_rule() {
        let all = [
            candidate("a", "1.0.0", "1.0.1", Some("2026-02-01")),
            candidate("b", "1.0.0", "1.0.1", Some("2026-02-01")),
            candidate("c", "1.0.0", "2.0.0", Some("2026-02-01")),
        ];
        let policy = Policy {
            allow_major: false,
            cutoff: Some("2026-01-31".into()),
        };
        let mut asked = Vec::new();
        let (kept, skipped) = filter(&all, &policy, &mut |item| {
            asked.push(item.package.clone());
            item.package != "b"
        });
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].package, "a");
        let why: Vec<_> = skipped
            .iter()
            .map(|skip| (skip.candidate.package.as_str(), skip.reason))
            .collect();
        assert_eq!(why, [("b", "too new"), ("c", "major")]);
        assert_eq!(asked, ["a", "b"]);
    }

    #[test]
    fn automerge_checks_every_package() {
        let items: Vec<Item> = [("a", "1.0.0", "1.0.1"), ("b", "1.0.0", "1.2.0")]
            .into_iter()
            .map(|(package, current, latest)| Item {
                candidate: candidate(package, current, latest, None),
                registry: Registry::Crates,
                untagged: false,
            })
            .collect();
        let plans = plan(&items, &[]);
        assert!(!automerge(Some(Level::Patch), &plans[0]));
        assert!(automerge(Some(Level::Minor), &plans[0]));
        assert!(!automerge(None, &plans[0]));
        assert_eq!(Level::limit("all"), Some(Level::Major));
        assert_eq!(Level::limit("none"), None);
    }

    #[test]
    fn a_prerelease_is_never_automerged() {
        let mut pre = candidate("a", "1.0.0", "1.0.1", None);
        pre.prerelease = true;
        let items = vec![Item {
            candidate: pre,
            registry: Registry::Crates,
            untagged: false,
        }];
        let plans = plan(&items, &[]);
        assert!(!automerge(Some(Level::Major), &plans[0]));
    }
}
