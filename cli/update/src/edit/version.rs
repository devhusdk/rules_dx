use super::sets::UpdateSet;
use core::cmp::Ordering;

#[derive(Clone, Debug, Eq, PartialEq)]
/// Widen version.
pub enum WidenVersion {
    /// The Cpan variant.
    Cpan(String),
    /// The Digest variant.
    Digest(String),
    /// The Gem variant.
    Gem(String),
    /// The `GitCommit` variant.
    GitCommit(String),
    /// The `GitTag` variant.
    GitTag(String),
    /// The Opam variant.
    Opam(String),
    /// The Release variant.
    Release(String),
    /// The Semver variant.
    Semver(semver::Version),
}

impl WidenVersion {
    #[must_use]
    /// Display.
    #[inline]
    pub fn display(&self) -> String {
        match *self {
            Self::Semver(ref version) => version.to_string(),
            Self::GitTag(ref tag) => tag.clone(),
            Self::GitCommit(ref sha) => sha.clone(),
            Self::Gem(ref version)
            | Self::Cpan(ref version)
            | Self::Opam(ref version)
            | Self::Release(ref version) => version.clone(),
            Self::Digest(ref digest) => digest.clone(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// Version error.
pub enum VersionError {
    #[error("empty version")]
    /// The Empty variant.
    Empty,
    #[error("invalid digest {version:?} for set {set}: expected sha256: followed by 64 hex digits")]
    /// The `InvalidDigest` variant.
    InvalidDigest {
        /// The set field.
        set: &'static str,
        /// The version field.
        version: String,
    },
    #[error(
        "invalid version {version:?} for set {set}: expected a Git tag (e.g. v4) or a 40/64-char commit SHA"
    )]
    /// The `InvalidGit` variant.
    InvalidGit {
        /// The set field.
        set: &'static str,
        /// The version field.
        version: String,
    },
    #[error(
        "invalid release version {version:?} for set {set}: expected digits, letters, '.', '-', '_' or '+' starting with a digit"
    )]
    /// The `InvalidRelease` variant.
    InvalidRelease {
        /// The set field.
        set: &'static str,
        /// The version field.
        version: String,
    },
    #[error("invalid version {version:?} for set {set}: expected exact stable semver (e.g. 1.2.3)")]
    /// The `InvalidSemver` variant.
    InvalidSemver {
        /// The set field.
        set: &'static str,
        /// The version field.
        version: String,
    },
    #[error(
        "prerelease version {version:?} follows upstream resolver and project config, never a private dx policy"
    )]
    /// The Prerelease variant.
    Prerelease {
        /// The version field.
        version: String,
    },
}

#[must_use]
/// Is stable.
#[inline]
pub fn is_stable(version: &semver::Version) -> bool {
    version.pre.is_empty()
}

#[must_use]
/// Compare.
#[inline]
pub fn compare(left: &semver::Version, right: &semver::Version) -> Ordering {
    left.cmp(right)
}

/// Parse.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse(set: UpdateSet, text: &str) -> Result<WidenVersion, VersionError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(VersionError::Empty);
    }
    match set {
        UpdateSet::Bazel
        | UpdateSet::Cargo
        | UpdateSet::Npm
        | UpdateSet::Go
        | UpdateSet::Maven
        | UpdateSet::Pub
        | UpdateSet::SwiftPm
        | UpdateSet::Hex
        | UpdateSet::Julia
        | UpdateSet::NuGet => parse_semver(set.name(), trimmed),
        UpdateSet::GithubActions => parse_git(set.name(), trimmed),
        UpdateSet::Ruby | UpdateSet::Composer | UpdateSet::Cabal => parse_gem(set.name(), trimmed),
        UpdateSet::Cpan => parse_cpan(set.name(), trimmed),
        UpdateSet::Opam => parse_opam(set.name(), trimmed),
        UpdateSet::Containers => parse_digest(set.name(), trimmed),
        UpdateSet::Pins => parse_release(set.name(), trimmed),
    }
}

fn parse_release(set: &'static str, text: &str) -> Result<WidenVersion, VersionError> {
    let bare_text = text.strip_prefix('v').unwrap_or(text);
    let valid = bare_text.starts_with(|ch: char| ch.is_ascii_digit())
        && bare_text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '+'));
    if valid {
        Ok(WidenVersion::Release(bare_text.to_owned()))
    } else {
        Err(VersionError::InvalidRelease {
            set,
            version: bare_text.to_owned(),
        })
    }
}

fn parse_digest(set: &'static str, text: &str) -> Result<WidenVersion, VersionError> {
    let valid = text
        .strip_prefix("sha256:")
        .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|second| second.is_ascii_hexdigit()));
    if valid {
        Ok(WidenVersion::Digest(text.to_ascii_lowercase()))
    } else {
        Err(VersionError::InvalidDigest {
            set,
            version: text.to_owned(),
        })
    }
}

fn parse_semver(set: &'static str, text: &str) -> Result<WidenVersion, VersionError> {
    let mut candidate = text.trim();
    candidate = candidate.strip_prefix("==").unwrap_or(candidate);
    candidate = candidate.strip_prefix('=').unwrap_or(candidate);
    candidate = candidate.strip_prefix('v').unwrap_or(candidate);
    candidate = candidate.trim();
    if candidate.is_empty() {
        return Err(VersionError::InvalidSemver {
            set,
            version: text.to_owned(),
        });
    }
    candidate.parse::<semver::Version>().map_or_else(
        |_| {
            Err(VersionError::InvalidSemver {
                set,
                version: text.to_owned(),
            })
        },
        |version| Ok(WidenVersion::Semver(version)),
    )
}

fn parse_gem(set: &'static str, text: &str) -> Result<WidenVersion, VersionError> {
    let candidate = text.strip_prefix('=').unwrap_or(text).trim();
    let valid = candidate
        .split('.')
        .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()));
    if valid {
        Ok(WidenVersion::Gem(candidate.to_owned()))
    } else {
        Err(VersionError::InvalidSemver {
            set,
            version: text.to_owned(),
        })
    }
}

fn parse_opam(set: &'static str, text: &str) -> Result<WidenVersion, VersionError> {
    let valid = text.starts_with(|ch: char| ch.is_ascii_digit())
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '+' | '-' | '~' | '_'));
    if valid {
        Ok(WidenVersion::Opam(text.to_owned()))
    } else {
        Err(VersionError::InvalidSemver {
            set,
            version: text.to_owned(),
        })
    }
}

fn parse_cpan(set: &'static str, text: &str) -> Result<WidenVersion, VersionError> {
    let digits = |part: &str| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit());
    let valid = text.strip_prefix('v').map_or_else(
        || match text.split_once('.') {
            None => digits(text),
            Some((whole, fraction)) => {
                digits(whole) && fraction.split('_').count() <= 2 && fraction.split('_').all(digits)
            }
        },
        |dotted| {
            let parts: Vec<&str> = dotted.split('.').collect();
            parts.len() >= 2 && parts.iter().all(|part| digits(part))
        },
    );
    if valid {
        Ok(WidenVersion::Cpan(text.to_owned()))
    } else {
        Err(VersionError::InvalidSemver {
            set,
            version: text.to_owned(),
        })
    }
}

fn parse_git(set: &'static str, text: &str) -> Result<WidenVersion, VersionError> {
    let candidate = text.trim();
    if candidate.is_empty()
        || candidate.contains(' ')
        || candidate.contains(':')
        || candidate.contains('/')
    {
        return Err(VersionError::InvalidGit {
            set,
            version: text.to_owned(),
        });
    }
    if is_commit_sha(candidate) {
        return Ok(WidenVersion::GitCommit(candidate.to_owned()));
    }
    if candidate.len() <= 128 {
        return Ok(WidenVersion::GitTag(candidate.to_owned()));
    }
    Err(VersionError::InvalidGit {
        set,
        version: text.to_owned(),
    })
}

fn is_commit_sha(text: &str) -> bool {
    dx_digest::is_commit_sha(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cmp::Ordering;

    #[test]
    fn semver_sets_require_exact_stable_shapes() {
        for set in [
            UpdateSet::Bazel,
            UpdateSet::Cargo,
            UpdateSet::Npm,
            UpdateSet::Go,
            UpdateSet::Maven,
            UpdateSet::NuGet,
        ] {
            let parsed = parse(set, "1.2.3").expect("semver");
            assert_eq!(parsed.display(), "1.2.3");
            assert_eq!(parse(set, "v1.2.3").expect("v").display(), "1.2.3");
            assert_eq!(parse(set, "=1.2.3").expect("=").display(), "1.2.3");
            assert!(matches!(parse(set, ""), Err(VersionError::Empty)));
            assert!(matches!(
                parse(set, "not-a-version!!!"),
                Err(VersionError::InvalidSemver { set: _, version: _ })
            ));
            assert!(matches!(
                parse(set, "1.2"),
                Err(VersionError::InvalidSemver { set: _, version: _ })
            ));
        }
    }

    #[test]
    fn prerelease_parses_but_follows_upstream() {
        let parsed = parse(UpdateSet::Cargo, "1.2.3-alpha.1").expect("prerelease parses");
        match parsed {
            WidenVersion::Semver(version) => {
                assert!(!is_stable(&version));
                assert_eq!(
                    compare(&version, &"1.2.3".parse().expect("stable")),
                    Ordering::Less
                );
            }
            WidenVersion::GitTag(_)
            | WidenVersion::GitCommit(_)
            | WidenVersion::Gem(_)
            | WidenVersion::Cpan(_)
            | WidenVersion::Opam(_)
            | WidenVersion::Release(_)
            | WidenVersion::Digest(_) => panic!("prerelease is semver"),
        }
        assert!(is_stable(&"1.2.3".parse().expect("stable")));
    }

    #[test]
    fn github_actions_accepts_tags_and_commits() {
        assert_eq!(
            parse(UpdateSet::GithubActions, "v4")
                .expect("tag")
                .display(),
            "v4"
        );
        assert_eq!(
            parse(UpdateSet::GithubActions, "v4.1.0")
                .expect("tag")
                .display(),
            "v4.1.0"
        );
        let sha = "3d3c42e5aac5ba805825da76410c181273ba90b1";
        assert_eq!(
            parse(UpdateSet::GithubActions, sha).expect("sha"),
            WidenVersion::GitCommit(sha.to_owned())
        );
        assert!(matches!(
            parse(UpdateSet::GithubActions, ""),
            Err(VersionError::Empty)
        ));
        assert!(matches!(
            parse(UpdateSet::GithubActions, "bad tag"),
            Err(VersionError::InvalidGit { set: _, version: _ })
        ));
        assert!(matches!(
            parse(UpdateSet::GithubActions, "owner/repo"),
            Err(VersionError::InvalidGit { set: _, version: _ })
        ));
    }

    #[test]
    fn github_actions_commit_sha_keeps_40_64_and_either_case() {
        let lower40 = "3d3c42e5aac5ba805825da76410c181273ba90b1";
        let upper40 = "3D3C42E5AAC5BA805825DA76410C181273BA90B1";
        for sha in [lower40, upper40] {
            assert_eq!(
                parse(UpdateSet::GithubActions, sha).expect("40-char sha"),
                WidenVersion::GitCommit(sha.to_owned()),
                "40-char sha {sha:?} must stay a commit",
            );
        }
        let lower64 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
        let upper64 = "9F86D081884C7D659A2FEAA0C55AD015A3BF4F1B2B0B822CD15D6C15B0F00A08";
        for sha in [lower64, upper64] {
            assert_eq!(
                parse(UpdateSet::GithubActions, sha).expect("64-char sha"),
                WidenVersion::GitCommit(sha.to_owned()),
                "64-char sha {sha:?} must stay a commit",
            );
        }
        for bad in ["v4", "3d3c42e5", &"z".repeat(40), &"z".repeat(64)] {
            let parsed = parse(UpdateSet::GithubActions, bad).expect("non-sha shape");
            assert!(
                matches!(parsed, WidenVersion::GitTag(_)),
                "{bad:?} must not parse as a commit"
            );
        }
        assert!(is_commit_sha(lower40));
        assert!(is_commit_sha(upper40));
    }

    #[test]
    fn ordering_delegates_to_upstream_semver() {
        let low: semver::Version = "1.2.3".parse().expect("low");
        let high: semver::Version = "1.10.0".parse().expect("high");
        assert_eq!(compare(&low, &high), Ordering::Less);
        assert_eq!(compare(&high, &low), Ordering::Greater);
        assert_eq!(compare(&low, &low), Ordering::Equal);
    }

    #[test]
    fn serde_json_and_toml_stay_upstream_owned() {
        let package: serde_json::Value =
            serde_json::from_str(r#"{"name":"react","version":"1.2.3"}"#).expect("json");
        assert_eq!(package["version"], serde_json::json!("1.2.3"));
        let manifest: toml::Table = toml::from_str("version = \"1.2.3\"\n").expect("toml");
        assert_eq!(manifest["version"].as_str(), Some("1.2.3"));
        let doc = "version = \"1.2.3\"\n"
            .parse::<toml_edit::DocumentMut>()
            .expect("toml_edit");
        assert_eq!(doc["version"].as_str(), Some("1.2.3"));
    }
}
