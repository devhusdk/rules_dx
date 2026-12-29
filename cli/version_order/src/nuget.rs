#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Digits {
    len: usize,
    text: String,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Label {
    Numeric(Digits),
    Text(String),
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct NugetVersion {
    parts: Vec<Digits>,
    stable: bool,
    labels: Vec<Label>,
}

const MAX_LEN: usize = 256;

const PARTS: usize = 4;

impl Digits {
    fn parse(text: &str) -> Option<Self> {
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let digits = text.trim_start_matches('0');
        Some(Self {
            len: digits.len(),
            text: digits.to_owned(),
        })
    }
}

impl Label {
    fn parse(text: &str) -> Option<Self> {
        let valid = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
        if text.is_empty() || !text.bytes().all(valid) {
            return None;
        }
        Some(
            Digits::parse(text)
                .map_or_else(|| Self::Text(text.to_ascii_lowercase()), Self::Numeric),
        )
    }
}

impl NugetVersion {
    #[must_use]
    #[inline]
    pub fn parse(version: &str) -> Option<Self> {
        let trimmed = version.trim();
        if trimmed.len() > MAX_LEN {
            return None;
        }
        let ordered = trimmed
            .split_once('+')
            .map_or(trimmed, |(before, _)| before);
        let (release, prerelease) = match ordered.split_once('-') {
            Some((before, after)) => (before, Some(after)),
            None => (ordered, None),
        };
        let mut parts = release
            .split('.')
            .map(Digits::parse)
            .collect::<Option<Vec<_>>>()?;
        if parts.len() > PARTS {
            return None;
        }
        parts.resize(
            PARTS,
            Digits {
                len: 0,
                text: String::new(),
            },
        );
        let labels = prerelease.map_or_else(
            || Some(Vec::new()),
            |text| text.split('.').map(Label::parse).collect(),
        )?;
        Some(Self {
            parts,
            stable: prerelease.is_none(),
            labels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_LEN, NugetVersion};

    fn parse(text: &str) -> NugetVersion {
        NugetVersion::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn versions_sort_in_nuget_order() {
        let sorted = [
            "1.0.0-1",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.9",
            "1.0.0-alpha.10",
            "1.0.0-beta",
            "1.0.0",
            "1.0.0.1",
            "1.9",
            "1.10",
            "99999999999999999999.0",
        ];
        for pair in sorted.windows(2) {
            let [low, high] = pair else { continue };
            assert!(parse(low) < parse(high), "{low} {high}");
        }
    }

    #[test]
    fn equal_spellings_compare_equal() {
        for (left, right) in [
            ("1.0", "1.0.0.0"),
            ("1.01.1", "1.1.1"),
            ("1.0.0-ALPHA", "1.0.0-alpha"),
            ("1.0.0+build", "1.0.0"),
        ] {
            assert_eq!(parse(left), parse(right), "{left} {right}");
        }
    }

    #[test]
    fn the_longest_accepted_version_is_max_len_bytes() {
        let longest = format!("1.0-{}", "a".repeat(MAX_LEN - 4));
        assert!(NugetVersion::parse(&longest).is_some());
        assert_eq!(NugetVersion::parse(&format!("{longest}a")), None);
    }

    #[test]
    fn other_text_is_no_version() {
        for text in [
            "",
            "1.",
            "1..2",
            "1.2.3.4.5",
            "1.*",
            "1.0-",
            "1.0-a..b",
            "[1.0]",
            "v1",
            "1.0-a_b",
        ] {
            assert_eq!(NugetVersion::parse(text), None, "{text:?}");
        }
    }
}
