use dx_error::DxError;

use super::{Findings, Latest, compare_declared};
use core::cmp::Ordering;
use std::path::Path;
use std::fs;

/// Finds declared versions that have a newer release.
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
            version: latest,
            published: None,
            repo: None,
        }))
    })
}

fn locked(text: &str) -> Vec<(String, String)> {
    let Some(start) = text.find("depends:") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut name: Option<String> = None;
    let mut depth = 0;
    let mut braces = 0;
    let mut after_equals = false;
    let Some(tail) = text.get(start + "depends:".len()..) else {
        return Vec::new();
    };
    let mut chars = tail.chars().peekable();
    while let Some(candidate) = chars.next() {
        match candidate {
            '[' if braces == 0 => depth += 1,
            ']' if braces == 0 => {
                depth -= 1;
                if depth <= 0 {
                    break;
                }
            }
            '{' => braces += 1,
            '}' => braces -= 1,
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
                if braces == 0 {
                    name = Some(literal);
                } else if after_equals
                    && let Some(name) = name.as_ref().filter(|n| !is_toolchain(n))
                    && !out.iter().any(|(seen, _)| seen == name)
                {
                    out.push((name.clone(), literal));
                }
            }
            _ => {}
        }
        if !candidate.is_whitespace() {
            after_equals = candidate == '=';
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
        .filter_map(|dir| dir.strip_prefix(&prefix).map(str::to_owned))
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

fn version_cmp(first: &str, best: &str) -> Ordering {
    let (mut first, mut best) = (first, best);
    loop {
        let (text_a, rest_a) = split_run(first, |character| !character.is_ascii_digit());
        let (text_b, rest_b) = split_run(best, |character| !character.is_ascii_digit());
        let order = text_cmp(text_a, text_b);
        if order != Ordering::Equal {
            return order;
        }
        let (digits_a, rest_a) = split_run(rest_a, |character| character.is_ascii_digit());
        let (digits_b, rest_b) = split_run(rest_b, |character| character.is_ascii_digit());
        let order = number_cmp(digits_a, digits_b);
        if order != Ordering::Equal {
            return order;
        }
        if rest_a.is_empty() && rest_b.is_empty() {
            return Ordering::Equal;
        }
        (first, best) = (rest_a, rest_b);
    }
}

fn split_run(text: &str, keep: impl Fn(char) -> bool) -> (&str, &str) {
    let end = text.find(|candidate| !keep(candidate)).unwrap_or(text.len());
    text.split_at(end)
}

fn number_cmp(first: &str, best: &str) -> Ordering {
    let (first, best) = (first.trim_start_matches('0'), best.trim_start_matches('0'));
    first.len().cmp(&best.len()).then_with(|| first.cmp(best))
}

fn text_cmp(first: &str, best: &str) -> Ordering {
    let weight = |candidate: Option<char>| match candidate {
        Some('~') => -1,
        None => 0,
        Some(c_next) if candidate.is_ascii_alphabetic() => c_next as i32,
        Some(candidate) => c_next as i32 + 256,
    };
    let (mut first, mut best) = (first.chars(), best.chars());
    loop {
        let (x, y) = (first.next(), best.next());
        if x.is_none() && y.is_none() {
            return Ordering::Equal;
        }
        let order = weight(x).cmp(&weight(y));
        if order != Ordering::Equal {
            return order;
        }
    }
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
        let dir = dx_test_scratch::scratch("opam_snapshot").unwrap();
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
            .map(|candidate| (candidate.package.as_str(), candidate.latest.as_str()))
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

    #[test]
    fn orders_versions_like_opam() {
        assert_eq!(version_cmp("0.8.10", "0.8.5"), Ordering::Greater);
        assert_eq!(version_cmp("1.0~rc1", "1.0"), Ordering::Less);
        assert_eq!(version_cmp("1.0+x", "1.0"), Ordering::Greater);
        assert_eq!(version_cmp("2.0", "2.0"), Ordering::Equal);
    }
}
