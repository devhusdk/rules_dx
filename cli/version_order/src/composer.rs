use crate::Numbers;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Stability {
    Dev,
    Alpha,
    Beta,
    ReleaseCandidate,
    Stable,
    Patch,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ComposerVersion {
    numbers: Numbers,
    stability: Stability,
    step: u64,
}

impl ComposerVersion {
    #[must_use]
    #[inline]
    pub fn is_prerelease(&self) -> bool {
        self.stability < Stability::Stable
    }

    #[must_use]
    #[inline]
    pub fn parse(text: &str) -> Option<Self> {
        let lowered = text.to_ascii_lowercase();
        let version = lowered.split('+').next().unwrap_or_default();
        let bare = version.strip_prefix('v').unwrap_or(version);
        let main_end = bare
            .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
            .unwrap_or(bare.len());
        let (main, modifier) = bare.split_at(main_end);
        let numbers = Numbers::parse(main.trim_end_matches('.'), &['.'])?;
        let suffix = modifier.trim_start_matches(['-', '_', '.']);
        let word_end = suffix
            .find(|ch: char| !ch.is_ascii_alphabetic())
            .unwrap_or(suffix.len());
        let (word, tail) = suffix.split_at(word_end);
        let stability = match word {
            "dev" => Stability::Dev,
            "alpha" | "a" => Stability::Alpha,
            "beta" | "b" => Stability::Beta,
            "rc" => Stability::ReleaseCandidate,
            "stable" => Stability::Stable,
            "patch" | "pl" | "p" => Stability::Patch,
            "" if tail.is_empty() => Stability::Stable,
            _ => return None,
        };
        let digits = tail.trim_start_matches(['-', '_', '.']);
        let step = if digits.is_empty() {
            0
        } else {
            digits.parse().ok()?
        };
        Some(Self {
            numbers,
            stability,
            step,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::ComposerVersion;

    fn parse(text: &str) -> ComposerVersion {
        ComposerVersion::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn stabilities_order_as_in_composer() {
        let ascending = [
            "1.9.9",
            "2.4.6-dev",
            "2.4.6-alpha1",
            "2.4.6-a2",
            "2.4.6-beta",
            "2.4.6-b2",
            "2.4.6-beta10",
            "2.4.6-RC1",
            "2.4.6-rc.2",
            "2.4.6",
            "2.4.6-p1",
            "2.4.6-patch2",
            "2.4.6-pl10",
            "2.4.6.1",
            "2.4.10",
        ];
        for (lower, higher) in ascending.iter().zip(ascending.iter().skip(1)) {
            assert!(parse(lower) < parse(higher), "{lower} and {higher}");
        }
    }

    #[test]
    fn spellings_of_one_version_are_equal() {
        for (left, right) in [
            ("v1.0", "1.0.0"),
            ("V1.0.0", "1"),
            ("1.0.0+build", "1.0.0"),
            ("1.0.0-stable", "1.0.0"),
            ("1.0.0b1", "1.0.0-BETA.1"),
            ("1.0.0_p1", "1.0.0-patch-1"),
        ] {
            assert_eq!(parse(left), parse(right), "{left} and {right}");
        }
    }

    #[test]
    fn only_stabilities_below_stable_are_prereleases() {
        for text in ["1.0-dev", "1.0-a1", "1.0-alpha", "1.0-b1", "1.0-RC1"] {
            assert!(parse(text).is_prerelease(), "{text}");
        }
        for text in ["1.0", "1.0-stable", "1.0-p1", "1.0-pl2", "1.0-patch3"] {
            assert!(!parse(text).is_prerelease(), "{text}");
        }
    }

    #[test]
    fn a_branch_or_an_unknown_suffix_has_no_order() {
        for text in [
            "",
            "dev-master",
            "1.0.x-dev",
            "1.0-foo1",
            "1.0-beta2.1",
            "2010-01-02",
        ] {
            assert_eq!(ComposerVersion::parse(text), None, "{text:?}");
        }
    }
}
