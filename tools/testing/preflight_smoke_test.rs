//! Preflight smoke test.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
use std::env::consts::ARCH;
use std::env::consts::OS;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
#[cfg(not(windows))]
use std::process::Command;

const DX_USAGE: &str = "dx <command> [flags] [scope ...] [-- bazel-options ...]";

const fn binary_arch() -> &'static str {
    ARCH
}

fn normalize_arch(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "amd64" | "x86_64" | "x86-64" => "x86_64".to_owned(),
        "arm64" | "aarch64" => "aarch64".to_owned(),
        "x86" | "i386" | "i686" => "x86".to_owned(),
        _ => lower,
    }
}

fn parse_sysctl_flag(raw: Option<&str>) -> Option<bool> {
    match raw?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

fn macos_host_arch(arm64: Option<bool>, uname: &str) -> String {
    if arm64 == Some(true) {
        "aarch64".to_owned()
    } else {
        normalize_arch(uname)
    }
}

#[cfg(target_os = "macos")]
fn sysctl(key: &str) -> Option<String> {
    let output = Command::new("/usr/sbin/sysctl")
        .args(["-n", key])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(not(windows))]
fn uname_m() -> Result<String, String> {
    let output = Command::new("uname")
        .arg("-m")
        .output()
        .map_err(|err| format!("uname -m must execute: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "uname -m failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(target_os = "macos")]
fn host_arch() -> Result<String, String> {
    Ok(macos_host_arch(
        parse_sysctl_flag(sysctl("hw.optional.arm64").as_deref()),
        &uname_m()?,
    ))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn host_arch() -> Result<String, String> {
    Ok(normalize_arch(&uname_m()?))
}

#[cfg(windows)]
fn host_arch() -> Result<String, String> {
    if let Ok(native) = std::env::var("PROCESSOR_ARCHITEW6432") {
        return Ok(normalize_arch(&native));
    }
    std::env::var("PROCESSOR_ARCHITECTURE")
        .map(|arch| normalize_arch(&arch))
        .map_err(|err| format!("PROCESSOR_ARCHITECTURE must be set: {err}"))
}

#[cfg(target_os = "macos")]
fn translated() -> bool {
    parse_sysctl_flag(sysctl("sysctl.proc_translated").as_deref()) == Some(true)
}

#[cfg(windows)]
fn translated() -> bool {
    std::env::var("PROCESSOR_ARCHITEW6432").is_ok()
}

#[cfg(not(any(windows, target_os = "macos")))]
const fn translated() -> bool {
    false
}

fn staged_machine(path: &Path) -> Result<String, String> {
    use std::io::Read as _;
    let mut head = Vec::with_capacity(4096);
    let _unused = File::open(path)
        .and_then(|file| file.take(4096).read_to_end(&mut head))
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    dx_testing_image::machine(&head)
        .ok_or_else(|| format!("{} is not an ELF, PE or thin Mach-O image", path.display()))
}

fn assert_native(name: &str, path: &Path) -> Result<(), String> {
    let machine = staged_machine(path)?;
    if machine == host_arch()? && machine == binary_arch() {
        return Ok(());
    }
    Err(format!(
        "{}: staged {name} at {} is {machine}",
        report()?,
        path.display()
    ))
}

fn report() -> Result<String, String> {
    Ok(format!(
        "preflight host={} translated={} host_arch={} binary_arch={}",
        OS,
        translated(),
        host_arch()?,
        binary_arch()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dx_builds_and_executes() {
        let dx = dx_testing::env_file("DX_PREFLIGHT_DX");
        assert_native("dx", &dx).expect("staged binary must be native");
        let run = dx_testing::run(&dx, &["--help"], &[]).expect("dx must execute");
        assert!(
            run.status.success(),
            "{}: dx --help failed: {}",
            report().expect("report"),
            run.combined()
        );
        assert!(
            run.stdout
                .lines()
                .any(|line| line.trim_end_matches('\r') == DX_USAGE),
            "{}: dx --help printed no {DX_USAGE:?} line: {}",
            report().expect("report"),
            run.combined()
        );
        drop(writeln!(io::stdout(), "{}", report().expect("report")));
    }

    #[test]
    fn dx_passes_host_check() {
        let dx = dx_testing::env_file("DX_PREFLIGHT_DX");
        let scratch_tmp = dx_test_scratch::scratch("preflight-host").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let output = dx_testing::command_for(&dx, &[])
            .expect("dx command")
            .args(["completion", "bash"])
            .current_dir(&scratch)
            .output()
            .expect("dx must execute");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stdout.contains("unsupported_platform") && !stderr.contains("unsupported_platform"),
            "{}: dx refused its own host: {stdout}{stderr}",
            report().expect("report")
        );
        assert!(
            output.status.success(),
            "{}: dx completion bash failed: {stdout}{stderr}",
            report().expect("report")
        );
        assert!(
            !stdout.trim().is_empty(),
            "{}: empty completion",
            report().expect("report")
        );
        drop(writeln!(io::stdout(), "{}", report().expect("report")));
    }

    #[test]
    fn native_fixture_builds_and_runs() {
        let hello = dx_testing::env_file("DX_PREFLIGHT_HELLO");
        assert_native("hello", &hello).expect("staged binary must be native");
        let run = dx_testing::run(&hello, &[], &[]).expect("hello must execute");
        assert!(
            run.status.success(),
            "{}: hello failed: {}",
            report().expect("report"),
            run.combined()
        );
        assert_eq!(
            run.stdout.trim_end_matches(['\r', '\n']),
            "hello 42",
            "{}: unexpected hello output",
            report().expect("report")
        );
        drop(writeln!(io::stdout(), "{}", report().expect("report")));
    }

    #[test]
    fn reports_host_and_binary_architecture() {
        let binary = binary_arch();
        assert!(
            matches!(binary, "x86_64" | "aarch64"),
            "unexpected binary arch {binary}"
        );
        let host = host_arch().expect("host arch");
        assert!(
            matches!(host.as_str(), "x86_64" | "aarch64"),
            "unexpected host arch {host}"
        );
        assert_eq!(
            host.as_str(),
            binary,
            "emulated execution: host {host} differs from binary {binary}"
        );
        assert!(
            !translated(),
            "emulated execution: {}",
            report().expect("report")
        );
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        assert_eq!(
            parse_sysctl_flag(sysctl("hw.optional.arm64").as_deref()),
            Some(true),
            "hw.optional.arm64 must read 1 on Apple silicon"
        );
        drop(writeln!(io::stdout(), "{}", report().expect("report")));
    }

    #[test]
    fn sysctl_flags_parse() {
        assert_eq!(parse_sysctl_flag(Some("1\n")), Some(true));
        assert_eq!(parse_sysctl_flag(Some("0")), Some(false));
        assert_eq!(parse_sysctl_flag(Some("")), None);
        assert_eq!(parse_sysctl_flag(None), None);
        assert_eq!(parse_sysctl_flag(Some("garbage")), None);
    }

    #[test]
    fn macos_host_arch_prefers_hw_optional_arm64() {
        assert_eq!(macos_host_arch(Some(true), "x86_64"), "aarch64");
        assert_eq!(macos_host_arch(None, "arm64"), "aarch64");
        assert_eq!(macos_host_arch(Some(false), "x86_64"), "x86_64");
    }
}
