use dx_error::DxError;

use super::{Findings, Latest, Scope, compare_declared};
use core::cmp::Ordering;
use dx_lockfiles::opam;
use dx_version_order::OpamVersion;
use std::fs;
use std::path::Path;

#[inline]
pub fn outdated(
    set: &str,
    pins: &[(String, String)],
    only: &[String],
    prereleases: bool,
    snapshot: &Path,
) -> Findings {
    let declared = pins
        .iter()
        .filter(|pin| !opam::is_toolchain(&pin.0))
        .cloned();
    compare_declared(set, declared, Scope::public(only), version_cmp, |name| {
        let latest = newest(snapshot, name, prereleases)?;
        Ok(Some(Latest {
            prerelease: is_prerelease(&latest),
            published: None,
            repo: None,
            version: latest,
        }))
    })
}

#[inline]
pub fn latest_stable(name: &str, snapshot: &Path) -> Result<String, DxError> {
    newest(snapshot, name, false)
}

fn newest(snapshot: &Path, name: &str, prereleases: bool) -> Result<String, DxError> {
    let dir = snapshot.join("packages").join(name);
    let entries = fs::read_dir(&dir).map_err(|error| {
        DxError::failure(format!("not in the opam-repository snapshot: {error}"))
    })?;
    let prefix = format!("{name}.");
    let mut versions: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|candidate| candidate.strip_prefix(&prefix).map(str::to_owned))
        .filter(|version| prereleases || !is_prerelease(version))
        .collect();
    versions.sort_by(|left, right| version_cmp(left, right));
    versions
        .pop()
        .ok_or_else(|| DxError::failure("no version in the snapshot"))
}

fn is_prerelease(version: &str) -> bool {
    version.contains('~') || version.contains("dev")
}

fn version_cmp(left: &str, right: &str) -> Ordering {
    OpamVersion::new(left).cmp(&OpamVersion::new(right))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pins() -> Vec<(String, String)> {
        [
            ("astring", "0.8.5"),
            ("base-unix", "base"),
            ("cmdliner", "1.2.0"),
            ("dune", "3.20.2"),
            ("fresh", "2.0"),
            ("gone", "1.0"),
            ("ocaml", "5.2.0"),
        ]
        .map(|(name, version)| (name.to_owned(), version.to_owned()))
        .to_vec()
    }

    fn snapshot() -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("opam_snapshot");
        for package in [
            "astring/astring.0.8.5",
            "astring/astring.0.8.10",
            "astring/astring.0.9.0~rc1",
            "cmdliner/cmdliner.1.2.0",
            "cmdliner/cmdliner.1.3.0",
            "fresh/fresh.2.0",
        ] {
            dx_test_scratch::write(
                dir.path(),
                &format!("packages/{package}/opam"),
                "opam-version: \"2.0\"\n",
            )
            .unwrap();
        }
        dir
    }

    #[test]
    fn lists_newer_snapshot_versions_in_opam_order() {
        let dir = snapshot();
        let found = outdated("ocaml", &pins(), &[], false, dir.path());
        let latest: Vec<_> = found
            .candidates
            .iter()
            .map(|cand| (cand.package.as_str(), cand.latest.as_str()))
            .collect();
        assert_eq!(latest, [("astring", "0.8.10"), ("cmdliner", "1.3.0")]);
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].package, "gone");
    }

    #[test]
    fn prereleases_need_the_flag_and_only_filters() {
        let dir = snapshot();
        let found = outdated("ocaml", &pins(), &["astring".to_owned()], true, dir.path());
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.candidates[0].latest, "0.9.0~rc1");
        assert!(found.candidates[0].prerelease);
    }
}
