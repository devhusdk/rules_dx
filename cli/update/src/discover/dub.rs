use dx_error::DxError;

use super::{Candidate, Fetch, Findings, LookupError, release_cmp, wanted};
use alloc::collections::BTreeMap;
use core::cmp::Ordering;
use dx_lockfiles::dub::Selection;

pub const DEFAULT_BASE: &str = "https://code.dlang.org";

#[inline]
pub fn outdated(
    set: &str,
    locks: &[BTreeMap<String, Selection>],
    only: &[String],
    prereleases: bool,
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let mut found = Findings::default();
    for selections in locks {
        for (name, current) in pinned(selections) {
            if !wanted(only, &name) {
                continue;
            }
            let url = format!("{base}/api/packages/{name}/latest");
            let latest = match fetch.get(&url).and_then(|body| latest(&body)) {
                Ok(latest) => latest,
                Err(reason) => {
                    found.errors.push(LookupError {
                        location: None,
                        package: name,
                        reason: reason.to_string(),
                        set: set.to_owned(),
                    });
                    continue;
                }
            };
            let prerelease = latest.contains('-');
            if (prereleases || !prerelease) && release_cmp(&latest, &current) == Ordering::Greater {
                found.candidates.push(Candidate {
                    current,
                    latest,
                    package: name,
                    prerelease,
                    published: None,
                    repo: None,
                    set: set.to_owned(),
                    tags: None,
                });
            }
        }
    }
    found
}

fn pinned(selections: &BTreeMap<String, Selection>) -> impl Iterator<Item = (String, String)> {
    selections
        .iter()
        .filter_map(|(name, selection)| match *selection {
            Selection::Version(ref version)
                if version.starts_with(|ch: char| ch.is_ascii_digit()) =>
            {
                Some((name.clone(), version.clone()))
            }
            Selection::Path | Selection::Repository(_) | Selection::Version(_) => None,
        })
}

fn latest(body: &str) -> Result<String, DxError> {
    serde_json::from_str::<String>(body.trim())
        .map_err(|error| DxError::failure(format!("no version: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locks() -> [BTreeMap<String, Selection>; 1] {
        [dx_lockfiles::dub::selections(SELECTIONS).expect("selections")]
    }

    const SELECTIONS: &str = r#"{"fileVersion":1,"versions":{"semver":"0.8.0","vibe-d":"0.9.0","current":"1.0.0","branch":"~master","near":{"path":"../near"},"forked":{"version":"0123abc","repository":"git+https://example.com/forked.git"},"beta":"1.0.0"}}"#;

    fn api(url: &str) -> Result<String, DxError> {
        let name = url
            .strip_prefix("https://code.dlang.org/api/packages/")
            .and_then(|rest| rest.strip_suffix("/latest"))
            .unwrap_or(url);
        Ok(match name {
            "semver" => r#""0.9.1""#,
            "vibe-d" => r#""0.9.0""#,
            "current" => r#""1.0.0""#,
            "beta" => r#""2.0.0-beta.1""#,
            _ => return Err(DxError::failure(format!("unexpected lookup {name}"))),
        }
        .to_owned())
    }

    #[test]
    fn lists_newer_releases_and_skips_branch_pins() {
        let found = outdated("dub", &locks(), &[], false, DEFAULT_BASE, &api);
        let listed: Vec<_> = found
            .candidates
            .iter()
            .map(|ch| (ch.package.as_str(), ch.current.as_str(), ch.latest.as_str()))
            .collect();
        assert_eq!(listed, [("semver", "0.8.0", "0.9.1")]);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn prereleases_need_the_flag() {
        let only = ["beta".to_owned()];
        assert_eq!(
            outdated("dub", &locks(), &only, false, DEFAULT_BASE, &api).candidates,
            Vec::<Candidate>::new()
        );
        let found = outdated("dub", &locks(), &only, true, DEFAULT_BASE, &api);
        assert!(found.candidates[0].prerelease);
    }
}
