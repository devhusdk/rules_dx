use dx_error::DxError;

use super::{Fetch, Findings, Latest, Scope, compare_declared, release_cmp};
use alloc::collections::BTreeMap;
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
    let declared = locks.iter().flat_map(pinned);
    compare_declared(set, declared, Scope::public(only), release_cmp, |name| {
        let version = latest(&fetch.get(&format!("{base}/api/packages/{name}/latest"))?)?;
        let prerelease = version.contains('-');
        Ok((prereleases || !prerelease).then_some(Latest {
            prerelease,
            published: None,
            repo: None,
            version,
        }))
    })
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
            Selection::Path(_) | Selection::Repository { .. } | Selection::Version(_) => None,
        })
}

fn latest(body: &str) -> Result<String, DxError> {
    serde_json::from_str::<String>(body.trim())
        .map_err(|error| DxError::failure(format!("no version: {error}")))
}

#[cfg(test)]
mod tests {
    use super::super::{Candidate, LookupError};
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
