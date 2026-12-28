use dx_adopt::dependency_sets::cabal_manifests;
use dx_error::DxError;
use dx_lockfiles::Pin;
use dx_lockfiles::cabal::Package;

use super::{Fetch, Findings, Latest, Scope, compare_declared, semver_cmp};
use alloc::collections::BTreeSet;
use serde_json::Value;
use std::path::Path;

pub const DEFAULT_BASE: &str = "https://hackage.haskell.org";

const GHC_BOOT_PACKAGES: [&str; 6] = [
    "base",
    "ghc-bignum",
    "ghc-internal",
    "ghc-prim",
    "rts",
    "template-haskell",
];

#[must_use]
#[inline]
pub fn ships_with_ghc(package: &str) -> bool {
    GHC_BOOT_PACKAGES.contains(&package)
}

#[inline]
pub fn outdated(
    set: &str,
    packages: &[Package],
    freezes: &[Vec<Pin>],
    only: &[String],
    base: &str,
    fetch: &dyn Fetch,
) -> Findings {
    let declared: BTreeSet<&str> = packages
        .iter()
        .flat_map(|package| &package.depends)
        .map(|depend| depend.name.as_str())
        .collect();
    let pinned = freezes
        .iter()
        .flatten()
        .filter(|pin| declared.contains(pin.name.as_str()) && !ships_with_ghc(&pin.name))
        .map(|pin| (pin.name.clone(), pin.version.clone()));
    compare_declared(set, pinned, Scope::public(only), semver_cmp, |name| {
        let url = format!("{base}/package/{name}/preferred.json");
        let latest = fetch.get(&url).and_then(|body| newest(&body))?;
        Ok(Some(Latest {
            version: latest,
            published: None,
            prerelease: false,
            repo: None,
        }))
    })
}

#[inline]
pub fn latest_stable(name: &str, base: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let body = fetch.get(&format!("{base}/package/{name}/preferred.json"))?;
    newest(&body)
}

fn newest(body: &str) -> Result<String, DxError> {
    let json: Value =
        serde_json::from_str(body).map_err(|error| DxError::failure(error.to_string()))?;
    json.get("normal-version")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|version| version.as_str())
        .max_by(|first, second| semver_cmp(first, second))
        .map(str::to_owned)
        .ok_or_else(|| DxError::failure("no preferred version"))
}

#[inline]
pub fn cabal_files(workspace: &Path, projects: &[String]) -> Result<Vec<String>, DxError> {
    let mut files = BTreeSet::new();
    for project in projects {
        files.extend(cabal_manifests(workspace, project).map_err(|error| DxError::from(&error))?);
    }
    Ok(files.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Candidate;
    use crate::discover::LookupError;
    use core::slice;
    use dx_ecosystems::Ecosystem;
    use dx_error::Location;
    use dx_lockfiles::{cabal, cabal_freeze};

    const CABAL: &str = "name: demo\nlibrary\n  build-depends: base, safe ==0.3.21, split ==0.2.5\n  -- note, ignored\n  default-language: Haskell2010\n";
    const FREEZE: &str = "constraints: any.base ==4.20.2.0,\n             any.safe ==0.3.21,\n             any.split ==0.2.5,\n             any.text ==2.1.2\nindex-state: hackage.haskell.org 2026-09-30T23:43:34Z\n";

    fn preferred(url: &str) -> Result<String, DxError> {
        let name = url
            .strip_prefix("https://hackage.haskell.org/package/")
            .and_then(|rest| rest.strip_suffix("/preferred.json"))
            .unwrap_or(url);
        Ok(match name {
            "safe" => {
                r#"{"normal-version":["0.3.21","0.3.22","0.3.9"],"deprecated-version":["0.4.0"]}"#
            }
            "split" => r#"{"normal-version":["0.2.5"],"deprecated-version":[]}"#,
            "base" => r#"{"normal-version":["4.20.2.0","4.21.0.0"]}"#,
            _ => return Err(DxError::failure(format!("unexpected lookup {name}"))),
        }
        .to_owned())
    }

    #[test]
    fn lists_declared_packages_behind_the_newest_normal_version() {
        let found = outdated(
            "hs",
            &[cabal::package(CABAL).expect("package")],
            &[cabal_freeze::pins(FREEZE).expect("freeze")],
            &[],
            DEFAULT_BASE,
            &preferred,
        );
        let listed: Vec<_> = found
            .candidates
            .iter()
            .map(|cand| {
                (
                    cand.package.as_str(),
                    cand.current.as_str(),
                    cand.latest.as_str(),
                )
            })
            .collect();
        assert_eq!(listed, [("safe", "0.3.21", "0.3.22")]);
        assert_eq!(found.errors, Vec::<LookupError>::new());
    }

    #[test]
    fn newest_pads_short_versions_and_ranks_a_prerelease_below_its_release() {
        let pick = |body: &str| newest(body).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(pick(r#"{"normal-version":["1.2.0","1.2"]}"#), "1.2");
        assert_eq!(pick(r#"{"normal-version":["1.2","1.2.0"]}"#), "1.2.0");
        assert_eq!(pick(r#"{"normal-version":["1.3.0","1.3.0-rc1"]}"#), "1.3.0");
    }

    #[test]
    fn a_failed_lookup_is_an_error_not_a_candidate() {
        let fail = |_: &str| Err(DxError::failure("offline"));
        let found = outdated(
            "hs",
            &[cabal::package(CABAL).expect("package")],
            &[cabal_freeze::pins(FREEZE).expect("freeze")],
            &["safe".to_owned()],
            DEFAULT_BASE,
            &fail,
        );
        assert_eq!(found.candidates, Vec::<Candidate>::new());
        assert_eq!(found.errors.len(), 1);
    }

    #[test]
    fn cabal_files_lists_the_packages_that_each_project_names_sorted() {
        let dir = dx_test_scratch::tempdir("cabal_files");
        let root = dir.path();
        let project = Ecosystem::Cabal.manifest_name();
        let beside = format!("sub/{project}");
        let folders = format!("app/{project}");
        for (path, text) in [
            (project, ""),
            ("zeta.cabal", ""),
            ("alpha.cabal", ""),
            ("upper.CABAL", ""),
            ("README.md", ""),
            (beside.as_str(), "packages: .\n"),
            ("sub/beta.cabal", ""),
            (folders.as_str(), "packages: hs tools/one.cabal\n"),
            ("app/skipped.cabal", ""),
            ("app/hs/hs.cabal", ""),
            ("app/tools/one.cabal", ""),
        ] {
            dx_test_scratch::write(root, path, text).unwrap();
        }
        let projects = [project.to_owned(), beside, folders];
        assert_eq!(
            cabal_files(root, &projects).expect("listed"),
            vec![
                "alpha.cabal",
                "app/hs/hs.cabal",
                "app/tools/one.cabal",
                "sub/beta.cabal",
                "zeta.cabal"
            ]
        );
        let unreadable = format!("broken/{project}");
        std::fs::create_dir_all(root.join(&unreadable)).unwrap();
        let error = cabal_files(root, slice::from_ref(&unreadable)).expect_err("a directory");
        assert_eq!(error.location(), Some(&Location::new(unreadable)));
    }
}
