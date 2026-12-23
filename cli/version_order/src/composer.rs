use crate::Numbers;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Stability {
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
    step: Numbers,
}

impl ComposerVersion {
    pub(crate) fn dev(parts: Vec<u64>) -> Self {
        Self {
            numbers: Numbers::new(parts).without_trailing_zeros(),
            stability: Stability::Dev,
            step: Numbers::default(),
        }
    }

    pub(crate) const fn stability(&self) -> Stability {
        self.stability
    }

    pub(crate) const fn is_dev(&self) -> bool {
        matches!(self.stability, Stability::Dev)
    }

    #[must_use]
    #[inline]
    pub fn is_prerelease(&self) -> bool {
        self.stability < Stability::Stable
    }

    #[must_use]
    #[inline]
    pub fn parse_lower_bound(text: &str) -> Option<Self> {
        let mut bound = Self::parse(text)?;
        if bound.stability == Stability::Stable && !text.to_ascii_lowercase().contains("-stable") {
            bound.stability = Stability::Dev;
        }
        Some(bound)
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
        let numbers = Numbers::parse(main.trim_end_matches('.'), &['.'])?.without_trailing_zeros();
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
        let written_step = if digits.is_empty() {
            Numbers::default()
        } else {
            Numbers::parse(digits, &['.', '-'])?
        };
        let step = if stability == Stability::Stable {
            Numbers::default()
        } else {
            written_step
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
            "2.4.6-beta0",
            "2.4.6-b2",
            "2.4.6-beta2.0",
            "2.4.6-beta2.1",
            "2.4.6-beta2-9",
            "2.4.6-beta2.10",
            "2.4.6-beta3",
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
            ("1.0.0-stable1", "1.0.0"),
            ("1.0.0b1", "1.0.0-BETA.1"),
            ("1.0.0_p1", "1.0.0-patch-1"),
            ("1.0.0-beta2.1", "1.0-b2-1"),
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
    fn a_lower_bound_without_a_stability_starts_at_the_dev_version() {
        let bound =
            |text| ComposerVersion::parse_lower_bound(text).unwrap_or_else(|| panic!("{text}"));
        for text in ["2.0.0-dev", "2.0.0-alpha1", "2.0.0-RC1", "2.0.0"] {
            assert!(parse(text) >= bound("2.0.0"), "{text}");
        }
        assert!(parse("1.9.9-p1") < bound("2.0.0"));
        assert!(parse("2.0.0-RC1") < bound("2.0.0-stable"));
        for text in ["2.0.0-beta2", "2.0.0-dev", "2.0.0-p1"] {
            assert_eq!(bound(text), parse(text), "{text}");
        }
        assert_eq!(ComposerVersion::parse_lower_bound("dev-master"), None);
    }

    #[test]
    fn a_branch_or_an_unknown_suffix_has_no_order() {
        for text in [
            "",
            "dev-master",
            "1.0.x-dev",
            "1.0-foo1",
            "1.0-beta2.x",
            "1.0-beta2..1",
            "2010-01-02",
        ] {
            assert_eq!(ComposerVersion::parse(text), None, "{text:?}");
        }
    }
}
