use core::time::Duration;
use dx_process_core::lifecycle::{
    CapturePolicy, ChildOutcome, CleanupBudget, Descendants, EnvPolicy, SpawnSpec,
};
use quality_commands::exec::ChildOutput;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

pub const SPAWN_TIMEOUT: Duration = Duration::from_secs(120);

#[inline]
pub fn spawn(
    argv: &[impl AsRef<OsStr>],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    spawn_with_timeout(argv, cwd, env, SPAWN_TIMEOUT)
}

#[inline]
pub fn spawn_with_timeout(
    argv: &[impl AsRef<OsStr>],
    cwd: &Path,
    env: &[(OsString, OsString)],
    timeout: Duration,
) -> io::Result<ChildOutput> {
    spawn_until(argv, cwd, env, timeout, &|| None)
}

fn spawn_until(
    argv: &[impl AsRef<OsStr>],
    cwd: &Path,
    env: &[(OsString, OsString)],
    timeout: Duration,
    stop: &dyn Fn() -> Option<i32>,
) -> io::Result<ChildOutput> {
    let spec = SpawnSpec::new(
        argv.iter().map(|arg| arg.as_ref().to_owned()).collect(),
        CapturePolicy::new(usize::MAX),
        cwd.to_path_buf(),
        Descendants::Owned,
        EnvPolicy::Controlled { vars: env.to_vec() },
        timeout,
    );
    match dx_process_core::lifecycle::run_within_until(&spec, CleanupBudget::STANDARD, stop)? {
        ChildOutcome::Finished {
            exit,
            stdout,
            stderr,
        } => Ok(ChildOutput {
            code: exit.code(),
            stdout,
            stderr,
        }),
        ChildOutcome::TimedOut => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("tool timed out after {}s", timeout.as_secs()),
        )),
        ChildOutcome::OutputTooLarge { limit } => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("tool output exceeds {limit} bytes"),
        )),
        _ => Err(io::Error::other("tool ended in an unknown way")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_host::Os;
    use dx_test_wait::time_left;
    use quality_commands::commands::{ARGV_BATCH_BUDGET, argv_sizes, plan_batches};
    use quality_commands::exec::hermetic_env;
    use quality_exec_schema::scratch::Scratch;

    fn pair(key: &str, value: &str) -> (OsString, OsString) {
        (OsString::from(key), OsString::from(value))
    }

    fn hostile_ambient() -> Vec<(OsString, OsString)> {
        vec![
            pair("TMPDIR", "/evil-tmpdir"),
            pair("TEMP", "/evil-temp"),
            pair("TMP", "/evil-tmp"),
            pair("PATH", "/evil-bin"),
            pair("HOME", "/evil-home"),
            pair("USERPROFILE", "C:\\evil"),
            pair("APPDATA", "C:\\evil-appdata"),
            pair("LOCALAPPDATA", "C:\\evil-local"),
            pair("PYTHONPATH", "/evil-py"),
            pair("PYTHONHOME", "/evil-home-py"),
            pair("NODE_OPTIONS", "--evil"),
            pair("NODE_PATH", "/evil-node"),
            pair("XDG_CONFIG_HOME", "/evil-xdg"),
            pair("HADOLINT_IGNORE", "DL3008"),
            pair("SystemRoot", "C:\\Windows"),
        ]
    }

    #[test]
    fn delivered_env_matches_the_policy() {
        let parent = dx_test_scratch::tempdir("delivered_env_matches_the_policy");
        let scratch = Scratch::create(parent.path()).expect("scratch");
        let root = scratch.root().to_owned();
        let env = hermetic_env(&root, &[], &hostile_ambient());
        let probe = dx_testing::process_probe();
        let root_text = root.to_string_lossy().into_owned();
        let require = |name: &str, value: &str| format!("--require-env={name}={value}");
        let forbid = |name: &str| format!("--forbid-env={name}");
        let argv = vec![
            probe.into_os_string(),
            OsString::from(require("TMPDIR", &root_text)),
            OsString::from(require("TEMP", &root_text)),
            OsString::from(require("TMP", &root_text)),
            OsString::from(require("LANG", "C.UTF-8")),
            OsString::from(require("TZ", "UTC")),
            OsString::from(require("SOURCE_DATE_EPOCH", "315532800")),
            OsString::from(require("PYTHONHASHSEED", "0")),
            OsString::from(forbid("PATH")),
            OsString::from(forbid("HOME")),
            OsString::from(forbid("USERPROFILE")),
            OsString::from(forbid("PYTHONPATH")),
            OsString::from(forbid("NODE_OPTIONS")),
        ];
        let checked = spawn(&argv, &root, &env).expect("probe runs");
        assert_eq!(
            checked.code,
            Some(0),
            "probe stderr: {}",
            String::from_utf8_lossy(&checked.stderr)
        );
        let listed = spawn(
            &[argv[0].clone(), OsString::from("--print-env-all")],
            &root,
            &env,
        )
        .expect("probe lists");
        assert_eq!(listed.code, Some(0));
        let text = String::from_utf8(listed.stdout).expect("listing is text");
        let mut allowed = vec![
            "TMPDIR",
            "TEMP",
            "TMP",
            "LANG",
            "TZ",
            "SOURCE_DATE_EPOCH",
            "PYTHONHASHSEED",
            "__LLVM_PROFILE_RT_INIT_ONCE",
        ];
        if Os::host() == Os::Windows {
            allowed.extend(["PROCESSOR_ARCHITECTURE", "SystemRoot"]);
        }
        if Os::host() == Os::Macos {
            allowed.push("__CF_USER_TEXT_ENCODING");
        }
        for line in text.lines() {
            let (key, _) = line.split_once('=').expect("KEY=VALUE line");
            assert!(
                allowed.contains(&key),
                "delivered {key} is pinned or allowed"
            );
        }
        scratch.close().expect("close");
    }

    #[test]
    fn pinned_node_starts_and_sees_pinned_temp() {
        let parent = dx_test_scratch::scratch("pinned_node_starts_and_sees_pinned_temp")
            .expect("scratch parent");
        let scratch = Scratch::create(parent.path()).expect("scratch");
        let root = scratch.root().to_owned();
        let ambient: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        let env = hermetic_env(&root, &[], &ambient);
        let node = dx_testing::env_file("DX_TEST_NODE");
        let version = vec![node.clone().into_os_string(), OsString::from("--version")];
        let started = spawn(&version, &root, &env).expect("node starts");
        assert_eq!(started.code, Some(0));
        assert!(
            String::from_utf8_lossy(&started.stdout).starts_with('v'),
            "node reports a version"
        );
        let want = root.to_string_lossy().into_owned();
        let script = format!("console.log(process.env.TMPDIR === {want:?} ? 'pinned' : 'leaked')");
        let argv = vec![
            node.into_os_string(),
            OsString::from("--input-type=module"),
            OsString::from("--eval"),
            OsString::from(script),
        ];
        let temp = spawn(&argv, &root, &env).expect("node reads TMPDIR");
        assert_eq!(temp.code, Some(0));
        assert_eq!(String::from_utf8_lossy(&temp.stdout).trim(), "pinned");
        scratch.close().expect("close");
    }

    #[test]
    fn pinned_python_starts_and_sees_pinned_temp() {
        let parent = dx_test_scratch::scratch("pinned_python_starts_and_sees_pinned_temp")
            .expect("scratch parent");
        let scratch = Scratch::create(parent.path()).expect("scratch");
        let root = scratch.root().to_owned();
        let ambient: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        let env = hermetic_env(&root, &[], &ambient);
        let python = dx_testing::env_file("DX_TEST_PYTHON");
        let version = vec![python.clone().into_os_string(), OsString::from("--version")];
        let started = spawn(&version, &root, &env).expect("python starts");
        assert_eq!(started.code, Some(0));
        let want = root.to_string_lossy().into_owned();
        let script = format!(
            "import os;print('pinned' if os.environ.get('TMPDIR') == {want:?} else 'leaked')"
        );
        let argv = vec![
            python.into_os_string(),
            OsString::from("-c"),
            OsString::from(script),
        ];
        let temp = spawn(&argv, &root, &env).expect("python reads TMPDIR");
        assert_eq!(temp.code, Some(0));
        assert_eq!(String::from_utf8_lossy(&temp.stdout).trim(), "pinned");
        scratch.close().expect("close");
    }

    #[test]
    fn a_python_tool_stamps_and_hashes_alike_in_every_run() {
        let session = dx_test_scratch::tempdir("a_python_tool_stamps_and_hashes_alike");
        let ambient: Vec<(OsString, OsString)> = std::env::vars_os()
            .filter(|(key, _)| key != "SOURCE_DATE_EPOCH" && key != "PYTHONHASHSEED")
            .collect();
        let env = hermetic_env(session.path(), &[], &ambient);
        let source = session.path().join("tool.py");
        std::fs::write(&source, "").expect("source");
        let script = "import py_compile, sys; \
                      print(hash('dx'), open(py_compile.compile(sys.argv[1]), 'rb').read()[4:16])";
        let argv = [
            dx_testing::env_file("DX_TEST_PYTHON").into_os_string(),
            OsString::from("-c"),
            OsString::from(script),
            source.clone().into_os_string(),
        ];
        let runs = [1, 1_000_000_000].map(|seconds| {
            std::fs::File::options()
                .write(true)
                .open(&source)
                .and_then(|file| {
                    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(seconds))
                })
                .expect("source time");
            let run = spawn(&argv, session.path(), &env).expect("python runs");
            assert_eq!(
                run.code,
                Some(0),
                "{}",
                String::from_utf8_lossy(&run.stderr)
            );
            String::from_utf8(run.stdout).expect("text")
        });
        assert_eq!(runs[0], runs[1]);
    }

    #[test]
    fn spawn_runs_absolute_binaries_without_path() {
        let probe = dx_testing::process_probe();
        let cwd_scratch = dx_test_scratch::scratch("spawn_runs_absolute_binaries_without_path")
            .expect("cwd scratch");
        let cwd = cwd_scratch.path().to_path_buf();
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(&cwd, &[], &ambient);
        let ok = spawn(
            &[probe.as_os_str(), OsStr::new("--exit-code=0")],
            &cwd,
            &env,
        )
        .expect("spawn");
        assert_eq!(ok.code, Some(0));
        let fail = spawn(
            &[probe.as_os_str(), OsStr::new("--exit-code=3")],
            &cwd,
            &env,
        )
        .expect("spawn");
        assert_eq!(fail.code, Some(3));
        let _unused = spawn(&[OsStr::new("/nonexistent-dx-tool")], &cwd, &env).unwrap_err();
        let empty: Vec<&OsStr> = Vec::new();
        let _unused1 = spawn(&empty, &cwd, &env).unwrap_err();
    }

    #[test]
    fn spawn_enforces_timeout_and_kills_the_child() {
        let probe = dx_testing::process_probe();
        let cwd_scratch = dx_test_scratch::scratch("spawn_enforces_timeout_and_kills_the_child")
            .expect("cwd scratch");
        let cwd = cwd_scratch.path().to_path_buf();
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(&cwd, &[], &ambient);
        let err = spawn_with_timeout(
            &[probe.as_os_str(), OsStr::new("--hold")],
            &cwd,
            &env,
            Duration::from_millis(50),
        )
        .expect_err("timeout");
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(err.to_string().contains("timed out"));
    }

    fn descendant_scratch() -> dx_test_scratch::TempDir {
        dx_test_scratch::tempdir("dx-descendant-")
    }

    #[test]
    fn spawn_kills_a_descendant_holding_the_pipes_on_timeout() {
        let probe = dx_testing::process_probe();
        let cwd_scratch =
            dx_test_scratch::scratch("spawn_kills_a_descendant_holding_the_pipes_on_timeout")
                .expect("cwd scratch");
        let cwd = cwd_scratch.path().to_path_buf();
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(&cwd, &[], &ambient);
        let scratch = descendant_scratch();
        let marker = scratch.path().join("descendant.finished");
        let lock = scratch.path().join("descendant.alive");
        let argv = vec![
            probe.into_os_string(),
            OsString::from("--spawn-descendant"),
            OsString::from("--descendant-hold"),
            OsString::from(format!("--descendant-marker={}", marker.display())),
            OsString::from(format!("--descendant-alive-lock={}", lock.display())),
        ];
        let err = spawn_until(&argv, &cwd, &env, Duration::from_secs(3600), &|| {
            lock.exists().then_some(15i32)
        })
        .expect_err("a stopped run is a timeout");
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        dx_testing::assert_alive_lock_released(&lock);
        assert!(
            !marker.exists(),
            "the descendant ran to the end: {}",
            marker.display()
        );
    }

    #[test]
    fn spawn_ends_a_descendant_that_outlives_a_clean_exit() {
        let probe = dx_testing::process_probe();
        let cwd_scratch =
            dx_test_scratch::scratch("spawn_ends_a_descendant_that_outlives_a_clean_exit")
                .expect("cwd scratch");
        let cwd = cwd_scratch.path().to_path_buf();
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(&cwd, &[], &ambient);
        let scratch = descendant_scratch();
        let marker = scratch.path().join("descendant.finished");
        let lock = scratch.path().join("descendant.alive");
        let argv = vec![
            probe.into_os_string(),
            OsString::from("--exit-code=0"),
            OsString::from("--spawn-descendant"),
            OsString::from("--detached-descendant"),
            OsString::from("--descendant-hold"),
            OsString::from(format!("--descendant-marker={}", marker.display())),
            OsString::from(format!("--descendant-alive-lock={}", lock.display())),
        ];
        let out = spawn_with_timeout(&argv, &cwd, &env, time_left())
            .expect("a clean exit finishes once its descendants are ended");
        assert_eq!(out.code, Some(0));
        dx_testing::assert_alive_lock_released(&lock);
        assert!(
            !marker.exists(),
            "the descendant ran to the end: {}",
            marker.display()
        );
    }

    #[test]
    fn spawn_drains_large_output_without_faking_a_timeout() {
        let probe = dx_testing::process_probe();
        let cwd_scratch =
            dx_test_scratch::scratch("spawn_drains_large_output_without_faking_a_timeout")
                .expect("cwd scratch");
        let cwd = cwd_scratch.path().to_path_buf();
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(&cwd, &[], &ambient);
        let out = spawn_with_timeout(
            &[probe.as_os_str(), OsStr::new("--stdout-bytes=1048576")],
            &cwd,
            &env,
            time_left(),
        )
        .expect("large output");
        assert_eq!(out.code, Some(0));
        assert_eq!(out.stdout, vec![0u8; 1_048_576]);
        assert!(out.stderr.is_empty(), "{:?}", out.stderr);
    }

    #[test]
    fn spawn_captures_exact_stdout_and_stderr_bytes() {
        let probe = dx_testing::process_probe();
        let cwd_scratch = dx_test_scratch::scratch("spawn_captures_exact_stdout_and_stderr_bytes")
            .expect("cwd scratch");
        let cwd = cwd_scratch.path().to_path_buf();
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(&cwd, &[], &ambient);
        let out = spawn_with_timeout(
            &[
                probe.as_os_str(),
                OsStr::new("--stdout-text=out:"),
                OsStr::new("--stdout-bytes=2"),
                OsStr::new("--stderr-text=err:"),
                OsStr::new("--stderr-bytes=1"),
                OsStr::new("--exit-code=5"),
            ],
            &cwd,
            &env,
            time_left(),
        )
        .expect("both streams");
        assert_eq!(out.code, Some(5));
        assert_eq!(out.stdout, b"out:\0\0");
        assert_eq!(out.stderr, b"err:\0");
    }

    #[test]
    fn spawn_captures_output_beyond_eight_mebibytes() {
        let probe = dx_testing::process_probe();
        let cwd_scratch = dx_test_scratch::scratch("spawn_captures_output_beyond_eight_mebibytes")
            .expect("cwd scratch");
        let cwd = cwd_scratch.path().to_path_buf();
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(&cwd, &[], &ambient);
        let size = 8 * 1024 * 1024 + 1;
        let flag = format!("--stdout-bytes={size}");
        let out = spawn_with_timeout(
            &[probe.as_os_str(), OsStr::new(&flag)],
            &cwd,
            &env,
            time_left(),
        )
        .expect("large output is captured");
        assert_eq!(out.stdout.len(), size);
    }
    #[test]
    fn batched_probe_spawns_deliver_every_byte() {
        let probe = dx_testing::process_probe();
        let session = dx_test_scratch::tempdir("dx-commands-");
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(session.path(), &[], &ambient);
        let head = vec![probe.into_os_string(), OsString::from("--print-argv")];
        let owned: Vec<OsString> = (0..400)
            .map(|index| {
                OsString::from(format!(
                    "--stderr-text=padded-{index:04}-{}",
                    "n".repeat(100)
                ))
            })
            .collect();
        let file_refs: Vec<&Path> = owned.iter().map(Path::new).collect();
        let batches = plan_batches(&head, &file_refs);
        assert!(batches.len() > 1, "oversized selection splits");
        let mut delivered: Vec<String> = Vec::new();
        for batch in &batches {
            let mut argv = head.clone();
            argv.extend(batch.iter().map(|file| file.as_os_str().to_owned()));
            let mut bytes = 0usize;
            let mut units = 0usize;
            for arg in &argv {
                let (argument_bytes, argument_units) = argv_sizes(arg.as_os_str());
                bytes += argument_bytes + 1;
                units += argument_units + 1;
            }
            assert!(bytes <= ARGV_BATCH_BUDGET, "bytes {bytes} fit");
            assert!(units <= ARGV_BATCH_BUDGET, "units {units} fit");
            let out = spawn(&argv, session.path(), &env).expect("probe runs");
            assert_eq!(out.code, Some(0));
            let mut lines: Vec<String> = String::from_utf8(out.stdout)
                .expect("probe prints text")
                .split('\n')
                .map(str::to_owned)
                .collect();
            let _unused = lines.pop();
            delivered.extend(lines);
        }
        let mut expected: Vec<String> = Vec::new();
        for batch in &batches {
            expected.push("--print-argv".to_owned());
            expected.extend(batch.iter().map(|file| file.to_string_lossy().into_owned()));
        }
        assert_eq!(delivered, expected);
    }

    #[test]
    fn probe_spawn_preserves_shell_metacharacters() {
        let probe = dx_testing::process_probe();
        let session = dx_test_scratch::tempdir("dx-commands-");
        let ambient: Vec<(OsString, OsString)> = Vec::new();
        let env = hermetic_env(session.path(), &[], &ambient);
        let tricky = vec![
            OsString::from("--stderr-text=with space"),
            OsString::from("--stderr-text=quote\"back\\slash'tick`dollar$"),
            OsString::from("--stderr-text=uni\u{e7}\u{f8}d\u{e9}-\u{5b57}-\u{1f980}"),
            OsString::from("--stderr-text="),
            OsString::from("--stderr-text=--mode"),
        ];
        let mut argv = vec![probe.into_os_string(), OsString::from("--print-argv")];
        argv.extend(tricky.clone());
        let out = spawn(&argv, session.path(), &env).expect("probe runs");
        assert_eq!(out.code, Some(0));
        assert_eq!(out.stderr, b"--mode");
        let mut lines: Vec<String> = String::from_utf8(out.stdout)
            .expect("probe prints text")
            .split('\n')
            .map(str::to_owned)
            .collect();
        let _unused = lines.pop();
        let expected: Vec<String> = core::iter::once("--print-argv".to_owned())
            .chain(tricky.iter().map(|arg| arg.to_string_lossy().into_owned()))
            .collect();
        assert_eq!(lines, expected);
    }
}
