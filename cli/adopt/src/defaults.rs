use core::fmt;
use core::num::NonZeroUsize;
use core::time::Duration;

/// Dx output env.
pub const DX_OUTPUT_ENV: &str = "DX_OUTPUT";
/// Dx build slots env.
pub const DX_BUILD_SLOTS_ENV: &str = "DX_BUILD_SLOTS";
/// Dx build slots wait env.
pub const DX_BUILD_SLOTS_WAIT_ENV: &str = "DX_BUILD_SLOTS_WAIT";

/// Env defaults.
pub const ENV_DEFAULTS: [(&str, &str, &str); 3] = [
    (DX_OUTPUT_ENV, "--output", "mode"),
    (DX_BUILD_SLOTS_ENV, "--build-slots", "auto|n|off"),
    (DX_BUILD_SLOTS_WAIT_ENV, "--build-slots-wait", "duration"),
];

/// Max build slots.
pub const MAX_BUILD_SLOTS: usize = 1024;

/// Build slots.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BuildSlots {
    /// Auto.
    #[default]
    Auto,
    /// Count.
    Count(NonZeroUsize),
    /// Off.
    Off,
}

impl BuildSlots {
    /// Parse.
    #[inline]
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let lowered = text.trim().to_ascii_lowercase();
        match lowered.as_str() {
            "auto" => Some(Self::Auto),
            "off" => Some(Self::Off),
            digits if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) => {
                digits
                    .parse::<usize>()
                    .ok()
                    .filter(|count| *count <= MAX_BUILD_SLOTS)
                    .and_then(NonZeroUsize::new)
                    .map(Self::Count)
            }
            _ => None,
        }
    }
}

impl fmt::Display for BuildSlots {
    #[inline]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Auto => formatter.write_str("auto"),
            Self::Count(count) => write!(formatter, "{count}"),
            Self::Off => formatter.write_str("off"),
        }
    }
}

/// Parse wait.
#[inline]
#[must_use]
pub fn parse_wait(value: &str) -> Option<Duration> {
    let lowered = value.trim().to_ascii_lowercase();
    let (digits, unit) = match lowered.chars().last()? {
        's' => (lowered.strip_suffix('s')?, 1),
        'm' => (lowered.strip_suffix('m')?, 60),
        'h' => (lowered.strip_suffix('h')?, 3600),
        _ => (lowered.as_str(), 1),
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let seconds: u64 = digits.parse().ok()?;
    seconds.checked_mul(unit).map(Duration::from_secs)
}

/// Env string.
#[inline]
#[must_use]
pub fn env_string(get: &dyn Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    get(name).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|&&(key, _)| key == name)
                .map(|&(_, value)| value.to_owned())
        }
    }

    #[test]
    fn env_string_ignores_missing_and_empty_values() {
        let get = env_of(&[(DX_BUILD_SLOTS_ENV, "2"), (DX_OUTPUT_ENV, "")]);
        assert_eq!(env_string(&get, DX_BUILD_SLOTS_ENV), Some("2".to_owned()));
        assert_eq!(env_string(&get, DX_OUTPUT_ENV), None);
        assert_eq!(env_string(&get, "DX_MISSING"), None);
    }

    #[test]
    fn wait_parse_reads_seconds_and_suffixes() {
        assert_eq!(parse_wait("0"), Some(Duration::ZERO));
        assert_eq!(parse_wait("90"), Some(Duration::from_secs(90)));
        assert_eq!(parse_wait(" 30S "), Some(Duration::from_secs(30)));
        assert_eq!(parse_wait("5m"), Some(Duration::from_secs(300)));
        assert_eq!(parse_wait("2h"), Some(Duration::from_secs(7200)));
        for bad in ["", "m", "-1", "1.5", "5d", "forever"] {
            assert_eq!(parse_wait(bad), None, "{bad}");
        }
    }

    #[test]
    fn build_slots_parse_accepts_only_auto_off_and_counts() {
        let counted = |count: usize| BuildSlots::Count(NonZeroUsize::new(count).expect("count"));
        for (text, want) in [
            ("auto", Some(BuildSlots::Auto)),
            ("AUTO", Some(BuildSlots::Auto)),
            (" off ", Some(BuildSlots::Off)),
            ("2", Some(counted(2))),
            ("1024", Some(counted(1024))),
            ("0", None),
            ("-1", None),
            ("+2", None),
            ("many", None),
            ("2.5", None),
            ("1025", None),
            ("", None),
        ] {
            assert_eq!(BuildSlots::parse(text), want, "{text:?}");
        }
        for setting in [BuildSlots::Auto, BuildSlots::Off, counted(7)] {
            assert_eq!(BuildSlots::parse(&setting.to_string()), Some(setting));
        }
    }
}
