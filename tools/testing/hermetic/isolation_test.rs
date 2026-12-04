//! Isolation denies network, masks ambient tools and config, and keeps the real user.
#![cfg(unix)]
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

use serde_json as _;
use tempfile as _;

#[cfg(test)]
mod tests {
    use core::slice;
    use hermetic::{
        AMBIENT_TOOLS, Isolation, Net, SHIM, TOOL_DIRS, ambient_tools, capture, markers, preflight,
    };
    use std::env::consts;
    use std::fmt::Write as _;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn inside(isolation: &Isolation, net: Net, script: &str) -> hermetic::Outcome {
        let argv = vec!["/bin/bash".to_owned(), "-c".to_owned(), script.to_owned()];
        capture(isolation.command(net, &argv)).expect("isolated shell starts")
    }

    fn probe_script(isolation: &Isolation, home: &Path, tool: &str, macos: bool) -> String {
        let home_text = home.to_string_lossy();
        let devices = if macos {
            ""
        } else {
            "echo devices=$(tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' ' | tr '\\n' ,)\n"
        };
        let mut sdk = String::new();
        for dir in &isolation.sdk_dirs {
            let separator = if sdk.is_empty() { "" } else { " " };
            drop(write!(sdk, "{separator}'{}'", dir.display()));
        }
        format!(
            "(exec 3<>/dev/tcp/1.1.1.1/443) && echo network=open\n\
             echo uid=$(id -u)\n\
             {devices}\
             echo cargo=$(ls -A '{home_text}/.cargo' 2>/dev/null | wc -l | tr -d ' ')\n\
             echo netrc=$(cat '{home_text}/.netrc' 2>/dev/null | wc -c | tr -d ' ')\n\
             echo sdk=$(find {sdk} -mindepth 1 2>/dev/null | wc -l | tr -d ' ')\n\
             {tool} --version\n\
             echo tool_exit=$?\n",
        )
    }

    fn real_uid(macos: bool) -> String {
        if macos {
            let id = Command::new("/usr/bin/id")
                .arg("-u")
                .output()
                .expect("id -u");
            String::from_utf8_lossy(&id.stdout).trim().to_owned()
        } else {
            fs::read_to_string("/proc/self/status")
                .ok()
                .and_then(|status| hermetic::status_id(&status, "Uid:"))
                .expect("own uid")
                .to_string()
        }
    }

    fn assert_host_network_kept(isolation: &Isolation) {
        let allowed = inside(
            isolation,
            Net::Allowed,
            "tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' ' | tr '\\n' ,",
        );
        assert_eq!(allowed.exit, 0_i32, "{allowed:?}");
        let host = fs::read_to_string("/proc/net/dev").expect("host devices");
        let expected: String = host
            .lines()
            .skip(2)
            .filter_map(|line| line.split(':').next())
            .fold(String::new(), |mut devices, name| {
                drop(write!(devices, "{},", name.trim()));
                devices
            });
        assert_eq!(allowed.stdout, expected, "fetch keeps the host network");
    }

    #[test]
    fn isolation_denies_network_masks_tools_and_config_and_keeps_the_real_user() {
        let scratch = dx_test_scratch::scratch("isolation-probe").expect("scratch directory");
        let root = scratch.path().join("isolation probe");
        fs::create_dir_all(&root).expect("scratch root");
        let shim = root.join("ambient-tool");
        fs::write(&shim, SHIM).expect("shim");
        fs::set_permissions(&shim, Permissions::from_mode(0o755)).expect("shim mode");
        let home = root.join("real home");
        fs::create_dir_all(home.join(".cargo/bin")).expect("cargo home");
        fs::write(home.join(".cargo/config.toml"), "[build]\n").expect("cargo config");
        fs::write(home.join(".netrc"), "machine example.com login me\n").expect("netrc");
        let isolation = Isolation::plan(&shim, slice::from_ref(&shim), Some(&home)).expect("plan");
        assert_eq!(isolation.home_dirs, vec![home.join(".cargo")]);
        assert_eq!(isolation.home_files, vec![home.join(".netrc")]);
        preflight(&isolation).expect("namespaces are available");
        let dirs: Vec<PathBuf> = TOOL_DIRS.iter().map(PathBuf::from).collect();
        let (tool, _) = ambient_tools(&dirs, AMBIENT_TOOLS)
            .into_iter()
            .find(|&(_, ref path)| isolation.tools.contains(path))
            .expect("this host has an ambient tool to mask");
        let macos = cfg!(target_os = "macos");
        let (ambient_marker, network_marker, _) = markers(consts::OS);
        let script = probe_script(&isolation, &home, &tool, macos);
        let denied = inside(&isolation, Net::Denied, &script);
        assert_eq!(denied.exit, 0_i32, "{denied:?}");
        let uid = real_uid(macos);
        let mut expected_lines = vec![
            format!("uid={uid}"),
            "cargo=0".to_owned(),
            "netrc=0".to_owned(),
            format!("tool_exit={}", if macos { 126_i32 } else { 97_i32 }),
        ];
        if !macos {
            expected_lines.push("devices=lo,".to_owned());
        }
        for line in expected_lines {
            assert!(
                denied.stdout.lines().any(|out| out == line),
                "missing {line}: {denied:?}"
            );
        }
        if !isolation.sdk_dirs.is_empty() {
            assert!(
                denied.stdout.lines().any(|out| out == "sdk=0"),
                "{denied:?}"
            );
        }
        assert!(!denied.stdout.contains("network=open"), "{denied:?}");
        assert!(denied.stderr.contains(network_marker), "{denied:?}");
        assert!(denied.stderr.contains(ambient_marker), "{denied:?}");
        if !macos {
            assert_host_network_kept(&isolation);
        }
        assert!(
            Path::new(&home)
                .join(".netrc")
                .metadata()
                .expect("netrc")
                .len()
                > 0
        );
    }
}
