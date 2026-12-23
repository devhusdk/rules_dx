use crate::Numbers;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Stage {
    Trial(u64),
    Release,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct CpanVersion {
    numbers: Numbers,
    stage: Stage,
}

impl CpanVersion {
    #[must_use]
    #[inline]
    pub fn without_trial(text: &str) -> &str {
        text.split_once("-TRIAL")
            .map_or(text, |(version, _)| version)
    }

    #[must_use]
    #[inline]
    pub fn parse(text: &str) -> Option<Self> {
        let (version, stage) = match text.split_once("-TRIAL") {
            Some((version, "")) => (version, Stage::Trial(0)),
            Some((version, number)) => (version, Stage::Trial(number.parse().ok()?)),
            None => (text, Stage::Release),
        };
        Some(Self {
            numbers: numbers(&version.replace('_', ""))?,
            stage,
        })
    }
}

fn numbers(version: &str) -> Option<Numbers> {
    let bare = version.strip_prefix(['v', 'V']).unwrap_or(version);
    if bare.len() < version.len() || version.matches('.').count() > 1 {
        return Numbers::parse(bare, &['.']).map(Numbers::without_trailing_zeros);
    }
    let (whole, fraction) = version.split_once('.').unwrap_or((version, ""));
    if !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut parts = vec![whole.parse().ok()?];
    for chunk in fraction.as_bytes().chunks(3) {
        parts.push(
            format!("{:0<3}", String::from_utf8_lossy(chunk))
                .parse()
                .ok()?,
        );
    }
    Some(Numbers::new(parts).without_trailing_zeros())
}

#[cfg(test)]
mod tests {
    use super::CpanVersion;

    fn parse(text: &str) -> CpanVersion {
        CpanVersion::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn versions_order_as_in_perl() {
        for (lower, higher) in [
            ("1.09", "1.10"),
            ("1.10", "1.9"),
            ("1.23", "1.23_01"),
            ("1.23_01", "1.24"),
            ("v1.0.35", "v1.0.36"),
            ("v1.9.0", "v1.10.0"),
            ("v1.2.3", "1.3"),
            ("20260825", "20260826"),
        ] {
            assert!(parse(lower) < parse(higher), "{lower} and {higher}");
        }
        for (left, right) in [
            ("0.5", "0.500"),
            ("1.23_01", "1.2301"),
            ("v1.2.3_4", "v1.2.34"),
            ("1.2", "v1.200.0"),
            ("v1.2", "1.2.0"),
        ] {
            assert_eq!(parse(left), parse(right), "{left} and {right}");
        }
    }

    #[test]
    fn a_trial_release_sorts_just_below_its_release() {
        for ascending in [
            ["v1.2.2", "v1.2.3-TRIAL", "v1.2.3-TRIAL2", "v1.2.3"],
            ["1.22", "1.23-TRIAL", "1.23-TRIAL10", "1.23"],
        ] {
            for (lower, higher) in ascending.iter().zip(ascending.iter().skip(1)) {
                assert!(parse(lower) < parse(higher), "{lower} and {higher}");
            }
        }
    }

    #[test]
    fn the_trial_marker_can_be_left_out() {
        for (text, expected) in [
            ("1.23-TRIAL", "1.23"),
            ("v1.2.3-TRIAL2", "v1.2.3"),
            ("1.23_01", "1.23_01"),
        ] {
            assert_eq!(CpanVersion::without_trial(text), expected);
        }
    }

    #[test]
    fn other_text_has_no_order() {
        for text in ["", "undef", "1.2x", "1.2-RC1", "1.2-TRIALS", "-TRIAL"] {
            assert_eq!(CpanVersion::parse(text), None, "{text:?}");
        }
    }
}
