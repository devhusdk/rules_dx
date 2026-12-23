use dx_error::DxError;

use super::{Findings, Latest, compare_declared};
use core::cmp::Ordering;
use dx_version_order::OpamVersion;
use std::fs;
use std::path::Path;

#[inline]
pub fn outdated(
    set: &str,
    locks: &[String],
    only: &[String],
    prereleases: bool,
    snapshot: &Path,
) -> Findings {
    let declared = locks.iter().flat_map(|text| locked(text));
    compare_declared(set, declared, only, version_cmp, |name| {
        let latest = newest(snapshot, name, prereleases)?;
        Ok(Some(Latest {
            prerelease: is_prerelease(&latest),
            published: None,
            repo: None,
            version: latest,
        }))
    })
}

fn locked(text: &str) -> Vec<(String, String)> {
    let Some(start) = text.find("depends:") else {
        return Vec::new();
    };
    let mut out = Vec::<(String, String)>::new();
    let mut name: Option<String> = None;
    let mut depth = 0i32;
    let mut braces = 0i32;
    let mut after_equals = false;
    let Some(tail) = text.get(start.saturating_add("depends:".len())..) else {
        return Vec::new();
    };
    let mut chars = tail.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '[' if braces == 0i32 => depth = depth.saturating_add(1),
            ']' if braces == 0i32 => {
                depth = depth.saturating_sub(1);
                if depth <= 0i32 {
                    break;
                }
            }
            '{' => braces = braces.saturating_add(1),
            '}' => braces = braces.saturating_sub(1),
            '#' => {
                for rest in chars.by_ref() {
                    if rest == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut literal = String::new();
                while let Some(rest) = chars.next() {
                    match rest {
                        '\\' => literal.extend(chars.next()),
                        '"' => break,
                        _ => literal.push(rest),
                    }
                }
                if braces == 0i32 {
                    name = Some(literal);
                } else if after_equals
                    && let Some(pkg) = name.as_ref().filter(|candidate| !is_toolchain(candidate))
                    && !out.iter().any(|pair| pair.0 == *pkg)
                {
                    out.push((pkg.clone(), literal));
                }
            }
            _ => {}
        }
        if !ch.is_whitespace() {
            after_equals = ch == '=';
        }
    }
    out
}

fn is_toolchain(name: &str) -> bool {
    name.starts_with("base-")
        || matches!(
            name,
            "ocaml"
                | "ocaml-base-compiler"
                | "ocaml-config"
                | "ocaml-options-vanilla"
                | "ocaml-system"
                | "ocaml-variants"
                | "dune"
        )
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

    const LOCK: &str = r#"opam-version: "2.0"
depends: [
  "astring" {= "0.8.5"}
  "cmdliner" {= "1.2.0" & with-test}
  "ocaml" {= "5.2.0"}
  "base-unix" {= "base"}
  "gone" {= "1.0"}
  "fresh" {= "2.0"}
]
build: ["dune" "build"]
"#;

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
    fn reads_pinned_versions_and_skips_the_toolchain() {
        assert_eq!(
            locked(LOCK),
            [
                ("astring".to_owned(), "0.8.5".to_owned()),
                ("cmdliner".to_owned(), "1.2.0".to_owned()),
                ("gone".to_owned(), "1.0".to_owned()),
                ("fresh".to_owned(), "2.0".to_owned()),
            ]
        );
    }

    #[test]
    fn lists_newer_snapshot_versions_in_opam_order() {
        let dir = snapshot();
        let found = outdated("ocaml", &[LOCK.to_owned()], &[], false, dir.path());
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
        let found = outdated(
            "ocaml",
            &[LOCK.to_owned()],
            &["astring".to_owned()],
            true,
            dir.path(),
        );
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.candidates[0].latest, "0.9.0~rc1");
        assert!(found.candidates[0].prerelease);
    }
}
