use super::Newest;
use crate::discover::{Fetch, github, release_cmp};
use alloc::collections::BTreeSet;
use dx_error::DxError;

pub(super) const GITHUB: &str = "https://github.com/";

const ARCHIVE_EXTENSIONS: [&str; 5] = [".tar.gz", ".tar.xz", ".tar.bz2", ".tgz", ".zip"];

pub(super) struct Tags<'pin> {
    pub(super) prefix: &'pin str,
    pub(super) repo: String,
    pub(super) version: &'pin str,
    pub(super) written: &'pin str,
}

impl<'pin> Tags<'pin> {
    pub(super) fn newest(&self, base: &str, fetch: &dyn Fetch) -> Result<Newest, DxError> {
        let read = |release: &github::Release| {
            let written = release.tag.strip_prefix(self.prefix)?;
            let version = respell(written, self.written, self.version)?;
            let prerelease = version.contains('-') && !self.version.contains('-');
            let published = release.published.as_ref().map(|date| {
                let updated = release.assets_updated.as_ref().unwrap_or(date);
                date.max(updated).clone()
            });
            (!prerelease).then_some(Newest { published, version })
        };
        let latest = github::latest_release(&self.repo, base, fetch)?;
        if let Some(newest) = read(&latest) {
            return Ok(newest);
        }
        github::recent_releases(&self.repo, base, fetch)?
            .iter()
            .filter_map(read)
            .max_by(|first, second| release_cmp(&first.version, &second.version))
            .ok_or_else(|| {
                DxError::failure(format!(
                    "no recent release of {} has a tag like {}{}; the latest is {}",
                    self.repo, self.prefix, self.written, latest.tag
                ))
            })
    }

    pub(super) fn of_url(url: &'pin str, version: &'pin str) -> Option<Self> {
        let path = url.strip_prefix(GITHUB)?;
        let parts: Vec<&str> = path.split('/').collect();
        let (owner, repo, tag) = match *parts.as_slice() {
            [owner, repo, "releases", "download", tag, _] => (owner, repo, tag),
            [owner, repo, "archive", "refs", "tags", file] | [owner, repo, "archive", file] => {
                let tag = ARCHIVE_EXTENSIONS
                    .iter()
                    .find_map(|extension| file.strip_suffix(extension))?;
                (owner, repo, tag)
            }
            _ => return None,
        };
        if [owner, repo, version].contains(&"") || github::is_commit(version) {
            return None;
        }
        let (prefix, written) = tag
            .char_indices()
            .filter_map(|(at, _)| tag.split_at_checked(at))
            .find(|&(_, tail)| respell(tail, tail, version).as_deref() == Some(version))?;
        Some(Self {
            prefix,
            repo: format!("{owner}/{repo}"),
            version,
            written,
        })
    }

    pub(super) fn write(&self, version: &str) -> Result<String, DxError> {
        respell(version, self.version, self.written).ok_or_else(|| {
            DxError::failure(format!("{version} is not written like {}", self.version))
        })
    }
}

fn respell(text: &str, from: &str, to: &str) -> Option<String> {
    if !alike(text, from) {
        return None;
    }
    if from == to {
        return Some(text.to_owned());
    }
    let (old, new) = (separators(from), separators(to));
    if old.len() > 1 || new.len() > 1 {
        return None;
    }
    let widths = |spelled: &str, separator: char| -> Vec<usize> {
        spelled.split(separator).map(str::len).collect()
    };
    match (old.first(), new.first()) {
        (Some(&before), Some(&after)) => Some(text.replace(before, &after.to_string())),
        (Some(&before), None) => {
            (widths(text, before) == widths(from, before)).then(|| text.replace(before, ""))
        }
        (None, Some(&after)) => {
            let mut rest = text;
            let mut parts = Vec::new();
            for width in widths(to, after) {
                let (part, tail) = rest.split_at_checked(width)?;
                parts.push(part);
                rest = tail;
            }
            rest.is_empty().then(|| parts.join(&after.to_string()))
        }
        (None, None) => None,
    }
}

fn alike(text: &str, known: &str) -> bool {
    let digit_first = |spelled: &str| spelled.starts_with(|ch: char| ch.is_ascii_digit());
    let separator = |spelled: &str| spelled.chars().find(|ch| !ch.is_ascii_alphanumeric());
    let same_separator = match (separator(text), separator(known)) {
        (Some(found), Some(expected)) => found == expected,
        (None, _) | (_, None) => true,
    };
    digit_first(text) == digit_first(known) && same_separator
}

fn separators(spelled: &str) -> BTreeSet<char> {
    spelled
        .chars()
        .filter(|ch| !ch.is_ascii_alphanumeric())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const DATE: &str = "2026-01-01T00:00:00Z";

    fn newest(url: &str, version: &str, latest: &str, recent: &[&str]) -> Result<Newest, DxError> {
        let release = |tag: &str| format!("{{\"tag_name\":\"{tag}\",\"published_at\":\"{DATE}\"}}");
        let listing: Vec<String> = recent.iter().map(|tag| release(tag)).collect();
        Tags::of_url(url, version)
            .expect("tags")
            .newest("b", &|asked: &str| match asked {
                "b/repos/o/r/releases/latest" => Ok(release(latest)),
                "b/repos/o/r/releases" => Ok(format!("[{}]", listing.join(","))),
                other => Err(DxError::failure(format!("unexpected {other}"))),
            })
    }

    fn asset(tag: &str) -> String {
        format!("https://github.com/o/r/releases/download/{tag}/asset")
    }

    #[test]
    fn the_newest_release_is_read_in_the_spelling_of_the_pin() {
        for (tag, version, latest, recent, want) in [
            ("v1.0.0", "1.0.0", "v1.2.0", [].as_slice(), "1.2.0"),
            ("capnp-v0.27.0", "0.27.0", "capnp-v0.28.0", &[], "0.28.0"),
            ("Release_1_18_0", "1.18.0", "Release_1_19_0", &[], "1.19.0"),
            ("20260927", "2026-09-27", "20261216", &[], "2026-12-16"),
            (
                "2026-09-27",
                "20260927",
                "nightly-x86_64",
                &["2026-11-20", "2026-12-16", "2026-09-27"],
                "20261216",
            ),
            (
                "v1.0.0",
                "1.0.0",
                "v1.2.0-rc1",
                &["v1.2.0-rc1", "v1.1.0", "cli-v3.0.0"],
                "1.1.0",
            ),
        ] {
            let found = newest(&asset(tag), version, latest, recent).expect(tag);
            assert_eq!(found.version, want, "{tag}");
            assert_eq!(found.published.as_deref(), Some(DATE), "{tag}");
        }
    }

    #[test]
    fn a_release_is_as_new_as_its_newest_asset() {
        let (old, new) = ("2026-02-01T00:00:00Z", "2026-03-01T00:00:00Z");
        for (published, assets, want) in [
            (Some(DATE), [].as_slice(), Some(DATE)),
            (Some(DATE), &[new, old], Some(new)),
            (Some(new), &[DATE, old], Some(new)),
            (None, &[old], None),
        ] {
            let uploads: Vec<Value> = assets
                .iter()
                .map(|date| json!({"name": "asset", "updated_at": date}))
                .collect();
            let release =
                json!({"tag_name": "v1.2.0", "published_at": published, "assets": uploads});
            for (latest, recent) in [
                (release.clone(), json!([])),
                (json!({"tag_name": "nightly"}), json!([release])),
            ] {
                let found = Tags::of_url(&asset("v1.0.0"), "1.0.0")
                    .expect("tags")
                    .newest("b", &|asked: &str| {
                        let answer = if asked.ends_with("/latest") {
                            &latest
                        } else {
                            &recent
                        };
                        Ok(answer.to_string())
                    })
                    .expect("newest");
                assert_eq!(found.published.as_deref(), want, "{latest} {recent}");
            }
        }
    }

    #[test]
    fn a_release_in_another_spelling_is_an_error() {
        for (tag, version, latest) in [
            ("v1.0.0", "1.0.0", "1.2.0"),
            ("v1.0.0", "1.0.0", "v1.2.0-rc1"),
            ("v1.0.0", "1.0.0", "v1_2_0"),
            ("1.0.0", "1.0.0", "nightly"),
            ("2026-09-27", "20260927", "2026-1-2"),
            ("20260927", "2026-09-27", "2026121"),
        ] {
            let error = newest(&asset(tag), version, latest, &[latest])
                .err()
                .unwrap_or_else(|| panic!("{tag} took {latest}"));
            assert!(error.message().contains(latest), "{error}");
        }
    }

    #[test]
    fn a_url_that_names_no_release_of_the_version_is_not_followed() {
        for (url, version) in [
            (asset("10082026"), "16.2.0"),
            (asset("v11.8.0"), "1.18.0"),
            (asset("v1.0.0"), ""),
            ("https://example.com/v1.0.0.tar.gz".to_owned(), "1.0.0"),
            ("https://github.com/o/r/raw/v1.0.0/tool".to_owned(), "1.0.0"),
        ] {
            assert!(Tags::of_url(&url, version).is_none(), "{url} {version}");
        }
    }

    #[test]
    fn a_version_is_written_the_way_the_pinned_tag_writes_it() {
        for (tag, version, latest, want) in [
            ("v1.0.0", "1.0.0", "1.2.0", Some("1.2.0")),
            ("Release_1_18_0", "1.18.0", "1.19.0", Some("1_19_0")),
            ("2026-09-27", "20260927", "20261216", Some("2026-12-16")),
            ("2026-09-27", "20260927", "2026121", None),
        ] {
            let url = asset(tag);
            let tags = Tags::of_url(&url, version).expect(tag);
            assert_eq!(tags.write(latest).ok().as_deref(), want, "{tag}");
        }
    }
}
