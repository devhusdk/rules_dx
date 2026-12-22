pub const EXECUTABLE_SUFFIXES: &[&str] = &[".exe", ".bat", ".cmd", ".com"];

#[must_use]
#[inline]
pub fn host_filename_for(name: &str, os: Os) -> String {
    format!("{name}{}", os.exe_suffix())
}

#[must_use]
#[inline]
pub fn host_filename(name: &str) -> String {
    host_filename_for(name, Os::host())
}

#[must_use]
#[inline]
pub fn strip_executable_suffix(name: &str) -> &str {
    executable_suffix(name)
        .and_then(|suffix| name.split_at_checked(name.len() - suffix.len()))
        .map_or(name, |(stem, _)| stem)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Os {
    Linux,
    Macos,
    Windows,
}

impl Os {
    #[must_use]
    #[inline]
    pub const fn host() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Macos
        } else {
            Self::Linux
        }
    }

    #[must_use]
    #[inline]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_lowercase().as_str() {
            "linux" => Some(Self::Linux),
            "darwin" | "macos" => Some(Self::Macos),
            "windows" | "win32" => Some(Self::Windows),
            _ => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Windows => "windows",
        }
    }

    #[must_use]
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Linux => "Linux",
            Self::Macos => "macOS",
            Self::Windows => "Windows",
        }
    }

    #[must_use]
    #[inline]
    pub const fn exe_suffix(self) -> &'static str {
        match self {
            Self::Linux | Self::Macos => "",
            Self::Windows => ".exe",
        }
    }
}

#[must_use]
#[inline]
pub fn executable_suffix(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    EXECUTABLE_SUFFIXES
        .iter()
        .copied()
        .find(|suffix| lower.ends_with(suffix))
}

#[must_use]
#[inline]
pub const fn drive_prefix(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_prefix_is_the_two_byte_rule() {
        for path in ["C:", "C:/a", "C:relative", "c:/lowercase", "Z:/a"] {
            assert!(drive_prefix(path), "drive prefix missed: {path:?}");
        }
        for path in ["", "C", ":", "/C:/a", "1:/a", "src/a:b", "CC:/a"] {
            assert!(!drive_prefix(path), "drive prefix accepted: {path:?}");
        }
    }

    #[test]
    fn strip_executable_suffix_drops_only_a_known_suffix() {
        assert_eq!(strip_executable_suffix("git.exe"), "git");
        assert_eq!(strip_executable_suffix("git.EXE"), "git");
        assert_eq!(strip_executable_suffix("git"), "git");
        assert_eq!(strip_executable_suffix("git.sh"), "git.sh");
    }

    #[test]
    fn host_filename_follows_the_host() {
        assert_eq!(host_filename("tool"), host_filename_for("tool", Os::host()));
    }

    #[test]
    fn os_accepts_upstream_spellings() {
        assert_eq!(Os::parse("Linux"), Some(Os::Linux));
        assert_eq!(Os::parse("Darwin"), Some(Os::Macos));
        assert_eq!(Os::parse("win32"), Some(Os::Windows));
        assert_eq!(Os::parse("solaris"), None);
        assert_eq!(Os::Macos.as_str(), "macos");
    }

    #[test]
    fn a_matched_suffix_is_named() {
        assert_eq!(executable_suffix("python.exe"), Some(".exe"));
        assert_eq!(executable_suffix("prettier.EXE"), Some(".exe"));
        assert_eq!(executable_suffix("build.bat"), Some(".bat"));
        assert_eq!(executable_suffix("python"), None);
        assert_eq!(executable_suffix("pydoclint"), None);
    }

    #[test]
    fn the_filename_follows_the_named_platform() {
        assert_eq!(host_filename_for("python", Os::Windows), "python.exe");
        assert_eq!(host_filename_for("python", Os::Linux), "python");
        assert_eq!(host_filename_for("python", Os::Macos), "python");
    }
}
