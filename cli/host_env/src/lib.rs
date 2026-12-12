use dx_path::host::Os;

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
    if matches!(os, Os::Windows) {
        "USERPROFILE"
    } else {
        "HOME"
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
    fn host_arch_reports_arm64_under_translation() {
        let set = |key: &str| (key == "sysctl.proc_translated").then(|| "1\n".to_owned());
        let none = |_: &str| None;
        assert_eq!(host_arch(Os::Macos, Arch::X86_64, &set), Arch::Arm64);
        assert_eq!(host_arch(Os::Macos, Arch::X86_64, &none), Arch::X86_64);
        assert_eq!(host_arch(Os::Linux, Arch::X86_64, &set), Arch::X86_64);
        assert_eq!(host_arch(Os::Macos, Arch::Arm64, &none), Arch::Arm64);
    }

    #[test]
    fn arch_accepts_upstream_spellings() {
        assert_eq!(Arch::parse("AArch64"), Some(Arch::Arm64));
        assert_eq!(Arch::parse("AMD64"), Some(Arch::X86_64));
        assert_eq!(Arch::parse("x64"), Some(Arch::X86_64));
        assert_eq!(Arch::parse("sparc"), None);
        assert_eq!(Arch::Arm64.as_str(), "arm64");
        assert_eq!(Arch::X86_64.as_str(), "x86_64");
        assert_eq!(Arch::X86_64.oci(), "amd64");
        assert_eq!(Arch::Arm64.oci(), "arm64");
    }
}
