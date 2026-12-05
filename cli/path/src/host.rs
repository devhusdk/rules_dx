/// Executable suffixes.
pub const EXECUTABLE_SUFFIXES: &[&str] = &[".exe", ".bat", ".cmd", ".com"];

/// Reserved stems.
pub const RESERVED_STEMS: &[&str] = &[
    "con",
    "prn",
    "aux",
    "nul",
    "com1",
    "com2",
    "com3",
    "com4",
    "com5",
    "com6",
    "com7",
    "com8",
    "com9",
    "lpt1",
    "lpt2",
    "lpt3",
    "lpt4",
    "lpt5",
    "lpt6",
    "lpt7",
    "lpt8",
    "lpt9",
    "com\u{b9}",
    "com\u{b2}",
    "com\u{b3}",
    "lpt\u{b9}",
    "lpt\u{b2}",
    "lpt\u{b3}",
];

#[must_use]
/// Host filename for.
#[inline]
pub fn host_filename_for(name: &str, windows: bool) -> String {
    if windows {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

#[must_use]
/// Executable suffix.
#[inline]
pub fn executable_suffix(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    EXECUTABLE_SUFFIXES
        .iter()
        .copied()
        .find(|suffix| lower.ends_with(suffix))
}

#[must_use]
/// Is reserved device.
#[inline]
pub fn is_reserved_device(name: &str) -> bool {
    let stem = name
        .split(['.', ':'])
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_lowercase();
    RESERVED_STEMS.contains(&stem.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matched_suffix_is_named() {
        assert_eq!(executable_suffix("python.exe"), Some(".exe"));
        assert_eq!(executable_suffix("prettier.EXE"), Some(".exe"));
        assert_eq!(executable_suffix("build.bat"), Some(".bat"));
        assert_eq!(executable_suffix("python"), None);
        assert_eq!(executable_suffix("pydoclint"), None);
    }

    #[test]
    fn a_reserved_stem_is_rejected_whatever_the_suffix() {
        assert!(is_reserved_device("nul"));
        assert!(is_reserved_device("NUL.txt"));
        assert!(is_reserved_device("com1.log"));
        assert!(!is_reserved_device("console"));
        assert!(!is_reserved_device("pydoclint"));
    }

    #[test]
    fn the_filename_follows_the_named_platform() {
        assert_eq!(host_filename_for("python", true), "python.exe");
        assert_eq!(host_filename_for("python", false), "python");
    }

    #[test]
    fn a_reserved_stem_with_trailing_spaces_or_dots_is_rejected() {
        for name in ["nul ", "NUL  .txt", "com1 ", "aux. ", "con.", "lpt9 .log"] {
            assert!(is_reserved_device(name), "{name:?}");
        }
        assert!(!is_reserved_device(" nul"));
        assert!(!is_reserved_device(""));
    }

    #[test]
    fn a_superscript_port_or_a_stream_suffix_is_still_a_device() {
        for name in [
            "COM\u{b9}",
            "com\u{b2}.txt",
            "LPT\u{b3}",
            "lpt\u{b9}.log",
            "nul:",
            "CON:stream",
            "aux :x",
        ] {
            assert!(is_reserved_device(name), "{name:?}");
        }
        assert!(!is_reserved_device("com\u{2074}"));
        assert!(!is_reserved_device("console:x"));
    }
}
