use dx_host_env::{Arch, host_arch as host_arch_for};
use dx_os_sys::host::sysctl_flag;
use dx_path::host::Os;
use std::env::consts::ARCH;
use std::env::consts::OS;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;

const DX_USAGE: &str = "dx <command> [flags] [scope ...] [-- bazel-options ...]";

const fn binary_arch() -> &'static str {
    ARCH
}

fn host_arch() -> Result<Arch, String> {
    let binary = Arch::parse(ARCH).ok_or_else(|| format!("unsupported binary arch {ARCH}"))?;
    let host = Os::parse(OS).ok_or_else(|| format!("unsupported host os {OS}"))?;
    Ok(host_arch_for(host, binary, &sysctl_flag))
}

#[cfg(target_os = "macos")]
fn translated() -> bool {
    sysctl_flag(c"sysctl.proc_translated")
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
    if Arch::parse(&machine) == Some(host_arch()?) && machine == binary_arch() {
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
        "preflight host={} translated={} host_arch={:?} binary_arch={}",
        OS,
        translated(),
        host_arch()?,
        binary_arch()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_testing::CommandExt as _;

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
        let scratch_tmp = dx_test_scratch::tempdir("preflight-host");
        let scratch = scratch_tmp.path().to_path_buf();
        let output = dx_testing::command_for(&dx, &[])
            .expect("dx command")
            .args(["completion", "bash"])
            .current_dir(&scratch)
            .run_output()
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
        assert_eq!(
            Some(host),
            Arch::parse(binary),
            "emulated execution: host {host:?} differs from binary {binary}"
        );
        assert!(
            !translated(),
            "emulated execution: {}",
            report().expect("report")
        );
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        assert!(
            sysctl_flag(c"hw.optional.arm64"),
            "hw.optional.arm64 must read 1 on Apple silicon"
        );
        drop(writeln!(io::stdout(), "{}", report().expect("report")));
    }
}
