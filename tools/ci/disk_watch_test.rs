#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use std::process::{Command, Output};

    fn watch(roots: &str, vars: &[(&str, &str)], command: &[&str]) -> Output {
        Command::new("bash")
            .arg(dx_testing::env_file("DX_DISK_WATCH_SCRIPT"))
            .args(command)
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("DX_DISK_WATCH_PATHS", roots)
            .envs(vars.iter().copied())
            .run_output()
            .expect("run disk_watch.sh")
    }

    fn text(done: &Output) -> String {
        format!(
            "{}{}",
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr)
        )
    }

    fn sized(out: &str, dir: &Path) -> bool {
        out.lines()
            .any(|line| line.ends_with(&format!("\t{}", dir.display())))
    }

    fn fifos(dir: &Path, names: &[&str]) -> String {
        let done = Command::new("mkfifo")
            .args(names.iter().map(|name| dir.join(name)))
            .run_output()
            .expect("run mkfifo");
        assert!(done.status.success(), "{}", text(&done));
        dir.display().to_string()
    }

    const POLL_TWICE: &str =
        "for _ in 1 2; do echo tick > \"$0/tick\"; read -r _ < \"$0/ack\"; done";

    fn roots(dir: &Path) -> String {
        format!("{} {}", dir.display(), dir.join("missing").display())
    }

    #[test]
    fn without_roots_it_only_runs_the_command() {
        let done = watch("", &[], &["sh", "-c", "echo ran; exit 3"]);
        assert_eq!(done.status.code(), Some(3), "{}", text(&done));
        assert_eq!(text(&done), "ran\n");
    }

    #[test]
    fn reports_the_roots_at_start_and_end_and_keeps_the_exit_code() {
        let dir = dx_test_scratch::tempdir("disk-watch");
        let done = watch(&roots(dir.path()), &[], &["sh", "-c", "echo ran; exit 3"]);
        let out = text(&done);
        assert_eq!(done.status.code(), Some(3), "{out}");
        assert!(out.contains(": start\n"), "{out}");
        assert!(out.contains(": end, exit 3\n"), "{out}");
        assert!(out.contains("Avail"), "{out}");
        assert!(!sized(&out, dir.path()), "{out}");
        assert!(!out.contains("missing"), "{out}");
    }

    #[test]
    fn reports_memory_beside_the_disk() {
        let dir = dx_test_scratch::tempdir("disk-watch-memory");
        let meminfo = dir.path().join("meminfo");
        std::fs::write(
            &meminfo,
            "MemTotal:       16777216 kB\nMemFree:          524288 kB\nMemAvailable:    1048576 kB\nSwapTotal:             0 kB\nSwapFree:              0 kB\n",
        )
        .expect("write meminfo");
        let meminfo = meminfo.display().to_string();
        let done = watch(
            &roots(dir.path()),
            &[("DX_DISK_WATCH_MEMINFO", &meminfo)],
            &["true"],
        );
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert!(
            out.contains(
                "memory: MemTotal: 16384 MB MemAvailable: 1024 MB SwapTotal: 0 MB SwapFree: 0 MB\n"
            ),
            "{out}"
        );
    }

    #[test]
    fn reports_the_largest_processes_while_memory_is_low() {
        let dir = dx_test_scratch::tempdir("disk-watch-low-memory");
        let meminfo = dir.path().join("meminfo");
        std::fs::write(
            &meminfo,
            "MemTotal:       16777216 kB\nMemAvailable:    1048576 kB\nSwapFree:              0 kB\n",
        )
        .expect("write meminfo");
        let pressure = dir.path().join("pressure");
        std::fs::create_dir_all(&pressure).expect("pressure dir");
        std::fs::write(
            pressure.join("memory"),
            "some avg10=40.00 avg60=20.00 avg300=5.00 total=1\n",
        )
        .expect("write pressure");
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).expect("bin dir");
        std::fs::write(
            bin.join("ps"),
            "#!/bin/sh\nprintf '   2048 4243 sh -c true\\n10485760 4242 julia --project=. runtests.jl\\n'\n",
        )
        .expect("write ps");
        std::fs::set_permissions(bin.join("ps"), std::fs::Permissions::from_mode(0o755))
            .expect("make ps runnable");
        let suite = dir.path().join("suite");
        let proc_root = dir.path().join("proc");
        std::fs::create_dir_all(proc_root.join("4242")).expect("proc dir");
        std::os::unix::fs::symlink(&suite, proc_root.join("4242/cwd")).expect("cwd link");
        let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
        let meminfo = meminfo.display().to_string();
        let pressure = pressure.display().to_string();
        let proc_root = proc_root.display().to_string();
        let ticks = fifos(dir.path(), &["tick", "ack"]);
        let done = watch(
            &roots(dir.path()),
            &[
                ("PATH", &path),
                ("DX_DISK_WATCH_MEMINFO", &meminfo),
                ("DX_DISK_WATCH_PRESSURE", &pressure),
                ("DX_DISK_WATCH_PROC", &proc_root),
                ("DX_DISK_WATCH_MEM_FLOOR_MB", "2048"),
                ("DX_DISK_WATCH_TICKS", &ticks),
                ("DX_DISK_WATCH_FLOOR_GB", "0"),
            ],
            &["bash", "-c", POLL_TWICE, &ticks],
        );
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert!(
            out.contains(": less than 2048 MB of memory available\n"),
            "{out}"
        );
        assert!(
            out.contains("pressure memory: some avg10=40.00 avg60=20.00 avg300=5.00 total=1\n"),
            "{out}"
        );
        let listed: Vec<&str> = out
            .split("largest processes (RSS MB, pid, cwd, command):\n")
            .nth(1)
            .map(|rest| rest.lines().take(2).collect())
            .unwrap_or_default();
        assert_eq!(
            listed,
            [
                format!(
                    " 10240 4242 {} julia --project=. runtests.jl",
                    suite.display()
                ),
                "     2 4243 ? sh -c true".to_owned(),
            ],
            "{out}"
        );
        assert!(!out.contains("ps failed"), "{out}");
    }

    #[test]
    fn stays_quiet_while_memory_is_above_the_floor() {
        let dir = dx_test_scratch::tempdir("disk-watch-enough-memory");
        let meminfo = dir.path().join("meminfo");
        std::fs::write(&meminfo, "MemAvailable:    4194304 kB\n").expect("write meminfo");
        let meminfo = meminfo.display().to_string();
        let ticks = fifos(dir.path(), &["tick", "ack"]);
        let done = watch(
            &roots(dir.path()),
            &[
                ("DX_DISK_WATCH_MEMINFO", &meminfo),
                ("DX_DISK_WATCH_MEM_FLOOR_MB", "2048"),
                ("DX_DISK_WATCH_TICKS", &ticks),
                ("DX_DISK_WATCH_FLOOR_GB", "0"),
            ],
            &["bash", "-c", POLL_TWICE, &ticks],
        );
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert!(!out.contains("of memory available"), "{out}");
    }

    #[test]
    fn reports_again_while_the_command_runs() {
        let dir = dx_test_scratch::tempdir("disk-watch-every");
        let ticks = fifos(dir.path(), &["tick", "ack"]);
        let done = watch(
            &roots(dir.path()),
            &[
                ("DX_DISK_WATCH_SECONDS", "0"),
                ("DX_DISK_WATCH_TICKS", &ticks),
                ("DX_DISK_WATCH_FLOOR_GB", "0"),
            ],
            &["bash", "-c", POLL_TWICE, &ticks],
        );
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert!(out.contains(": every 0s\n"), "{out}");
    }

    #[test]
    fn stops_the_whole_command_below_the_floor() {
        let dir = dx_test_scratch::tempdir("disk-watch-floor");
        let ticks = fifos(dir.path(), &["tick", "ack", "hold"]);
        let script = "(read -r _ < \"$0/hold\") & echo tick > \"$0/tick\"; read -r _ < \"$0/ack\"";
        let done = watch(
            &roots(dir.path()),
            &[
                ("DX_DISK_WATCH_TICKS", &ticks),
                ("DX_DISK_WATCH_FLOOR_GB", "1000000000"),
            ],
            &["bash", "-c", script, &ticks],
        );
        let out = text(&done);
        assert_ne!(done.status.code(), Some(0), "{out}");
        assert!(
            out.contains("::error::less than 1000000000 GB of disk left"),
            "{out}"
        );
        assert!(sized(&out, dir.path()), "{out}");
        assert!(out.contains(": end, exit "), "{out}");
    }
}
