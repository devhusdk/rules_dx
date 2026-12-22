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
        assert!(!sized(&out, dir.path()), "{out}");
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
                "memory: MemTotal: 16384 MB MemAvailable: 1024 MB SwapTotal: 0 MB SwapFree: 0 MB\n"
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
    struct WindowsRun {
        out: String,
        code: Option<i32>,
        dumps: Vec<String>,
    }

    fn sample(queue: &str) -> String {
        format!("\"12/23/2026 10:00:00.000\",\"{queue}\",\"25.500000\",\"12.250000\"\r\n")
    }

    fn samples(queues: &[(&str, usize)]) -> String {
        queues
            .iter()
            .map(|(queue, times)| sample(queue).repeat(*times))
            .collect()
    }

    fn watch_on_windows(typeperf_output: &str, jcmd_exit: i32) -> WindowsRun {
        let scratch = dx_test_scratch::tempdir("disk-watch-windows");
        let dir = scratch.path();
        let output = dir.join("samples");
        fs::write(&output, typeperf_output).expect("write samples");
        let printed = dir.join("printed");
        let running = dir.join("running");
        let _running_ends = named_pipe(&running);
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).expect("bin dir");
        dx_testing::executable_script(
            &bin.join("typeperf"),
            &format!(
                "#!/bin/sh\ncat '{}'\n: > '{}'\nexec cat '{}'\n",
                output.display(),
                printed.display(),
                running.display()
            ),
        );
        let java_home = dir.join("jdk");
        let jcmd = dx_testing::sidecar_named(
            &java_home.join("bin"),
            "jcmd",
            "",
            "attach said\n",
            jcmd_exit,
        );
        let base = dir.join("base");
        fs::create_dir_all(base.join("server")).expect("server dir");
        fs::write(base.join("server/server.pid.txt"), "4242").expect("write pid");
        fs::write(
            dir.join("dx-output-base"),
            format!("{}\r\n", base.display()),
        )
        .expect("write output base");
        let profiles = dir.join("profiles");
        let path = dx_testing::path_prepended([&bin])
            .into_string()
            .expect("PATH is UTF-8");
        let done = watch(
            "",
            &[
                ("RUNNER_OS", "Windows"),
                ("RUNNER_TEMP", &dir.display().to_string()),
                ("JAVA_HOME", &java_home.display().to_string()),
                ("DX_PROFILE_DIR", &profiles.display().to_string()),
                ("PATH", &path),
            ],
            &[
                &probe(),
                "--sleep-ms=600000",
                &format!("--gate={}", printed.display()),
                "--exit-code=3",
            ],
        );
        let asked = fs::read_to_string(jcmd.with_extension("args")).unwrap_or_default();
        let asked: Vec<&str> = asked.lines().collect();
        let dumps = asked
            .chunks(3)
            .map(|call| {
                let [pid, command, file] = call else {
                    panic!("unexpected jcmd arguments: {call:?}");
                };
                assert_eq!((*pid, *command), ("4242", "Thread.dump_to_file"));
                Path::new(file)
                    .strip_prefix(&profiles)
                    .expect("dump is in the profile directory")
                    .display()
                    .to_string()
            })
            .collect();
        WindowsRun {
            out: text(&done),
            code: done.status.code(),
            dumps,
        }
    }

    #[test]
    fn windows_dumps_threads_only_while_the_disk_queue_stays_high() {
        let cases = [
            (
                "too short",
                samples(&[("9.0", 2), ("0.0", 1), ("9.0", 2)]),
                0,
            ),
            ("low", samples(&[("1.9", 60)]), 0),
            ("no value", samples(&[("9.0", 2), (" ", 1), ("9.0", 2)]), 0),
            ("30 seconds", samples(&[("9.0", 3)]), 1),
            ("right after a dump", samples(&[("9.0", 6)]), 1),
            (
                "two stretches",
                samples(&[("9.0", 3), ("0.0", 20), ("9.0", 3)]),
                2,
            ),
            ("the whole job", samples(&[("9.0", 320)]), 3),
        ];
        for (name, typeperf_output, expected) in cases {
            let run = watch_on_windows(&typeperf_output, 0);
            assert_eq!(run.code, Some(3), "{name}: {}", run.out);
            let files: Vec<String> = (1..=expected)
                .map(|number| format!("bazel-threads-{number}.txt"))
                .collect();
            assert_eq!(run.dumps, files, "{name}: {}", run.out);
        }
    }

    #[test]
    fn windows_logs_each_sample_and_what_typeperf_says() {
        let run = watch_on_windows(
            &format!(
                "\r\n\"(PDH-CSV 4.0)\",\"\\\\HOST\\queue\",\"\\\\HOST\\idle\",\"\\\\HOST\\cpu\"\r\n{}\"12/23/2026 10:00:15.000\",\"0.000000\",\" \"\r\nError: No valid counters.\r\n",
                sample("7.000000")
            ),
            0,
        );
        assert_eq!(
            run.out,
            "disk watch 12/23/2026 10:00:00.000: disk queue 7.000000, disk busy 75%, MsMpEng CPU 12.250000%\n\
             disk watch 12/23/2026 10:00:15.000: disk queue 0.000000, disk busy ?%, MsMpEng CPU ?%\n\
             disk watch: typeperf: Error: No valid counters.\n"
        );
    }

    #[test]
    fn windows_logs_a_failed_dump_and_keeps_the_exit_code() {
        let run = watch_on_windows(&samples(&[("9.0", 3)]), 1);
        assert_eq!(run.code, Some(3), "{}", run.out);
        assert!(
            run.out
                .ends_with("attach said\ndisk watch: thread dump 1 failed\n"),
            "{}",
            run.out
        );
    }
}
