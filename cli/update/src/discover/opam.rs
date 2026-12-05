use dx_error::DxError;

use super::{Findings, Latest, compare_declared};
use core::cmp::Ordering;
use std::fs;
use std::path::Path;

/// Outdated.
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
    let mut chars = tail.chars().peekable();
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
    let (mut head_l, mut head_r) = (left, right);
    loop {
        let (text_l, after_text_l) = split_run(head_l, |ch| !ch.is_ascii_digit());
        let (text_r, after_text_r) = split_run(head_r, |ch| !ch.is_ascii_digit());
        let order = text_cmp(text_l, text_r);
        if order != Ordering::Equal {
            return order;
        }
        let (digits_l, rest_l) = split_run(after_text_l, |ch| ch.is_ascii_digit());
        let (digits_r, rest_r) = split_run(after_text_r, |ch| ch.is_ascii_digit());
        let ordering = number_cmp(digits_l, digits_r);
        if ordering != Ordering::Equal {
            return ordering;
        }
        if rest_l.is_empty() && rest_r.is_empty() {
            return Ordering::Equal;
        }
        (head_l, head_r) = (rest_l, rest_r);
    }
}

fn split_run<F: Fn(char) -> bool>(text: &str, keep: F) -> (&str, &str) {
    let end = text.find(|ch| !keep(ch)).unwrap_or(text.len());
    text.split_at(end)
}

fn number_cmp(left: &str, right: &str) -> Ordering {
    let (trimmed_l, trimmed_r) = (left.trim_start_matches('0'), right.trim_start_matches('0'));
    trimmed_l
        .len()
        .cmp(&trimmed_r.len())
        .then_with(|| trimmed_l.cmp(trimmed_r))
}

fn text_cmp(left: &str, right: &str) -> Ordering {
    let weight = |letter: Option<char>| match letter {
        Some('~') => -1i32,
        None => 0i32,
        Some(ch) if ch.is_ascii_alphabetic() => i32::try_from(u32::from(ch)).unwrap_or(i32::MAX),
        Some(ch) => i32::try_from(u32::from(ch))
            .unwrap_or(i32::MAX)
            .saturating_add(256),
    };
    let (mut chars_l, mut chars_r) = (left.chars(), right.chars());
    loop {
        let (next_l, next_r) = (chars_l.next(), chars_r.next());
        if next_l.is_none() && next_r.is_none() {
            return Ordering::Equal;
        }
        let order = weight(next_l).cmp(&weight(next_r));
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

    #[test]
    fn orders_versions_like_opam() {
        assert_eq!(version_cmp("0.8.10", "0.8.5"), Ordering::Greater);
        assert_eq!(version_cmp("1.0~rc1", "1.0"), Ordering::Less);
        assert_eq!(version_cmp("1.0+x", "1.0"), Ordering::Greater);
        assert_eq!(version_cmp("2.0", "2.0"), Ordering::Equal);
    }
}
