use core::num::NonZeroUsize;
use std::{env, fs, thread};

use dx_shim::protocol;

#[must_use]
pub(crate) fn canonical_cpu(raw: &str) -> Option<&'static str> {
    let lowered = raw.to_lowercase();
    match lowered.as_str() {
        "x86_64" | "x64" | "amd64" => Some("x86_64"),
        "aarch64" | "arm64" => Some("arm64"),
        _ => None,
    }
}

#[must_use]
pub(crate) fn canonical_os(raw: &str) -> Option<&'static str> {
    let lowered = raw.to_lowercase();
    match lowered.as_str() {
        "linux" => Some("linux"),
        "darwin" | "macos" => Some("macos"),
        "windows" | "win32" => Some("windows"),
        _ => None,
    }
}

fn display_host(os: &str, arch: &str) -> String {
    let label = match os {
        "linux" => "Linux",
        "macos" => "macOS",
        "windows" => "Windows",
        other => other,
    };
    let cpu = canonical_cpu(arch).unwrap_or(arch);
    format!("{label} {cpu}")
}

#[must_use]
#[inline]
pub fn host_refusal() -> Option<String> {
    let (os, arch) = protocol::host_platform();
    refusal(os, arch)
}

#[must_use]
#[inline]
pub fn platform_key(os_raw: &str, cpu_raw: &str) -> Option<String> {
    match (canonical_os(os_raw), canonical_cpu(cpu_raw)) {
        (Some(os), Some(cpu)) => Some(format!("{os}_{cpu}")),
        _ => None,
    }
}

fn qualified_host_list() -> String {
    let names: Vec<String> = qualified_hosts()
        .iter()
        .map(|&(os, arch)| display_host(os, arch))
        .collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{}, and {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

#[must_use]
pub(crate) const fn qualified_hosts() -> &'static [(&'static str, &'static str)] {
    &[
        ("linux", "x86_64"),
        ("linux", "aarch64"),
        ("macos", "aarch64"),
        ("macos", "x86_64"),
        ("windows", "x86_64"),
        ("windows", "aarch64"),
    ]
}

#[must_use]
#[inline]
pub fn refusal(os: &str, arch: &str) -> Option<String> {
    match platform_key(os, arch) {
        Some(key) if supported_execution_keys().contains(&key) => None,
        _ => Some(format!(
            "{os}/{arch} is not a supported host; dx runs on {} (unsupported_platform)",
            qualified_host_list()
        )),
    }
}

#[must_use]
pub(crate) fn supported_execution_keys() -> Vec<String> {
    qualified_hosts()
        .iter()
        .filter_map(|&(os, arch)| platform_key(os, arch))
        .collect()
}

#[must_use]
#[inline]
pub fn bench_host() -> String {
    let (os, arch) = protocol::host_platform();
    let model = match os {
        "macos" => protocol::read_sysctl("machdep.cpu.brand_string"),
        "windows" => env::var("PROCESSOR_IDENTIFIER").ok(),
        _ => fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|info| cpuinfo_model(&info)),
    };
    let cores = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    bench_host_class(os, arch, model.as_deref().unwrap_or(""), cores)
}

fn cpuinfo_model(info: &str) -> Option<String> {
    let field = |key: &str| {
        info.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            (name.trim() == key).then(|| value.trim().to_owned())
        })
    };
    field("model name").or_else(|| {
        let implementer = field("CPU implementer")?;
        let part = field("CPU part")?;
        Some(format!("{implementer} {part}"))
    })
}

fn bench_host_class(os: &str, arch: &str, model: &str, cores: usize) -> String {
    let mut slug = String::new();
    for ch in model.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    let name = if slug.is_empty() { "unknown" } else { slug };
    let os_key = canonical_os(os).unwrap_or(os);
    let cpu = canonical_cpu(arch).unwrap_or(arch);
    format!("{os_key}-{cpu}-{name}-{cores}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_adopt::status;
    use dx_shim::protocol::effective_arch;

    #[test]
    fn bench_host_class_names_os_arch_model_and_cores() {
        assert_eq!(
            bench_host_class(
                "linux",
                "x86_64",
                "Intel(R) Core(TM) i7-12700H @ 2.30GHz",
                20
            ),
            "linux-x86_64-intel-r-core-tm-i7-12700h-2-30ghz-20"
        );
        assert_eq!(
            bench_host_class("macos", "aarch64", "Apple M2 Pro\n", 12),
            "macos-arm64-apple-m2-pro-12"
        );
        assert_eq!(
            bench_host_class("windows", "x86_64", "", 4),
            "windows-x86_64-unknown-4"
        );
    }

    #[test]
    fn cpuinfo_model_reads_x86_and_arm_fields() {
        assert_eq!(
            cpuinfo_model("processor\t: 0\nmodel name\t: AMD EPYC 7B13\n"),
            Some("AMD EPYC 7B13".to_owned())
        );
        assert_eq!(
            cpuinfo_model("processor\t: 0\nCPU implementer\t: 0x41\nCPU part\t: 0xd0c\n"),
            Some("0x41 0xd0c".to_owned())
        );
        assert_eq!(cpuinfo_model("processor\t: 0\n"), None);
    }

    #[test]
    fn bench_host_is_a_plain_slug() {
        let host = bench_host();
        assert!(
            host.chars().all(|ch| ch.is_ascii_lowercase()
                || ch.is_ascii_digit()
                || matches!(ch, '-' | '_')),
            "{host}"
        );
    }

    #[test]
    fn adopt_status_accepts_every_qualified_host() {
        for &(os, arch) in qualified_hosts() {
            assert_eq!(
                status::host_check(os, arch).status,
                "ok",
                "dx status must accept qualified host {os}/{arch}"
            );
        }
    }

    #[test]
    fn arm64_host_is_qualified() {
        assert_eq!(refusal("linux", "aarch64"), None);
    }

    #[test]
    fn canonical_keys_match_supported_execution_set() {
        assert_eq!(
            supported_execution_keys(),
            vec![
                "linux_x86_64".to_owned(),
                "linux_arm64".to_owned(),
                "macos_arm64".to_owned(),
                "macos_x86_64".to_owned(),
                "windows_x86_64".to_owned(),
                "windows_arm64".to_owned()
            ]
        );
        assert_eq!(
            platform_key("linux", "aarch64"),
            Some("linux_arm64".to_owned())
        );
        assert_eq!(
            platform_key("darwin", "arm64"),
            Some("macos_arm64".to_owned())
        );
        assert_eq!(platform_key("solaris", "sparc"), None);
    }

    #[test]
    fn canonical_mapping_accepts_upstream_spellings() {
        assert_eq!(canonical_os("Linux"), Some("linux"));
        assert_eq!(canonical_os("Darwin"), Some("macos"));
        assert_eq!(canonical_os("macos"), Some("macos"));
        assert_eq!(canonical_os("windows"), Some("windows"));
        assert_eq!(canonical_os("win32"), Some("windows"));
        assert_eq!(canonical_cpu("AArch64"), Some("arm64"));
        assert_eq!(canonical_cpu("arm64"), Some("arm64"));
        assert_eq!(canonical_cpu("x86_64"), Some("x86_64"));
        assert_eq!(canonical_cpu("AMD64"), Some("x86_64"));
        assert_eq!(canonical_cpu("x64"), Some("x86_64"));
        assert_eq!(canonical_os("solaris"), None);
        assert_eq!(canonical_cpu("sparc"), None);
    }

    #[test]
    fn host_refusal_agrees_with_host_refusal_contract() {
        let (os, arch) = protocol::host_platform();
        assert_eq!(host_refusal(), refusal(os, arch));
    }

    #[test]
    fn intel_mac_runs_as_x86_64() {
        for set in [
            &[][..],
            &[("hw.optional.arm64", "0"), ("sysctl.proc_translated", "0")][..],
        ] {
            let arch = effective_arch("macos", "x86_64", &sysctl_with(set));
            assert_eq!(arch, "x86_64");
            assert_eq!(refusal("macos", arch), None);
        }
    }

    #[test]
    fn macos_arm64_host_is_qualified() {
        assert_eq!(refusal("macos", "aarch64"), None);
    }

    #[test]
    fn macos_x86_64_host_is_qualified() {
        assert_eq!(refusal("macos", "x86_64"), None);
    }

    #[test]
    fn other_hosts_ignore_sysctl() {
        let never = |key: &str| -> Option<String> { panic!("sysctl {key} probed") };
        for (os, arch) in [
            ("linux", "x86_64"),
            ("linux", "aarch64"),
            ("windows", "x86_64"),
            ("macos", "aarch64"),
        ] {
            assert_eq!(effective_arch(os, arch, &never), arch);
        }
    }

    #[test]
    fn qualified_set_matches_released_hosts() {
        assert_eq!(
            qualified_hosts(),
            &[
                ("linux", "x86_64"),
                ("linux", "aarch64"),
                ("macos", "aarch64"),
                ("macos", "x86_64"),
                ("windows", "x86_64"),
                ("windows", "aarch64")
            ]
        );
    }

    #[test]
    fn refusal_names_every_qualified_host() {
        let message = refusal("linux", "riscv64").expect("riscv64 must be refused");
        assert!(
            message.ends_with(
                "dx runs on Linux x86_64, Linux arm64, macOS arm64, macOS x86_64, Windows x86_64, and Windows arm64 (unsupported_platform)"
            ),
            "{message}"
        );
        for &(os, arch) in qualified_hosts() {
            assert!(message.contains(&display_host(os, arch)), "{message}");
        }
    }

    #[test]
    fn rosetta_on_apple_silicon_is_accepted() {
        for set in [
            &[("hw.optional.arm64", "1\n")][..],
            &[("hw.optional.arm64", "0"), ("sysctl.proc_translated", "1")][..],
        ] {
            let arch = effective_arch("macos", "x86_64", &sysctl_with(set));
            assert_eq!(arch, "aarch64");
            assert_eq!(refusal("macos", arch), None);
        }
    }

    #[test]
    fn seed_host_is_qualified() {
        assert_eq!(refusal("linux", "x86_64"), None);
    }

    fn sysctl_with<'a>(set: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| {
            set.iter()
                .find(|&&(name, _)| name == key)
                .map(|&(_, value)| value.to_owned())
        }
    }

    #[test]
    fn unqualified_hosts_are_refused_with_pointer() {
        for (os, arch) in [("linux", "riscv64"), ("macos", "powerpc")] {
            let message = refusal(os, arch).expect("unqualified host must be refused");
            assert!(message.ends_with("(unsupported_platform)"), "{message}");
            assert!(message.contains(&format!("{os}/{arch}")), "{message}");
        }
    }

    #[test]
    fn windows_arm64_host_is_qualified() {
        assert_eq!(refusal("windows", "aarch64"), None);
    }

    #[test]
    fn windows_x86_64_host_is_qualified() {
        assert_eq!(refusal("windows", "x86_64"), None);
    }
}
