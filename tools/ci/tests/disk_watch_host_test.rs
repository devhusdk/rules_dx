#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::io::{BufRead as _, BufReader};
    use std::path::Path;
    use std::process::{Command, Stdio};

    fn watch(dir: &Path, vars: &[(&str, &str)]) -> Command {
        let mut command = dx_testing::script_command(&dir.join("bin"));
        let _command = command
            .arg(dx_testing::env_file("DX_DISK_WATCH_SCRIPT"))
            .arg(dx_testing::process_probe())
            .arg("--sleep-ms=600000")
            .env("DX_DISK_WATCH_PATHS", dx_testing::script_path(dir))
            .env("DX_DISK_WATCH_POLL_SECONDS", "0")
            .envs(vars.iter().copied());
        command
    }

    #[test]
    fn names_the_largest_processes_of_this_host_while_the_command_runs() {
        let dir = dx_test_scratch::tempdir("disk-watch-host");
        let gate = dir.path().join("gate");
        let mut child = watch(
            dir.path(),
            &[
                ("DX_DISK_WATCH_FLOOR_GB", "0"),
                ("DX_DISK_WATCH_MEM_FLOOR_MB", "1000000000"),
                ("DX_DISK_WATCH_MEM_STOP_MB", "0"),
            ],
        )
        .arg(format!("--gate={}", gate.display()))
        .stdout(Stdio::piped())
        .spawn()
        .expect("start disk_watch.sh");
        let mut lines = BufReader::new(child.stdout.take().expect("stdout"))
            .lines()
            .map(|line| line.expect("read a line"));
        let before: Vec<String> = lines
            .by_ref()
            .take_while(|line| !line.starts_with("largest processes "))
            .collect();
        let largest = lines.next().unwrap_or_default();
        fs::write(&gate, "").expect("end the command");
        let after: Vec<String> = lines.collect();
        let status = child.wait().expect("wait for disk_watch.sh");
        let out = format!("{before:?}\n{largest}\n{after:?}");
        assert!(status.success(), "{status}: {out}");
        assert!(
            before
                .iter()
                .any(|line| line.starts_with("memory: MemTotal: ")),
            "{out}"
        );
        let mut fields = largest.split_whitespace();
        let size: Option<u64> = fields.next().and_then(|field| field.parse().ok());
        let pid: Option<u32> = fields.next().and_then(|field| field.parse().ok());
        assert!(size > Some(0) && pid.is_some(), "{out}");
    }

    #[test]
    fn stops_the_command_when_the_disk_is_full() {
        let dir = dx_test_scratch::tempdir("disk-watch-host-floor");
        let done = watch(dir.path(), &[("DX_DISK_WATCH_FLOOR_GB", "1000000000")])
            .run_output()
            .expect("run disk_watch.sh");
        let out = String::from_utf8_lossy(&done.stdout);
        assert!(!done.status.success(), "{out}");
        assert!(out.contains("::error::less than 1000000000 GB"), "{out}");
        assert!(out.contains(": end, exit "), "{out}");
    }
}
