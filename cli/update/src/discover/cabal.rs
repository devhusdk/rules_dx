use dx_error::{DxError, Location};
use dx_lockfiles::Pin;
use dx_lockfiles::cabal::Package;

use super::{Fetch, Findings, Latest, Scope, compare_declared, semver_cmp};
use alloc::collections::BTreeSet;
use serde_json::Value;
use std::fs;
use std::io;
use std::path::Path;

pub const DEFAULT_BASE: &str = "https://hackage.haskell.org";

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
        .filter(|pin| declared.contains(pin.name.as_str()))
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
    let mut files = Vec::new();
    for project in projects {
        let dir = project.rsplit_once('/').map_or("", |(dir, _)| dir);
        let unreadable = |error: io::Error| {
            DxError::from_io(
                format!("cannot list the .cabal files of {project}: {error}"),
                &error,
            )
            .with_location(Some(Location::new(project.as_str())))
        };
        for entry in fs::read_dir(workspace.join(dir)).map_err(unreadable)? {
            let file = entry
                .map_err(unreadable)?
                .file_name()
                .to_string_lossy()
                .into_owned();
            if Path::new(&file)
                .extension()
                .is_some_and(|ext| ext == "cabal")
            {
                files.push(if dir.is_empty() {
                    file
                } else {
                    format!("{dir}/{file}")
                });
            }
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Candidate;
    use crate::discover::LookupError;
    use core::slice;
    use dx_ecosystems::Ecosystem;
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
            "base" => r#"{"normal-version":["4.20.2.0","4.9.0.0"]}"#,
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
    fn cabal_files_lists_the_packages_next_to_each_project_sorted() {
        let dir = dx_test_scratch::tempdir("cabal_files");
        let root = dir.path();
        let project = Ecosystem::Cabal.manifest_name();
        let nested = format!("sub/{project}");
        for (path, text) in [
            (project, "packages: .\n"),
            ("zeta.cabal", ""),
            ("alpha.cabal", ""),
            ("upper.CABAL", ""),
            ("README.md", ""),
            (nested.as_str(), "packages: .\n"),
            ("sub/beta.cabal", ""),
        ] {
            dx_test_scratch::write(root, path, text).unwrap();
        }
        let projects = [project.to_owned(), nested];
        assert_eq!(
            cabal_files(root, &projects).expect("listed"),
            vec!["alpha.cabal", "sub/beta.cabal", "zeta.cabal"]
        );
        let missing = format!("missing/{project}");
        let error = cabal_files(root, slice::from_ref(&missing)).expect_err("no directory");
        assert_eq!(error.location(), Some(&Location::new(missing)));
    }
}
