pub const EXECUTABLE_SUFFIXES: &[&str] = &[".exe", ".bat", ".cmd", ".com"];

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Arch {
    X86_64,
    Arm64,
}

impl Arch {
    #[must_use]
    #[inline]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.to_lowercase().as_str() {
            "x86_64" | "x64" | "amd64" => Some(Self::X86_64),
            "aarch64" | "arm64" => Some(Self::Arm64),
            _ => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Arm64 => "arm64",
        }
    }

    #[must_use]
    #[inline]
    pub const fn oci(self) -> &'static str {
        match self {
            Self::X86_64 => "amd64",
            Self::Arm64 => "arm64",
        }
    }
}

#[must_use]
#[inline]
pub fn host_arch(os: Os, arch: Arch, sysctl: &dyn Fn(&str) -> Option<String>) -> Arch {
    if os != Os::Macos || arch != Arch::X86_64 {
        return arch;
    }
    let on_apple_silicon = ["hw.optional.arm64", "sysctl.proc_translated"]
        .iter()
        .any(|key| sysctl(key).is_some_and(|value| value.trim() == "1"));
    if on_apple_silicon { Arch::Arm64 } else { arch }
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

/// Finds the first non-empty of HOME then USERPROFILE.
#[must_use]
#[inline]
pub fn home_with<T>(env_get: impl Fn(&str) -> Option<T>) -> Option<T>
where
    T: AsRef<std::ffi::OsStr>,
{
    ["HOME", "USERPROFILE"]
        .into_iter()
        .find_map(|name| env_get(name).filter(|value| !value.as_ref().is_empty()))
}

#[must_use]
#[inline]
pub fn home_path_with<T>(env_get: impl Fn(&str) -> Option<T>) -> Option<std::path::PathBuf>
where
    T: AsRef<std::ffi::OsStr>,
{
    home_with(env_get).map(|home| std::path::PathBuf::from(home.as_ref()))
}

#[must_use]
#[inline]
pub const fn home_var(os: Os) -> &'static str {
    match os {
        Os::Windows => "USERPROFILE",
        Os::Linux | Os::Macos => "HOME",
    }
}

/// Finds the non-empty home variable that `os` uses, returning the raw value.
#[must_use]
#[inline]
pub fn home_for<T>(env_get: impl Fn(&str) -> Option<T>, os: Os) -> Option<T>
where
    T: AsRef<std::ffi::OsStr>,
{
    env_get(home_var(os)).filter(|value| !value.as_ref().is_empty())
}

#[must_use]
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

    fn lookup<'pairs>(
        pairs: &'pairs [(&'pairs str, &'pairs str)],
    ) -> impl Fn(&str) -> Option<String> + 'pairs {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn home_for_reads_only_the_variable_of_the_os() {
        let both = [("HOME", "/h"), ("USERPROFILE", "C:\\u")];
        assert_eq!(home_for(lookup(&both), Os::Linux).as_deref(), Some("/h"));
        assert_eq!(home_for(lookup(&both), Os::Macos).as_deref(), Some("/h"));
        assert_eq!(
            home_for(lookup(&both), Os::Windows).as_deref(),
            Some("C:\\u")
        );
    }

    #[test]
    fn home_for_ignores_unset_and_empty_values() {
        let empty = [("HOME", ""), ("USERPROFILE", "")];
        assert_eq!(home_for(lookup(&empty), Os::Linux), None);
        assert_eq!(home_for(lookup(&empty), Os::Windows), None);
        let other = [("USERPROFILE", "C:\\u")];
        assert_eq!(home_for(lookup(&other), Os::Linux), None);
    }

    #[test]
    fn home_for_returns_relative_values_unfiltered() {
        let relative = [("HOME", "rel")];
        assert_eq!(
            home_for(lookup(&relative), Os::Linux).as_deref(),
            Some("rel")
        );
    }

    #[test]
    fn home_path_with_returns_the_first_non_empty_home_as_a_path() {
        let fallback = [("HOME", ""), ("USERPROFILE", "/u")];
        assert_eq!(
            home_path_with(lookup(&fallback)),
            Some(std::path::PathBuf::from("/u"))
        );
        assert_eq!(home_path_with(lookup(&[])), None);
    }

    #[test]
    fn home_var_names_the_variable_per_os() {
        assert_eq!(home_var(Os::Linux), "HOME");
        assert_eq!(home_var(Os::Macos), "HOME");
        assert_eq!(home_var(Os::Windows), "USERPROFILE");
    }

    #[test]
    fn home_with_prefers_home_then_userprofile() {
        let both = [("HOME", "/h"), ("USERPROFILE", "/u")];
        assert_eq!(home_with(lookup(&both)).as_deref(), Some("/h"));
        let fallback = [("HOME", ""), ("USERPROFILE", "/u")];
        assert_eq!(home_with(lookup(&fallback)).as_deref(), Some("/u"));
        assert_eq!(home_with(lookup(&[])), None);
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
    fn os_and_arch_accept_upstream_spellings() {
        assert_eq!(Os::parse("Linux"), Some(Os::Linux));
        assert_eq!(Os::parse("Darwin"), Some(Os::Macos));
        assert_eq!(Os::parse("win32"), Some(Os::Windows));
        assert_eq!(Os::parse("solaris"), None);
        assert_eq!(Arch::parse("AArch64"), Some(Arch::Arm64));
        assert_eq!(Arch::parse("AMD64"), Some(Arch::X86_64));
        assert_eq!(Arch::parse("x64"), Some(Arch::X86_64));
        assert_eq!(Arch::parse("sparc"), None);
        assert_eq!(Os::Macos.as_str(), "macos");
        assert_eq!(Arch::Arm64.as_str(), "arm64");
        assert_eq!(Arch::X86_64.as_str(), "x86_64");
        assert_eq!(Arch::X86_64.oci(), "amd64");
        assert_eq!(Arch::Arm64.oci(), "arm64");
    }

    #[test]
    fn host_arch_reports_arm64_under_translation() {
        let set = |key: &str| (key == "sysctl.proc_translated").then(|| "1\n".to_owned());
        let none = |_: &str| None;
        assert_eq!(host_arch(Os::Macos, Arch::X86_64, &set), Arch::Arm64);
        assert_eq!(host_arch(Os::Macos, Arch::X86_64, &none), Arch::X86_64);
        assert_eq!(host_arch(Os::Linux, Arch::X86_64, &set), Arch::X86_64);
        assert_eq!(host_arch(Os::Macos, Arch::Arm64, &none), Arch::Arm64);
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
    fn a_reserved_stem_is_rejected_whatever_the_suffix() {
        assert!(is_reserved_device("nul"));
        assert!(is_reserved_device("NUL.txt"));
        assert!(is_reserved_device("com1.log"));
        assert!(!is_reserved_device("console"));
        assert!(!is_reserved_device("pydoclint"));
    }

    #[test]
    fn the_filename_follows_the_named_platform() {
        assert_eq!(host_filename_for("python", Os::Windows), "python.exe");
        assert_eq!(host_filename_for("python", Os::Linux), "python");
        assert_eq!(host_filename_for("python", Os::Macos), "python");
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
