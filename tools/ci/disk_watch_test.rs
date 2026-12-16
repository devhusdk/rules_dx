#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::path::Path;
    use std::process::{Command, Output};
    use std::time::{Duration, Instant};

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
        let meminfo = meminfo.display().to_string();
        let pressure = pressure.display().to_string();
        let done = watch(
            &roots(dir.path()),
            &[
                ("DX_DISK_WATCH_MEMINFO", &meminfo),
                ("DX_DISK_WATCH_PRESSURE", &pressure),
                ("DX_DISK_WATCH_MEM_FLOOR_MB", "2048"),
                ("DX_DISK_WATCH_POLL_SECONDS", "0.1"),
                ("DX_DISK_WATCH_FLOOR_GB", "0"),
            ],
            &["sleep", "1"],
        );
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert_eq!(
            out.matches(": less than 2048 MB of memory available\n")
                .count(),
            1,
            "{out}"
        );
        assert!(
            out.contains("pressure memory: some avg10=40.00 avg60=20.00 avg300=5.00 total=1\n"),
            "{out}"
        );
        assert!(
            out.contains("largest processes (RSS MB, pid, command):\n"),
            "{out}"
        );
    }

    #[test]
    fn stays_quiet_while_memory_is_above_the_floor() {
        let dir = dx_test_scratch::tempdir("disk-watch-enough-memory");
        let meminfo = dir.path().join("meminfo");
        std::fs::write(&meminfo, "MemAvailable:    4194304 kB\n").expect("write meminfo");
        let meminfo = meminfo.display().to_string();
        let done = watch(
            &roots(dir.path()),
            &[
                ("DX_DISK_WATCH_MEMINFO", &meminfo),
                ("DX_DISK_WATCH_MEM_FLOOR_MB", "2048"),
                ("DX_DISK_WATCH_POLL_SECONDS", "0.1"),
                ("DX_DISK_WATCH_FLOOR_GB", "0"),
            ],
            &["sleep", "1"],
        );
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert!(!out.contains("of memory available"), "{out}");
    }

    #[test]
    fn reports_again_while_the_command_runs() {
        let dir = dx_test_scratch::tempdir("disk-watch-every");
        let done = watch(
            &roots(dir.path()),
            &[
                ("DX_DISK_WATCH_SECONDS", "0"),
                ("DX_DISK_WATCH_POLL_SECONDS", "0.1"),
                ("DX_DISK_WATCH_FLOOR_GB", "0"),
            ],
            &["sleep", "1"],
        );
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert!(out.contains(": every 0s\n"), "{out}");
    }

    #[test]
    fn stops_the_whole_command_below_the_floor() {
        let dir = dx_test_scratch::tempdir("disk-watch-floor");
        let marker = dir.path().join("child-survived");
        let script = format!("(sleep 1; touch '{}') & sleep 60", marker.display());
        let started = Instant::now();
        let done = watch(
            &roots(dir.path()),
            &[
                ("DX_DISK_WATCH_POLL_SECONDS", "0.1"),
                ("DX_DISK_WATCH_FLOOR_GB", "1000000000"),
            ],
            &["bash", "-c", &script],
        );
        let out = text(&done);
        assert!(started.elapsed() < Duration::from_secs(30), "{out}");
        assert_ne!(done.status.code(), Some(0), "{out}");
        assert!(
            out.contains("::error::less than 1000000000 GB of disk left"),
            "{out}"
        );
        assert!(sized(&out, dir.path()), "{out}");
        assert!(out.contains(": end, exit "), "{out}");
        std::thread::sleep(Duration::from_secs(2));
        assert!(!marker.exists(), "a child of the command outlived the stop");
    }
}
