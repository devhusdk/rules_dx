#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    use std::io::{self, BufRead as _, BufReader, PipeReader, PipeWriter, Write as _};
    use std::os::fd::AsRawFd as _;
    use std::os::unix::fs::symlink;
    use std::path::Path;
    use std::process::{self, Command, Output};
    use std::thread;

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

    fn probe() -> String {
        dx_testing::process_probe().display().to_string()
    }

    fn fails_with_3(roots: &str) -> Output {
        watch(
            roots,
            &[],
            &[&probe(), "--stdout-text=ran\n", "--exit-code=3"],
        )
    }

    // Why: Linux opens a pipe through its /proc entry the way it opens a fifo, so the test can hold both ends itself.
    fn named_pipe(path: &Path) -> (PipeReader, PipeWriter) {
        let (reader, writer) = io::pipe().expect("make a pipe");
        let entry = format!("/proc/{}/fd/{}", process::id(), reader.as_raw_fd());
        symlink(entry, path).expect("name the pipe");
        (reader, writer)
    }

    fn watch_two_polls(dir: &Path, vars: &[(&str, &str)]) -> Output {
        let (_ticks, mut tick) = named_pipe(&dir.join("tick"));
        let (acks, ack) = named_pipe(&dir.join("ack"));
        tick.write_all(b"tick\ntick\n").expect("tick twice");
        let polled = dir.join("polled");
        let ticks = dir.display().to_string();
        let mut all = vec![
            ("DX_DISK_WATCH_TICKS", ticks.as_str()),
            ("DX_DISK_WATCH_FLOOR_GB", "0"),
        ];
        all.extend_from_slice(vars);
        thread::scope(|scope| {
            let _release = scope.spawn(|| {
                if BufReader::new(acks).lines().take(2).count() == 2 {
                    fs::write(&polled, "").expect("end the command");
                }
            });
            let done = watch(
                &roots(dir),
                &all,
                &[
                    &probe(),
                    "--sleep-ms=600000",
                    &format!("--gate={}", polled.display()),
                ],
            );
            drop(ack);
            done
        })
    }

    fn roots(dir: &Path) -> String {
        format!("{} {}", dir.display(), dir.join("missing").display())
    }

    #[test]
    fn without_roots_it_only_runs_the_command() {
        let done = fails_with_3("");
        assert_eq!(done.status.code(), Some(3), "{}", text(&done));
        assert_eq!(text(&done), "ran\n");
    }

    #[test]
    fn reports_the_roots_at_start_and_end_and_keeps_the_exit_code() {
        let dir = dx_test_scratch::tempdir("disk-watch");
        let done = fails_with_3(&roots(dir.path()));
        let out = text(&done);
        assert_eq!(done.status.code(), Some(3), "{out}");
        assert!(out.contains(": start\n"), "{out}");
        assert!(out.contains(": end, exit 3\n"), "{out}");
        assert!(out.contains("Avail"), "{out}");
        assert!(!out.contains("missing"), "{out}");
    }

    #[test]
    fn reports_memory_beside_the_disk() {
        let dir = dx_test_scratch::tempdir("disk-watch-memory");
        let meminfo = dir.path().join("meminfo");
        fs::write(
            &meminfo,
            "MemTotal:       16777216 kB\nMemFree:          524288 kB\nMemAvailable:    1048576 kB\nSwapTotal:             0 kB\nSwapFree:              0 kB\n",
        )
        .expect("write meminfo");
        let meminfo = meminfo.display().to_string();
        let done = watch(
            &roots(dir.path()),
            &[("DX_DISK_WATCH_MEMINFO", &meminfo)],
            &[&probe()],
        );
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert!(
            out.contains(
                "memory: MemTotal: 16384 MB MemFree: 512 MB MemAvailable: 1024 MB SwapTotal: 0 MB SwapFree: 0 MB\n"
            ),
            "{out}"
        );
    }

    #[test]
    fn reports_the_largest_processes_while_memory_is_low() {
        let dir = dx_test_scratch::tempdir("disk-watch-low-memory");
        let meminfo = dir.path().join("meminfo");
        fs::write(
            &meminfo,
            "MemTotal:       16777216 kB\nMemAvailable:    1048576 kB\nSwapFree:              0 kB\n",
        )
        .expect("write meminfo");
        let pressure = dir.path().join("pressure");
        fs::create_dir_all(&pressure).expect("pressure dir");
        fs::write(
            pressure.join("memory"),
            "some avg10=40.00 avg60=20.00 avg300=5.00 total=1\n",
        )
        .expect("write pressure");
        let bin = dir.path().join("bin");
        let _ps = dx_testing::sidecar_named(
            &bin,
            "ps",
            "   2048 4243 sh -c true\n10485760 4242 julia --project=. runtests.jl\n",
            "",
            0,
        );
        let suite = dir.path().join("suite");
        let proc_root = dir.path().join("proc");
        fs::create_dir_all(proc_root.join("4242")).expect("proc dir");
        symlink(&suite, proc_root.join("4242/cwd")).expect("cwd link");
        let path = dx_testing::path_prepended([&bin])
            .into_string()
            .expect("PATH is UTF-8");
        let meminfo = meminfo.display().to_string();
        let pressure = pressure.display().to_string();
        let proc_root = proc_root.display().to_string();
        let done = watch_two_polls(
            dir.path(),
            &[
                ("PATH", &path),
                ("DX_DISK_WATCH_MEMINFO", &meminfo),
                ("DX_DISK_WATCH_PRESSURE", &pressure),
                ("DX_DISK_WATCH_PROC", &proc_root),
                ("DX_DISK_WATCH_MEM_FLOOR_MB", "2048"),
            ],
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
            .split("largest processes (MB, pid, cwd, command):\n")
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
        assert!(!out.contains("could not list processes"), "{out}");
    }

    #[test]
    fn stays_quiet_while_memory_is_above_the_floor() {
        let dir = dx_test_scratch::tempdir("disk-watch-enough-memory");
        let meminfo = dir.path().join("meminfo");
        fs::write(&meminfo, "MemAvailable:    4194304 kB\n").expect("write meminfo");
        let meminfo = meminfo.display().to_string();
        let done = watch_two_polls(
            dir.path(),
            &[
                ("DX_DISK_WATCH_MEMINFO", &meminfo),
                ("DX_DISK_WATCH_MEM_FLOOR_MB", "2048"),
            ],
        );
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert!(!out.contains("of memory available"), "{out}");
    }

    #[test]
    fn stops_the_command_when_memory_and_swap_stay_exhausted() {
        for (available_kb, swap_kb, stopped) in [
            (471_040, 0, true),
            (471_040, 1_048_576, false),
            (1_035_264, 0, false),
        ] {
            let dir = dx_test_scratch::tempdir("disk-watch-exhausted");
            let meminfo = dir.path().join("meminfo");
            fs::write(
                &meminfo,
                format!("MemAvailable: {available_kb} kB\nSwapFree: {swap_kb} kB\n"),
            )
            .expect("write meminfo");
            let meminfo = meminfo.display().to_string();
            let done = watch_two_polls(dir.path(), &[("DX_DISK_WATCH_MEMINFO", &meminfo)]);
            let out = text(&done);
            assert_eq!(done.status.code() != Some(0), stopped, "{out}");
            assert_eq!(
                out.contains("::error::less than 640 MB of memory and no swap left"),
                stopped,
                "{out}"
            );
            assert!(out.contains(": end, exit "), "{out}");
        }
    }

    #[test]
    fn one_exhausted_poll_does_not_stop_the_command() {
        let dir = dx_test_scratch::tempdir("disk-watch-dip");
        let meminfo = dir.path().join("meminfo");
        fs::write(&meminfo, "MemAvailable: 471040 kB\nSwapFree: 0 kB\n").expect("write meminfo");
        let (_ticks, mut tick) = named_pipe(&dir.path().join("tick"));
        let (acks, ack) = named_pipe(&dir.path().join("ack"));
        let polled = dir.path().join("polled");
        let done = thread::scope(|scope| {
            let _recover = scope.spawn(|| {
                let mut polls = BufReader::new(acks).lines();
                for available in ["4194304", "471040", "4194304"] {
                    tick.write_all(b"tick\n").expect("tick");
                    if polls.next().is_none() {
                        return;
                    }
                    fs::write(
                        &meminfo,
                        format!("MemAvailable: {available} kB\nSwapFree: 0 kB\n"),
                    )
                    .expect("write meminfo");
                }
                fs::write(&polled, "").expect("end the command");
            });
            let done = watch(
                &roots(dir.path()),
                &[
                    ("DX_DISK_WATCH_TICKS", &dir.path().display().to_string()),
                    ("DX_DISK_WATCH_FLOOR_GB", "0"),
                    ("DX_DISK_WATCH_MEMINFO", &meminfo.display().to_string()),
                ],
                &[
                    &probe(),
                    "--sleep-ms=600000",
                    &format!("--gate={}", polled.display()),
                ],
            );
            drop(ack);
            done
        });
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert!(!out.contains("::error::"), "{out}");
    }

    #[test]
    fn a_low_disk_at_the_end_gets_the_size_of_each_root() {
        let dir = dx_test_scratch::tempdir("disk-watch-low");
        for (low, expected) in [("0", false), ("1000000000", true)] {
            let done = watch(
                &roots(dir.path()),
                &[("DX_DISK_WATCH_LOW_GB", low)],
                &[&probe(), "--exit-code=3"],
            );
            let out = text(&done);
            assert_eq!(done.status.code(), Some(3), "{out}");
            assert_eq!(sized(&out, dir.path()), expected, "{out}");
        }
    }

    #[test]
    fn reports_again_while_the_command_runs() {
        let dir = dx_test_scratch::tempdir("disk-watch-every");
        let done = watch_two_polls(dir.path(), &[("DX_DISK_WATCH_SECONDS", "0")]);
        let out = text(&done);
        assert_eq!(done.status.code(), Some(0), "{out}");
        assert!(out.contains(": every 0s\n"), "{out}");
    }

    #[test]
    fn stops_the_whole_command_below_the_floor() {
        let dir = dx_test_scratch::tempdir("disk-watch-floor");
        let tick = dir.path().join("tick");
        let _tick_ends = named_pipe(&tick);
        let descendant = dir.path().join("descendant");
        let done = watch(
            &roots(dir.path()),
            &[
                ("DX_DISK_WATCH_TICKS", &dir.path().display().to_string()),
                ("DX_DISK_WATCH_FLOOR_GB", "1000000000"),
            ],
            &[
                &probe(),
                "--detached-descendant",
                "--descendant-sleep-ms=600000",
                &format!("--descendant-alive-lock={}", descendant.display()),
                &format!("--started={}", tick.display()),
                "--sleep-ms=600000",
            ],
        );
        let out = text(&done);
        assert_ne!(done.status.code(), Some(0), "{out}");
        assert!(
            out.contains("::error::less than 1000000000 GB of disk left"),
            "{out}"
        );
        assert!(sized(&out, dir.path()), "{out}");
        assert!(out.contains(": end, exit "), "{out}");
        dx_testing::assert_alive_lock_released(&descendant);
    }
}
