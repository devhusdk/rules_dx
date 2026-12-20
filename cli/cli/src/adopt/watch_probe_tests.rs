use core::time::Duration;
use dx_os_sys::process::{SIGINT, SIGKILL, SIGTERM, signal};
use dx_plan::plan::BAZEL_SETTINGS;
use dx_plan::plan::SKIP_INCOMPATIBLE_FLAG;
use std::fs;
use std::fs::File;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Instant;

const FAKE_BAZEL: &str = r#"#!/bin/sh
case " $* " in *" build "*|*" run "*) ;; *) exit 0 ;; esac
log="$FAKE_BAZEL_LOG"
starts=0
while read -r word pid _; do
  case "$word" in
    start | child) kill -0 "$pid" 2>/dev/null && echo "overlap $pid" >> "$log" ;;
  esac
  case "$word" in start) starts=$((starts + 1)) ;; esac
done < "$log"
echo "start $$ $*" >> "$log"
n=$((starts + 1))
trap 'echo "interrupted $$" >> "$log"; kill "$child" 2>/dev/null; wait "$child"; exit 8' INT TERM
pause="${FAKE_BAZEL_SLEEP_MS:-0}"
case " $* " in *" build "*) pause="${FAKE_BAZEL_BUILD_SLEEP_MS:-$pause}" ;; esac
"$FAKE_PROBE" --started="$log.up.$n" --alive-lock="$log.alive.$n" --sleep-ms="$pause" --gate="$FAKE_BAZEL_GATE" &
child=$!
echo "child $child" >> "$log"
wait "$child"
for path in $FAKE_BAZEL_TOUCH; do
  echo "$n" > "$path"
done
i=0
code=
for c in $FAKE_BAZEL_CODES; do
  i=$((i + 1))
  [ "$i" = "$n" ] && code=$c
done
echo "end $$ ${code:-0}" >> "$log"
exit "${code:-0}"
"#;

struct Probe {
    _scratch: dx_test_scratch::TempDir,
    child: Child,
    exited: Option<Duration>,
    gate: PathBuf,
    log: PathBuf,
    signalled: Option<Instant>,
    stderr: PathBuf,
    stdout: PathBuf,
    workspace: PathBuf,
}

impl Probe {
    fn children_up(&self, expected: usize) -> bool {
        let base = self.log.parent().expect("log dir");
        let up = fs::read_dir(base).map_or(0, |entries| {
            entries
                .flatten()
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("bazel.log.up.")
                })
                .count()
        });
        self.count("child ") == expected && up == expected
    }

    fn child_alive(&self, launch: usize) -> bool {
        let base = self.log.parent().expect("log dir");
        dx_testing::alive_lock_held(&base.join(format!("bazel.log.alive.{launch}")))
    }

    fn count(&self, prefix: &str) -> usize {
        self.log()
            .lines()
            .filter(|line| line.starts_with(prefix))
            .count()
    }

    fn disk_cache_flag(&self) -> String {
        let home = self.workspace.parent().expect("probe base");
        let cache = dx_process::rc::default_disk_cache(&home.join(".cache"));
        format!("--disk_cache={}", cache.display())
    }

    fn exit(&mut self) -> ExitStatus {
        match dx_test_wait::child_exits(&mut self.child, Duration::from_secs(30)) {
            Ok(status) => {
                self.exited = self.signalled.map(|at| at.elapsed());
                status
            }
            Err(error) => {
                if let Err(error_value) = self.child.kill() {
                    eprintln!("kill dx: {error_value}");
                }
                if let Err(error_value) = self.child.wait() {
                    eprintln!("wait dx: {error_value}");
                }
                panic!(
                    "dx did not exit: {error}\nlog:\n{}\nstdout:\n{}\nstderr:\n{}",
                    self.log(),
                    self.stdout(),
                    self.stderr()
                );
            }
        }
    }

    fn exit_time(&self) -> String {
        format!("{:?} from signal to exit", self.exited)
    }

    fn idle(&mut self, ends: usize) {
        self.until("the iteration to finish", |probe| {
            probe.count("end ") >= ends && probe.stdout().contains("watching (Ctrl-C")
        });
    }

    fn log(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }

    fn open_gate(&self) {
        fs::write(&self.gate, b"").expect("open the gate");
    }

    fn signal(&mut self, signo: i32, group: bool) {
        self.signalled = Some(Instant::now());
        let pid = i32::try_from(self.child.id()).expect("pid fits i32");
        let target = if group { -pid } else { pid };
        signal(target, signo).expect("signal delivered");
    }

    fn start(name: &str, words: &[&str], fake: &[(&str, &str)]) -> Self {
        let scratch = dx_test_scratch::tempdir(name);
        let base = scratch.path().to_path_buf();
        let workspace = base.join("ws");
        let bin = base.join("bin");
        let tmp = base.join("tmp");
        for dir in [&workspace, &bin, &tmp, &workspace.join(".dx")] {
            fs::create_dir_all(dir).expect("probe dir");
        }
        fs::write(
            workspace.join("MODULE.bazel"),
            dx_cli_testing::SAMPLE_MODULE,
        )
        .expect("module");
        fs::write(workspace.join(".dx/pins"), "0.0.0\n").expect("pin");
        fs::write(workspace.join("BUILD.bazel"), "").expect("build file");
        fs::create_dir_all(workspace.join("src")).expect("src");
        fs::write(workspace.join("src/main.rs"), "fn main() {}\n").expect("source");
        fs::create_dir_all(workspace.join("app")).expect("app");
        fs::write(workspace.join("app/BUILD.bazel"), "").expect("app build file");
        dx_testing::empty_git_repo(&workspace);
        let bazel = bin.join("bazel");
        dx_testing::executable_script(&bazel, FAKE_BAZEL);
        let log = base.join("bazel.log");
        fs::write(&log, "").expect("log");
        let gate = base.join("gate");
        let stdout = base.join("stdout");
        let stderr = base.join("stderr");
        let mut command = Command::new(dx_testing::dx_binary());
        let _cleared = command.env_clear();
        let _unused = dx_testing::hermetic_env(&mut command, &base)
            .args(words)
            .current_dir(&workspace)
            .env("PATH", bin.as_os_str())
            .env("FAKE_PROBE", dx_testing::process_probe())
            .env("TMPDIR", &tmp)
            .env("FAKE_BAZEL_LOG", &log)
            .env("FAKE_BAZEL_GATE", &gate)
            .stdin(Stdio::null())
            .stdout(File::create(&stdout).expect("stdout file"))
            .stderr(File::create(&stderr).expect("stderr file"))
            .process_group(0);
        for &(key, value) in fake {
            if key == "FAKE_BAZEL_TOUCH" {
                for path in value.split_whitespace() {
                    let parent = workspace
                        .join(path)
                        .parent()
                        .expect("touch parent")
                        .to_owned();
                    fs::create_dir_all(parent).expect("touch dir");
                }
            }
            let _unused_2 = command.env(key, value);
        }
        let child = command.spawn().expect("dx starts");
        Self {
            _scratch: scratch,
            child,
            exited: None,
            gate,
            log,
            signalled: None,
            stderr,
            stdout,
            workspace,
        }
    }

    fn stderr(&self) -> String {
        fs::read_to_string(&self.stderr).unwrap_or_default()
    }

    fn stdout(&self) -> String {
        fs::read_to_string(&self.stdout).unwrap_or_default()
    }

    fn stop(&mut self) -> ExitStatus {
        self.signal(SIGINT, false);
        self.exit()
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let log = self.log.clone();
        let waited = dx_test_wait::until_or_exited(
            self,
            |probe| &mut probe.child,
            &log,
            what,
            Duration::from_secs(30),
            done,
        );
        match waited {
            Err(dx_test_wait::Stopped::Exited(status)) => panic!(
                "dx exited ({status:?}) before {what}\nlog:\n{}\nstdout:\n{}\nstderr:\n{}",
                self.log(),
                self.stdout(),
                self.stderr()
            ),
            Err(dx_test_wait::Stopped::Limit(error)) => panic!(
                "Err({error:?})\nlog:\n{}\nstdout:\n{}\nstderr:\n{}",
                self.log(),
                self.stdout(),
                self.stderr()
            ),
            Ok(()) => {}
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            drop(signal(
                -(i32::try_from(self.child.id()).expect("pid fits i32")),
                SIGKILL,
            ));
            if let Err(error) = self.child.wait() {
                eprintln!("wait dx: {error}");
            }
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
enum Shown {
    Changed,
    Finished(u32),
    Planned(u32),
    Stopped,
}

fn shown(text: &str) -> Vec<Shown> {
    text.lines()
        .filter_map(|line| {
            if line == "stopped" {
                return Some(Shown::Stopped);
            }
            if line == "changed" || line.starts_with("changed ") {
                return Some(Shown::Changed);
            }
            if let Some(rest) = line.strip_prefix("iteration ") {
                return rest.split_once(": ")?.0.parse().ok().map(Shown::Finished);
            }
            let (_, round) = line.strip_prefix("watch:")?.rsplit_once(" iteration=")?;
            round.parse().ok().map(Shown::Planned)
        })
        .collect()
}

fn lifecycle(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|event| event["event"].as_str().map(str::to_owned))
        .filter(|kind| kind == "command_started" || kind == "command_finished")
        .collect()
}

fn assert_interrupted(status: ExitStatus) {
    assert!(
        status.code() == Some(130i32) || status.signal() == Some(SIGINT),
        "not interrupted: {status:?}"
    );
}

fn starts_before_previous_end(log: &str) -> bool {
    let mut running = false;
    for line in log.lines() {
        if line.starts_with("start ") {
            if running {
                return true;
            }
            running = true;
        } else if line.starts_with("end ") || line.starts_with("interrupted ") {
            running = false;
        }
    }
    false
}

fn command_args<'a>(line: &'a str, verb: &str) -> Vec<&'a str> {
    line.split_whitespace()
        .skip_while(|word| *word != verb)
        .skip(1)
        .collect()
}

fn has_cache_and_settings(args: &[&str], cache: &str) -> bool {
    args.contains(&cache) && BAZEL_SETTINGS.iter().all(|setting| args.contains(setting))
}

#[test]
fn edits_during_a_slow_command_queue_exactly_one_more_iteration() {
    let mut probe = Probe::start(
        "dx-watch-probe-slow-",
        &["watch", "build", "//...", "--", "--jobs=4", "--apply"],
        &[("FAKE_BAZEL_SLEEP_MS", "300000")],
    );
    probe.until("the first command", |probe| probe.children_up(1));
    for name in ["one.rs", "two.rs", "three.rs"] {
        fs::write(probe.workspace.join("src").join(name), "edit").expect("burst edit");
    }
    probe.open_gate();
    probe.until("the queued iteration", |probe| {
        probe.stdout().contains("iteration 2:")
    });
    probe.idle(2);
    assert_interrupted(probe.stop());
    let log = probe.log();
    assert_eq!(probe.count("start "), 2, "one pending iteration:\n{log}");
    assert!(!starts_before_previous_end(&log), "no overlap:\n{log}");
    let cache = probe.disk_cache_flag();
    for line in log.lines().filter(|line| line.starts_with("start ")) {
        let args = command_args(line, "build");
        let bep = args
            .iter()
            .filter(|arg| arg.starts_with("--build_event_binary_file="))
            .collect::<Vec<_>>();
        assert!(
            has_cache_and_settings(&args, &cache)
                && args.contains(&"--config=dx_build_dev")
                && args.contains(&SKIP_INCOMPATIBLE_FLAG)
                && args.windows(2).any(|pair| pair == ["--jobs=4", "--apply"])
                && args.iter().filter(|arg| **arg == "--jobs=4").count() == 1
                && args.iter().filter(|arg| **arg == "--apply").count() == 1
                && bep.len() == 1
                && Path::new(bep[0])
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("bin"))
                && args.last() == Some(&"//..."),
            "the -- payload reaches Bazel unchanged: {line}"
        );
    }
    let stdout = probe.stdout();
    assert_eq!(
        shown(&stdout),
        [
            Shown::Planned(1),
            Shown::Finished(1),
            Shown::Changed,
            Shown::Planned(2),
            Shown::Finished(2),
            Shown::Stopped
        ],
        "the burst is one trigger: {stdout}"
    );
}

fn reruns_once_after(prefix: &str, step: impl Fn(&Path)) {
    let mut probe = Probe::start(prefix, &["watch", "build", "//..."], &[]);
    probe.idle(1);
    step(&probe.workspace);
    probe.until("the rerun", |probe| probe.count("end ") >= 2);
    probe.idle(2);
    assert_interrupted(probe.stop());
    assert_eq!(probe.count("start "), 2, "{}", probe.log());
}

#[test]
fn an_idle_edit_reruns() {
    reruns_once_after("dx-watch-probe-edit-", |workspace| {
        fs::write(workspace.join("src/main.rs"), "fn main() { }\n").expect("edit");
    });
}

#[test]
fn an_idle_rename_reruns() {
    reruns_once_after("dx-watch-probe-rename-", |workspace| {
        fs::rename(workspace.join("src/main.rs"), workspace.join("src/app.rs")).expect("rename");
    });
}

#[test]
fn an_idle_delete_reruns() {
    reruns_once_after("dx-watch-probe-delete-", |workspace| {
        fs::remove_file(workspace.join("src/main.rs")).expect("delete");
    });
}

#[test]
fn an_idle_config_change_reruns() {
    reruns_once_after("dx-watch-probe-config-", |workspace| {
        fs::write(workspace.join(".bazelrc"), "\n").expect("config");
    });
}

#[test]
fn generated_outputs_written_by_the_command_never_loop() {
    let mut probe = Probe::start(
        "dx-watch-probe-loop-",
        &["watch", "build", "//..."],
        &[("FAKE_BAZEL_TOUCH", "bazel-out/k8/bin/app .dx/local/state")],
    );
    probe.idle(1);
    assert!(probe.workspace.join("bazel-out/k8/bin/app").is_file());
    assert_interrupted(probe.stop());
    assert_eq!(probe.count("start "), 1, "{}", probe.log());
}

#[test]
fn a_failed_iteration_keeps_watching_and_recovers() {
    let mut probe = Probe::start(
        "dx-watch-probe-recover-",
        &["watch", "build", "//..."],
        &[("FAKE_BAZEL_CODES", "3 0")],
    );
    probe.idle(1);
    assert!(probe.log().contains("end ") && probe.log().contains(" 3\n"));
    fs::write(probe.workspace.join("src/main.rs"), "fixed").expect("fix");
    probe.idle(2);
    assert_eq!(probe.count("start "), 2, "{}", probe.log());
    assert!(probe.log().lines().last().unwrap_or("").ends_with(" 0"));
    assert_interrupted(probe.stop());
}

#[test]
fn removing_the_workspace_is_an_observer_failure() {
    let mut probe = Probe::start(
        "dx-watch-probe-observer-",
        &["watch", "build", "//..."],
        &[],
    );
    probe.idle(1);
    fs::remove_dir_all(&probe.workspace).expect("remove workspace");
    let status = probe.exit();
    assert_eq!(status.code(), Some(3i32), "{}", probe.stderr());
    assert!(
        probe
            .stderr()
            .contains("watch_failed: watch failed: watch root removed"),
        "{}",
        probe.stderr()
    );
    assert_eq!(probe.count("start "), 1);
}

#[test]
fn idle_terminate_stops_the_watch() {
    let mut probe = Probe::start("dx-watch-probe-term-", &["watch", "build", "//..."], &[]);
    probe.until("the watching line", |probe| {
        probe.count("end ") >= 1 && probe.stdout().contains("watching (Ctrl-C")
    });
    probe.signal(SIGTERM, false);
    assert_eq!(probe.exit().code(), Some(143i32));
    assert_eq!(probe.count("start "), 1);
}

#[test]
fn ctrl_c_during_a_command_stops_it_its_descendants_and_the_watch() {
    for group in [true, false] {
        let mut probe = Probe::start(
            "dx-watch-probe-ctrl-c-",
            &["watch", "build", "//..."],
            &[("FAKE_BAZEL_SLEEP_MS", "30000")],
        );
        probe.until("the command's descendant", |probe| probe.children_up(1));
        assert!(probe.child_alive(1));
        probe.signal(SIGINT, group);
        let status = probe.exit();
        assert!(
            status.code() == Some(130i32) || status.signal() == Some(SIGINT),
            "group={group}: {status:?} {}\n{}",
            probe.exit_time(),
            probe.stderr()
        );
        assert!(
            probe.count("interrupted ") >= 1,
            "group={group}: dx exited before the trap ran\nlog:\n{}",
            probe.log()
        );
        assert!(
            !probe.child_alive(1),
            "group={group}: descendant survived dx exit\nlog:\n{}",
            probe.log()
        );
        assert_eq!(probe.count("start "), 1, "no launch after the signal");
    }
}

#[test]
fn json_watch_keeps_every_stdout_line_an_event() {
    let mut probe = Probe::start(
        "dx-watch-probe-json-",
        &["watch", "build", "//...", "--output=json"],
        &[],
    );
    probe.until("the first iteration", |probe| {
        probe.count("end ") == 1 && probe.stderr().contains("watching (Ctrl-C")
    });
    fs::write(probe.workspace.join("src/main.rs"), "edit").expect("edit");
    let two_runs = ["command_started", "command_finished"].repeat(2);
    probe.until("the second iteration", |probe| {
        lifecycle(&probe.stdout()) == two_runs
    });
    let status = probe.stop();
    assert_interrupted(status);
    let stdout = probe.stdout();
    for line in stdout.lines() {
        assert!(
            serde_json::from_str::<serde_json::Value>(line).is_ok(),
            "not JSON: {line}"
        );
    }
    assert_eq!(lifecycle(&stdout), two_runs, "{stdout}");
    let stderr = probe.stderr();
    let progress = shown(&stderr);
    let (before_stop, after) = progress.split_at(progress.len().min(4));
    assert_eq!(
        before_stop,
        [
            Shown::Planned(1),
            Shown::Finished(1),
            Shown::Changed,
            Shown::Planned(2)
        ],
        "{stderr}"
    );
    let stopped = status.code() == Some(130i32);
    assert!(
        match after {
            [] | [Shown::Finished(2)] => !stopped,
            [Shown::Stopped] | [Shown::Finished(2), Shown::Stopped] => true,
            _ => false,
        },
        "the interrupt may land before the second verdict prints: {stderr}"
    );
}

#[test]
fn watch_run_stops_the_running_app_tree_before_each_relaunch() {
    let mut probe = Probe::start(
        "dx-watch-probe-run-",
        &["watch", "run", "//app:bin", "--", "--help"],
        &[
            ("FAKE_BAZEL_SLEEP_MS", "30000"),
            ("FAKE_BAZEL_BUILD_SLEEP_MS", "0"),
        ],
    );
    probe.until("the app", |probe| probe.children_up(2));
    for round in 2..=3 {
        fs::write(probe.workspace.join("src/main.rs"), format!("edit {round}")).expect("edit");
        probe.until("the relaunched app", |probe| probe.children_up(2 * round));
    }
    let log = probe.log();
    assert_eq!(probe.count("start "), 6, "{log}");
    assert_eq!(
        probe.count("interrupted "),
        2,
        "each old app was stopped:\n{log}"
    );
    assert_eq!(
        probe.count("overlap "),
        0,
        "no app outlives its replacement:\n{log}"
    );
    assert!(!starts_before_previous_end(&log), "no overlap:\n{log}");
    let starts: Vec<&str> = log
        .lines()
        .filter(|line| line.starts_with("start "))
        .collect();
    let cache = probe.disk_cache_flag();
    for pair in starts.chunks(2) {
        assert!(
            pair.len() == 2,
            "every build is followed by its run:\n{log}"
        );
        let build = command_args(pair[0], "build");
        assert!(
            has_cache_and_settings(&build, &cache)
                && build.contains(&"--config=dx_build_dev")
                && build.last() == Some(&"//app:bin")
                && !build.contains(&"--")
                && !build.contains(&"--help"),
            "each launch builds first, without app args: {}",
            pair[0]
        );
        let run = command_args(pair[1], "run");
        assert!(
            has_cache_and_settings(&run, &cache)
                && run.contains(&"--config=dx_build_dev")
                && run.ends_with(&["//app:bin", "--", "--help"])
                && run.iter().filter(|arg| **arg == "--").count() == 1
                && run.iter().filter(|arg| **arg == "--help").count() == 1,
            "the -- payload reaches the app unchanged: {}",
            pair[1]
        );
    }
    let launches = probe.count("child ");
    for launch in 1..launches {
        assert!(
            !probe.child_alive(launch),
            "old descendant {launch} survived:\n{log}"
        );
    }
    assert!(probe.child_alive(launches));
    let stdout = probe.stdout();
    assert_eq!(
        shown(&stdout),
        [
            Shown::Planned(1),
            Shown::Finished(1),
            Shown::Changed,
            Shown::Planned(2),
            Shown::Finished(2),
            Shown::Changed,
            Shown::Planned(3)
        ],
        "{stdout}"
    );
    let status = probe.stop();
    assert!(
        status.code() == Some(130i32) || status.signal() == Some(SIGINT),
        "{status:?}\n{}",
        probe.stderr()
    );
    assert!(
        !probe.child_alive(launches),
        "last app {launches} survived dx exit\nlog:\n{}",
        probe.log()
    );
    assert_eq!(probe.count("start "), 6, "no launch after the signal");
}

#[test]
fn watch_run_relaunches_a_finished_app_only_after_a_change() {
    let mut probe = Probe::start(
        "dx-watch-probe-run-exit-",
        &["watch", "run", "//app:bin"],
        &[("FAKE_BAZEL_CODES", "0 4")],
    );
    probe.idle(2);
    assert_eq!(probe.count("start "), 2, "{}", probe.log());
    fs::write(probe.workspace.join("src/main.rs"), "edit").expect("edit");
    probe.idle(4);
    let log = probe.log();
    let starts: Vec<&str> = log
        .lines()
        .filter(|line| line.starts_with("start "))
        .collect();
    assert_eq!(starts.len(), 4, "{log}");
    assert!(starts[2].contains(" build "), "{log}");
    assert!(starts[3].contains(" run "), "{log}");
    assert_eq!(probe.count("overlap "), 0, "{log}");
    assert_interrupted(probe.stop());
}
