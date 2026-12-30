#[cfg(unix)]
use crate::WebServer;
#[cfg(unix)]
use crate::copy_test_logs;
use crate::http::{FakeCache, send};
use crate::process::{CommandExt as _, run_until};
#[cfg(unix)]
use crate::shell_script;
use crate::{
    Drain, Finished, RootPath, Seeded, alive_lock_held, assert_alive_lock_released,
    assert_exit_code, assert_success, assert_valid_json, contains_bytes, copy_tree, expect_absent,
    expect_contains, fake_generate_bazel_path, for_each_parallel, parse_rootpaths, process_probe,
    read, read_json, resolve_runfiles, rlocation, rlocation_key, rules_dx_runfiles,
    rules_dx_source, rules_dx_version, run, runfiles_manifest, snapshot_diff, starlark_const,
    wait_armed, workflow_paths, write, write_at, write_json,
};
#[cfg(unix)]
use core::fmt::Write as _;
use core::time::Duration;
use dx_path::host::host_filename;
use std::env;
use std::fs;
use std::fs::File;
use std::io::ErrorKind;
use std::io::Read as _;
use std::panic;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::PoisonError;

#[test]
fn for_each_parallel_visits_every_item() {
    let seen = Mutex::new(Vec::new());
    for_each_parallel(&[1, 2, 3], |item| {
        seen.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(*item);
    });
    let mut seen = seen.into_inner().unwrap_or_else(PoisonError::into_inner);
    seen.sort_unstable();
    assert_eq!(seen, [1, 2, 3]);
}

#[test]
fn for_each_parallel_propagates_a_panic_from_any_case() {
    let outcome = panic::catch_unwind(|| {
        for_each_parallel(&[1, 2, 3], |item| assert_ne!(*item, 3, "case failed"));
    });
    assert!(outcome.is_err());
}

#[test]
fn a_child_tool_reads_its_own_runfiles_not_the_parent_runfiles() {
    let probe = process_probe();
    let own = dx_path_resolve::Resolver::for_binary(&probe)
        .expect("the probe carries its own runfiles")
        .source()
        .to_path_buf();
    let child = run(
        &probe,
        &[
            "--print-env=RUNFILES_MANIFEST_FILE",
            "--print-env=RUNFILES_DIR",
        ],
        &[],
    )
    .expect("probe runs");
    assert_success(&child);
    let own_text = own.to_string_lossy().into_owned();
    let lines: Vec<&str> = child.stdout.lines().collect();
    if Path::new(&own_text).is_dir() {
        assert_eq!(lines, ["<unset>", own_text.as_str()]);
    } else {
        assert_eq!(lines, [own_text.as_str(), "<unset>"]);
    }
    for name in ["RUNFILES_MANIFEST_FILE", "RUNFILES_DIR", "TEST_SRCDIR"] {
        if let Ok(parent) = env::var(name) {
            assert!(
                !lines.contains(&parent.as_str()),
                "{name} leaked: {lines:?}"
            );
        }
    }
}

#[test]
fn a_launcher_suffix_is_tried_after_the_exact_key() {
    if child_dir().is_some() {
        assert_eq!(read(&resolve_runfiles("pkg/tool")), "launcher\n");
        assert_eq!(read(&resolve_runfiles("pkg/both")), "exact\n");
        return;
    }
    let dir = dx_test_scratch::tempdir("dx-testing-suffix-");
    let launcher = write_at(dir.path(), "tool.bat", "launcher\n");
    let exact = write_at(dir.path(), "both", "exact\n");
    let manifest = write_at(
        dir.path(),
        "MANIFEST",
        format!(
            "_main/pkg/tool.bat {}\n_main/pkg/both.exe {}\n_main/pkg/both {}\n",
            launcher.display(),
            launcher.display(),
            exact.display()
        ),
    );
    in_child(
        "tests::a_launcher_suffix_is_tried_after_the_exact_key",
        dir.path(),
        &[("RUNFILES_MANIFEST_FILE", &manifest)],
    );
}

#[test]
fn a_manifest_resolves_escaped_keys() {
    if let Some(dir) = child_dir() {
        assert_eq!(read(&resolve_runfiles("pkg/a b.txt")), "spaced\n");
        assert_eq!(read(&resolve_runfiles("pkg/c\nd")), "escaped\n");
        assert_eq!(read(&resolve_runfiles("_main/pkg/plain.txt")), "plain\n");
        assert_eq!(runfiles_manifest(), read(&dir.join("MANIFEST")));
        let raw = rlocation("_main/pkg/a\\sb.txt").expect_err("an escape is not a key");
        assert_eq!(
            raw.to_string(),
            format!(
                "_main/pkg/a\\sb.txt is not in RUNFILES_MANIFEST_FILE={}",
                dir.join("MANIFEST").display()
            )
        );
        return;
    }
    let dir = dx_test_scratch::tempdir("dx-testing-escaped-");
    let spaced = write_at(dir.path(), "real dir/a b.txt", "spaced\n");
    let escaped = write_at(dir.path(), "escaped.txt", "escaped\n");
    let plain = write_at(dir.path(), "plain.txt", "plain\n");
    let manifest = write_at(
        dir.path(),
        "MANIFEST",
        format!(
            " _main/pkg/a\\sb.txt {}\n _main/pkg/c\\nd {}\n_main/pkg/plain.txt {}\n",
            spaced.to_string_lossy().replace('\\', "\\b"),
            escaped.to_string_lossy().replace('\\', "\\b"),
            plain.display()
        ),
    );
    in_child(
        "tests::a_manifest_resolves_escaped_keys",
        dir.path(),
        &[("RUNFILES_MANIFEST_FILE", &manifest)],
    );
}

#[test]
fn a_missing_key_names_the_input_the_key_and_the_manifest() {
    if let Some(dir) = child_dir() {
        let manifest = dir.join("MANIFEST").display().to_string();
        let absent = format!("_main/pkg/absent.txt is not in RUNFILES_MANIFEST_FILE={manifest}");
        let error = rlocation("_main/pkg/absent.txt").expect_err("absent");
        assert_eq!(
            (error.kind(), error.to_string()),
            (ErrorKind::NotFound, absent.clone())
        );
        let stale = rlocation("_main/pkg/stale.txt").expect_err("stale target");
        assert_eq!(
            stale.to_string(),
            format!("_main/pkg/stale.txt is not in RUNFILES_MANIFEST_FILE={manifest}")
        );
        assert_eq!(
            panic_text("pkg/absent.txt"),
            format!("runfile pkg/absent.txt: {absent}")
        );
        return;
    }
    let dir = dx_test_scratch::tempdir("dx-testing-missing-");
    let manifest = write_at(
        dir.path(),
        "MANIFEST",
        format!(
            "_main/pkg/stale.txt {}\n",
            dir.path().join("gone.txt").display()
        ),
    );
    in_child(
        "tests::a_missing_key_names_the_input_the_key_and_the_manifest",
        dir.path(),
        &[("RUNFILES_MANIFEST_FILE", &manifest)],
    );
}

#[test]
fn a_tree_resolves_files_directories_and_external_repositories() {
    if let Some(dir) = child_dir() {
        let tree = dir.join("tree");
        assert_eq!(
            resolve_runfiles("pkg/tool.txt"),
            tree.join("_main/pkg/tool.txt")
        );
        assert_eq!(resolve_runfiles("pkg"), tree.join("_main/pkg"));
        assert_eq!(read(&resolve_runfiles("../dep+/data.txt")), "external\n");
        return;
    }
    let dir = dx_test_scratch::tempdir("dx-testing-tree-");
    let _unused1 = write_at(dir.path(), "tree/_main/pkg/tool.txt", "tool\n");
    let _unused2 = write_at(dir.path(), "tree/dep+/data.txt", "external\n");
    in_child(
        "tests::a_tree_resolves_files_directories_and_external_repositories",
        dir.path(),
        &[("RUNFILES_DIR", &dir.path().join("tree"))],
    );
}

#[test]
fn an_alive_lock_reads_held_until_its_holder_drops() {
    let dir = dx_test_scratch::tempdir("dx-testing-alive-lock");
    let lock = dir.path().join("probe.alive");
    let holder = File::create(&lock).expect("lock file");
    holder.try_lock().expect("lock taken");
    assert!(alive_lock_held(&lock));
    drop(holder);
    assert_alive_lock_released(&lock);
    assert!(!alive_lock_held(&lock));
}

#[test]
fn an_apparent_repository_name_resolves_through_the_repo_mapping() {
    if child_dir().is_some() {
        assert_eq!(
            read(&rlocation("dep/pkg/data.txt").expect("mapped")),
            "dep\n"
        );
        assert_eq!(
            read(&resolve_runfiles("../dep+1.0.0+/pkg/data.txt")),
            "dep\n"
        );
        let _unused = rlocation("other/pkg/data.txt").unwrap_err();
        return;
    }
    let dir = dx_test_scratch::tempdir("dx-testing-mapping-");
    let data = write_at(dir.path(), "data.txt", "dep\n");
    let mapping = write_at(dir.path(), "repo_mapping", ",dep,dep+1.0.0+\n");
    let manifest = write_at(
        dir.path(),
        "MANIFEST",
        format!(
            "_repo_mapping {}\ndep+1.0.0+/pkg/data.txt {}\n",
            mapping.display(),
            data.display()
        ),
    );
    in_child(
        "tests::an_apparent_repository_name_resolves_through_the_repo_mapping",
        dir.path(),
        &[("RUNFILES_MANIFEST_FILE", &manifest)],
    );
}

#[test]
fn an_update_without_a_checkout_fails_and_names_the_staged_file() {
    if let Some(dir) = child_dir() {
        let golden = dir.join("runfiles/_main/pkg/golden.txt");
        let actual = dir.join("actual.txt");
        let err = snapshot_diff(&golden, &actual, Some("pkg/golden.txt"))
            .expect_err("a staged-only refresh must fail");
        let staged = dir.join("out").join("golden.txt.expected.update");
        assert_eq!(
            err,
            format!(
                "snapshot UPDATE_EXPECT: staged refreshed golden at {}; copy it to pkg/golden.txt in the checkout, then re-run",
                staged.display()
            )
        );
        assert_eq!(read(&staged), "new\n");
        assert_eq!(read(&golden), "old\n");
        return;
    }
    let dir = dx_test_scratch::tempdir("dx-testing-update-");
    let golden = write_at(dir.path(), "runfiles/_main/pkg/golden.txt", "old\n");
    let _unused = write_at(dir.path(), "actual.txt", "new\n");
    let mut perms = fs::metadata(&golden).expect("meta").permissions();
    perms.set_readonly(true);
    fs::set_permissions(&golden, perms).expect("read-only golden");
    let out = dir.path().join("out");
    in_child(
        "tests::an_update_without_a_checkout_fails_and_names_the_staged_file",
        dir.path(),
        &[
            ("UPDATE_EXPECT", Path::new("1")),
            ("TEST_UNDECLARED_OUTPUTS_DIR", &out),
        ],
    );
}

#[test]
fn assert_valid_json_checks_the_file_parses() {
    let dir = dx_test_scratch::tempdir("dx-testing-");
    let expected = write_at(dir.path(), "e.json", "{\"b\": 1, \"a\": 2}\n");
    assert_valid_json(&expected).unwrap();
    let invalid = write_at(dir.path(), "bad.json", "not json\n");
    assert!(assert_valid_json(&invalid).is_err());
}

fn child_dir() -> Option<PathBuf> {
    env::var_os("DX_TESTING_CHILD").map(PathBuf::from)
}

#[cfg(unix)]
#[test]
fn copy_test_logs_keeps_layout_and_returns_heads() {
    let dir = dx_test_scratch::tempdir("testlogs");
    let logs = dir.path().join("bazel-testlogs");
    let case = logs.join("javascript/cli/exit_codes_test");
    fs::create_dir_all(&case).unwrap();
    let body: String = (1i32..=50i32).fold(String::new(), |mut body, n| {
        writeln!(body, "line {n}").unwrap();
        body
    });
    fs::write(case.join("test.log"), body).unwrap();
    fs::write(case.join("test.xml"), "<testsuites/>").unwrap();
    let dest = dir.path().join("out/testlogs");
    let text = copy_test_logs(&logs, &dest);
    assert!(
        dest.join("javascript/cli/exit_codes_test/test.log")
            .is_file()
    );
    assert!(
        !dest
            .join("javascript/cli/exit_codes_test/test.xml")
            .exists()
    );
    let head: Vec<String> = (1i32..=40i32).map(|n| format!("line {n}")).collect();
    assert_eq!(
        text,
        format!(
            "\nconsumer test log javascript/cli/exit_codes_test/test.log:\n{}",
            head.join("\n")
        )
    );
    assert_eq!(copy_test_logs(&dir.path().join("missing"), &dest), "");
}

#[test]
fn copy_tree_copies_nested_files_and_makes_read_only_ones_writable() {
    let dir = dx_test_scratch::tempdir("dx-testing-copy-tree-");
    let from = dir.path().join("from");
    let locked = from.join("sub").join("locked.txt");
    write(&locked, "locked\n");
    write(&from.join("plain.txt"), "plain\n");
    let mut permissions = fs::metadata(&locked).expect("stat").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&locked, permissions).expect("make read-only");
    let to = dir.path().join("to");
    copy_tree(&from, &to);
    let copied = to.join("sub").join("locked.txt");
    assert_eq!(read(&copied), "locked\n");
    assert_eq!(read(&to.join("plain.txt")), "plain\n");
    assert!(
        !fs::metadata(&copied)
            .expect("stat")
            .permissions()
            .readonly()
    );
    dx_tool_sys::fs::make_writable(&from);
}

#[test]
fn contains_bytes_finds_a_needle_anywhere() {
    for (haystack, needle, want) in [
        ("abc", "bc", true),
        ("abc", "ac", false),
        ("abc", "", true),
        ("", "", true),
        ("ab", "abc", false),
    ] {
        assert_eq!(
            contains_bytes(haystack.as_bytes(), needle.as_bytes()),
            want,
            "{needle:?} in {haystack:?}"
        );
    }
}

#[test]
fn expect_helpers_report_missing_and_present() {
    let dir = dx_test_scratch::tempdir("dx-testing-");
    let path = write_at(dir.path(), "f.txt", "alpha\nbeta\n");
    let shown = path.display();
    assert_eq!(
        [
            expect_contains(&path, &["alpha", "beta"]),
            expect_contains(&path, &["alpha", "nope", "gamma"]),
            expect_absent(&path, &["forbidden"]),
            expect_absent(&path, &["alpha", "forbidden", "beta"]),
        ],
        [
            Ok(()),
            Err(format!("{shown} missing literals:[nope] [gamma]")),
            Ok(()),
            Err(format!("{shown} must not contain:[alpha] [beta]")),
        ]
    );
}

#[test]
fn fake_generate_bazel_path_places_the_three_tools() {
    let dir = dx_test_scratch::tempdir("dx-fake-generate");
    let tool = write_at(dir.path(), "fake_tool", "x");
    let bin = dir.path().join("bin");
    let path = fake_generate_bazel_path(&bin, &tool);
    assert_eq!(path, bin.display().to_string());
    for name in ["bazel", "uv", "python"] {
        let file = bin.join(host_filename(name));
        assert!(file.exists(), "{}", file.display());
    }
}

#[test]
fn the_rules_dx_runfiles_are_the_tree_even_when_a_manifest_names_the_checkout() {
    if let Some(dir) = child_dir() {
        assert_eq!(rules_dx_runfiles(), Ok(dir.join("tree").join("_main")));
        return;
    }
    let dir = dx_test_scratch::tempdir("dx-testing-tree-");
    let checkout = write_at(dir.path(), "checkout/MODULE.bazel", "");
    let _unused = write_at(dir.path(), "tree/_main/MODULE.bazel", "");
    let manifest = write_at(
        dir.path(),
        "MANIFEST",
        format!("_main/MODULE.bazel {}\n", checkout.display()),
    );
    in_child(
        "tests::the_rules_dx_runfiles_are_the_tree_even_when_a_manifest_names_the_checkout",
        dir.path(),
        &[
            ("RUNFILES_MANIFEST_FILE", &manifest),
            ("RUNFILES_DIR", &dir.path().join("tree")),
        ],
    );
}

fn in_child(name: &str, dir: &Path, envs: &[(&str, &Path)]) {
    let mut command = Command::new(env::current_exe().expect("test binary"));
    let _unused1 = command
        .args([name, "--exact", "--test-threads=1"])
        .env("DX_TESTING_CHILD", dir);
    for key in [
        "RUNFILES_MANIFEST_FILE",
        "RUNFILES_DIR",
        "TEST_SRCDIR",
        "BUILD_WORKSPACE_DIRECTORY",
    ] {
        let _unused2 = command.env_remove(key);
    }
    for (key, value) in envs {
        let _unused3 = command.env(key, value);
    }
    let output = command.run_output().expect("spawn child");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{name} failed in its child: {stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let ran = format!("test {name} ... ok");
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|line| line.starts_with("running ") || line.starts_with("test tests::"))
        .collect();
    assert_eq!(lines, ["running 1 test", ran.as_str()], "{stdout}");
}

fn panic_text(rel: &str) -> String {
    let payload = panic::catch_unwind(|| resolve_runfiles(rel)).expect_err("panics");
    payload
        .downcast_ref::<String>()
        .cloned()
        .expect("panic message")
}

#[test]
fn read_panics_naming_the_missing_path() {
    let dir = dx_test_scratch::tempdir("dx-testing-read-");
    let path = dir.path().join("missing.txt");
    let payload = panic::catch_unwind(|| read(&path)).expect_err("panics");
    let text = payload
        .downcast_ref::<String>()
        .cloned()
        .expect("panic message");
    let error = fs::read_to_string(&path).expect_err("missing");
    assert_eq!(text, format!("read {}: {error}", path.display()));
}

#[test]
fn rootpaths_and_rlocationpaths_name_one_key() {
    assert_eq!(rlocation_key("pkg/tool"), "_main/pkg/tool");
    assert_eq!(rlocation_key("_main/pkg/tool"), "_main/pkg/tool");
    assert_eq!(rlocation_key("../dep+/pkg/tool"), "dep+/pkg/tool");
    assert_eq!(rlocation_key("_mainline/tool"), "_main/_mainline/tool");
    assert_eq!(
        rlocation_key("./.buildifier.json"),
        "_main/.buildifier.json"
    );
}

#[test]
fn rules_dx_source_holds_the_module_and_its_bazel_version() {
    let source = rules_dx_source().unwrap();
    assert!(source.join("MODULE.bazel").is_file(), "{source:?}");
    assert!(source.join(".bazelversion").is_file(), "{source:?}");
    assert_ne!(rules_dx_version(&source).unwrap(), "");
}

#[test]
fn a_child_past_its_limit_is_killed_and_its_output_reported() {
    let dir = dx_test_scratch::tempdir("dx-testing-run-limit");
    let lock = dir.path().join("sleeper.alive");
    let started = dir.path().join("sleeper.started");
    let probe = process_probe();
    let mut command = Command::new(&probe);
    let _args = command.args([
        "--stdout-text=partial",
        "--hold",
        &format!("--alive-lock={}", lock.display()),
        &format!("--started={}", started.display()),
    ]);
    let error = run_until(&mut command, || {
        wait_armed(&started);
        Duration::ZERO
    })
    .expect_err("a held child must time out");
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert_eq!(
        error.to_string(),
        format!(
            "{} outlived 0ns and was killed\nstdout:\npartial\nstderr:\n",
            probe.display()
        )
    );
    assert_alive_lock_released(&lock);
}

#[test]
fn finished_exposes_run_and_output_parts_alike() {
    let probe = process_probe();
    let args = ["--stdout-text=out", "--stderr-text=err", "--exit-code=3"];
    let captured = run(&probe, &args, &[]).expect("run");
    let raw = Command::new(&probe)
        .args(args)
        .run_output()
        .expect("output");
    assert_eq!(Finished::status(&captured).code(), Some(3i32));
    assert_eq!(Finished::status(&raw).code(), Some(3i32));
    assert_eq!(Finished::stdout(&captured), Finished::stdout(&raw));
    assert_eq!(Finished::stderr(&captured), Finished::stderr(&raw));
    assert_eq!(Finished::stdout(&captured), b"out");
    assert_eq!(Finished::stderr(&captured), b"err");
}

#[test]
fn assertions_accept_a_run_and_an_output() {
    let probe = process_probe();
    let ok = run(&probe, &["--exit-code=0"], &[]).expect("run");
    let ok_raw = Command::new(&probe)
        .arg("--exit-code=0")
        .run_output()
        .expect("output");
    assert_success(&ok);
    assert_success(&ok_raw);
    assert_exit_code(&ok, 0);
    assert_exit_code(&ok_raw, 0);
}

#[test]
fn assertion_failures_report_status_stdout_and_stderr() {
    let probe = process_probe();
    let args = [
        "--stdout-text=seen-out",
        "--stderr-text=seen-err",
        "--exit-code=3",
    ];
    let captured = run(&probe, &args, &[]).expect("run");
    let text = panic::catch_unwind(|| assert_success(&captured))
        .expect_err("a failing child panics")
        .downcast_ref::<String>()
        .cloned()
        .expect("panic message");
    let described = format!("{}\nstdout:\nseen-out\nstderr:\nseen-err", captured.status);
    assert_eq!(text, described);
    let wrong = panic::catch_unwind(|| assert_exit_code(&captured, 4))
        .expect_err("a different code panics")
        .downcast_ref::<String>()
        .cloned()
        .expect("panic message");
    assert_eq!(
        wrong,
        format!("assertion `left == right` failed: {described}\n  left: Some(3)\n right: Some(4)")
    );
}

#[test]
fn runfiles_resolution_prefers_an_existing_file() {
    let dir = dx_test_scratch::tempdir("dx-testing-runfiles-");
    let direct = write_at(dir.path(), "pkg/tool", "#!/bin/sh\n");
    assert_eq!(resolve_runfiles(&direct.to_string_lossy()), direct);
}

#[test]
fn scratch_json_and_run_helpers() {
    let first_scratch = dx_test_scratch::tempdir("dx-helper-");
    let second_scratch = dx_test_scratch::tempdir("dx-helper-");
    let first = first_scratch.path();
    assert_ne!(first, second_scratch.path());
    let path = first.join("doc.json");
    let value: serde_json::Value =
        serde_json::from_str("{\"tools\": [{\"bin_name\": \"dx\"}]}").expect("parse");
    write_json(&path, &value).expect("write");
    let back = read_json(&path).expect("read");
    assert_eq!(back["tools"][0]["bin_name"], "dx");
    let _unused = read_json(&first.join("missing.json")).unwrap_err();
    let echo = run(
        &process_probe(),
        &["--stdout-text=hello"],
        &[("DX_HELPER_CHECK", "1")],
    )
    .expect("run");
    assert_success(&echo);
    assert_eq!(echo.combined(), "hello");
}

#[test]
fn a_drained_stderr_lets_a_child_finish_while_its_stdout_is_read() {
    let mut child = Command::new(process_probe())
        .args(["--stdout-text=hi", "--stderr-bytes=1048576"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn the probe");
    let stderr = Drain::start(child.stderr.take().expect("piped stderr"));
    let mut stdout = String::new();
    let _read = child
        .stdout
        .take()
        .expect("piped stdout")
        .read_to_string(&mut stdout)
        .expect("read stdout");
    let status = child.wait().expect("reap the probe");
    assert_eq!(
        (status.code(), stdout.as_str(), stderr.text().len()),
        (Some(0i32), "hi", 1_048_576),
    );
}

#[cfg(unix)]
#[test]
fn a_web_server_reports_its_port_or_its_stderr() {
    let dir = dx_test_scratch::tempdir("dx-web-serve-");
    let cases = [
        (
            "noisy",
            "head -c 1048576 /dev/zero >&2\n\
             echo 'dx-web-serve ready url=http://127.0.0.1:4321/ root=/app'\n\
             exec tail -f /dev/null\n",
        ),
        ("failing", "echo 'bad root' >&2\nexit 2\n"),
    ];
    let outcomes: Vec<(&str, Result<u16, String>)> = cases
        .iter()
        .map(|&(name, body)| {
            let serve = dir.path().join(name);
            shell_script(&serve, body);
            let outcome =
                panic::catch_unwind(|| WebServer::start(&serve, &[]).port).map_err(|payload| {
                    payload
                        .downcast_ref::<String>()
                        .cloned()
                        .unwrap_or_default()
                });
            (name, outcome)
        })
        .collect();
    let failing = dir.path().join("failing");
    assert_eq!(
        outcomes,
        vec![
            ("noisy", Ok(4321)),
            (
                "failing",
                Err(format!(
                    "{} gave no ready line, only \"\"; stderr:\nbad root\n",
                    failing.display()
                )),
            ),
        ],
    );
}

#[cfg(unix)]
#[test]
fn shell_script_writes_a_runnable_file() {
    let dir = dx_test_scratch::tempdir("dx-exec-script");
    let path = dir.path().join("tool");
    shell_script(&path, "echo hi\n");
    let out = Command::new(&path).run_output().expect("run");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hi\n");
}

#[test]
fn snapshot_pass_and_fail() {
    let dir = dx_test_scratch::tempdir("dx-testing-");
    let expected = write_at(dir.path(), "expected.txt", "same\n");
    let actual = write_at(dir.path(), "actual.txt", "same\n");
    snapshot_diff(&expected, &actual, None).unwrap();
    let drifted = write_at(dir.path(), "drifted.txt", "other\n");
    assert!(snapshot_diff(&expected, &drifted, None).is_err());
}

#[test]
#[should_panic(expected = "versions.bzl has no MISSING")]
fn starlark_const_names_the_file_it_read() {
    let _unused = starlark_const("VERSION = \"1\"\n", "MISSING", "versions.bzl");
}

#[test]
fn starlark_const_reads_one_quoted_assignment() {
    let text = "exports_files([\"a.yml\"])\n\nVERSION = \"1.26.6\"\n";
    assert_eq!(starlark_const(text, "VERSION", "versions.bzl"), "1.26.6");
    let empty = "BAZELISK_VERSION = \"\"\n";
    assert_eq!(
        starlark_const(empty, "BAZELISK_VERSION", "versions.bzl"),
        ""
    );
}

#[test]
fn workflow_paths_accepts_yaml() {
    assert_eq!(
        workflow_paths(".github/workflows/x.yaml", "DX_WORKFLOWS"),
        [".github/workflows/x.yaml"]
    );
}

#[test]
#[should_panic(expected = "is not a .github/workflows")]
fn workflow_paths_rejects_a_path_outside_the_workflows_dir() {
    let _unused = workflow_paths(".github/actionlint.yaml", "DX_WORKFLOWS");
}

#[test]
#[should_panic(expected = "DX_WORKFLOWS names no workflow")]
fn workflow_paths_rejects_an_empty_list() {
    let _unused = workflow_paths("  ", "DX_WORKFLOWS");
}

#[test]
fn workflow_paths_sorts_and_dedups_the_list() {
    assert_eq!(
        workflow_paths(
            ".github/workflows/ci.yml\n.github/workflows/bump.yml .github/workflows/ci.yml",
            "DX_WORKFLOWS"
        ),
        [".github/workflows/bump.yml", ".github/workflows/ci.yml"]
    );
}

#[test]
fn write_creates_parents_and_read_returns_text() {
    let dir = dx_test_scratch::tempdir("dx-testing-write-");
    let path = dir.path().join("a/b/c.txt");
    write(&path, "hello\n");
    assert_eq!(read(&path), "hello\n");
}

#[test]
fn write_panics_when_the_parent_is_a_file() {
    let dir = dx_test_scratch::tempdir("dx-testing-write-file-");
    let blocker = write_at(dir.path(), "blocker", "file\n");
    let path = blocker.join("child.txt");
    let payload = panic::catch_unwind(|| write(&path, "text")).expect_err("panics");
    let text = payload
        .downcast_ref::<String>()
        .cloned()
        .expect("panic message");
    let error = fs::create_dir_all(&blocker).expect_err("a file blocks mkdir");
    assert_eq!(text, format!("mkdir {}: {error}", blocker.display()));
}

#[test]
fn a_seed_replays_the_same_picks_within_bounds() {
    let picks = |seed: u64| {
        let mut rng = Seeded::new(seed);
        core::iter::repeat_with(|| rng.below(5))
            .take(64)
            .collect::<Vec<_>>()
    };
    assert_eq!(picks(7), picks(7));
    assert_ne!(picks(7), picks(8));
    assert!(picks(7).iter().all(|pick| *pick < 5));
    let mut rng = Seeded::new(1);
    assert_eq!(rng.pick::<u8>(&[]), None);
    assert_eq!(rng.pick(&["only"]), Some(&"only"));
}

#[test]
fn js_module_declarations_read_top_level_exports_and_imports() {
    let module = "import * as wasm from \"./a_bg.wasm\";\n\
                  import { snippet } from './snippets/s/inline0.js';\n\
                  export * from \"./a_bg.js\";\n\
                  // export function commented() {}\n\
                  export function greet(name) {\n\
                  \x20   const text = \"import x from 'nope'\";\n\
                  }\n\
                  export function add(left, right) {}\n\
                  export { initSync };\n";
    assert_eq!(
        (
            crate::js::exported_functions(module),
            crate::js::import_specifiers(module)
        ),
        (
            vec!["greet", "add"],
            vec!["./a_bg.wasm", "./snippets/s/inline0.js", "./a_bg.js"]
        )
    );
}

#[test]
fn rootpaths_keep_forward_slashes_for_windows_style_input() {
    let paths = parse_rootpaths(
        "external\\msvc\\lib\\x64\\libcmt.lib\n external/msvc/lib/x64/libcmt.pdb  cc/hello.exe",
    );
    assert_eq!(
        paths,
        [
            "external/msvc/lib/x64/libcmt.lib",
            "external/msvc/lib/x64/libcmt.pdb",
            "cc/hello.exe",
        ]
    );
    let library = paths.first().expect("a library");
    let parent = library.parent().expect("a library directory");
    assert_eq!(parent.as_str(), "external/msvc/lib/x64");
    assert_eq!(parent.join("libcmt.pdb"), paths[1]);
    assert_eq!(
        parent.join("sub\\vc140.pdb").as_str(),
        "external/msvc/lib/x64/sub/vc140.pdb"
    );
    assert_eq!(library.file_name(), "libcmt.lib");
    assert_eq!(library.file_stem(), "libcmt");
    assert_eq!(library.extension(), Some("lib"));
    assert!(library.ends_with("x64\\libcmt.lib"));
    assert_eq!(*library, "external\\msvc/lib\\x64/libcmt.lib");
    assert_eq!(RootPath::new(".bazelrc").extension(), None);
    assert_eq!(RootPath::new("top").parent(), None);
}

#[test]
fn the_fake_cache_serves_what_was_put_and_records_every_request() {
    let cache = FakeCache::start().expect("start the cache");
    let port = cache
        .url()
        .rsplit_once(':')
        .and_then(|(_, port)| port.parse().ok())
        .expect("port");
    let auth = [("x-key", "k3y")];
    assert_eq!(send(port, "GET", "/cas/a", &auth, &[]).status, 404);
    assert_eq!(send(port, "PUT", "/cas/a", &auth, b"blob\n\0").status, 200);
    let hit = send(port, "GET", "/cas/a", &[], &[]);
    assert_eq!((hit.status, hit.body.as_slice()), (200, &b"blob\n\0"[..]));
    let seen: Vec<(String, Option<String>)> = cache
        .take_requests()
        .iter()
        .map(|request| {
            (
                format!("{} {}", request.method, request.target),
                request.header("X-Key").map(str::to_owned),
            )
        })
        .collect();
    let key = Some("k3y".to_owned());
    assert_eq!(
        seen,
        [
            ("GET /cas/a".to_owned(), key.clone()),
            ("PUT /cas/a".to_owned(), key),
            ("GET /cas/a".to_owned(), None),
        ]
    );
    assert!(cache.take_requests().is_empty());
}

#[test]
fn only_an_absent_file_reads_as_not_present() {
    let scratch = dx_test_scratch::tempdir("dx-read-if-present-");
    let path = scratch.path().join("file");
    assert_eq!(crate::read_if_present(&path), None);
    write(&path, "text");
    assert_eq!(crate::read_if_present(&path), Some("text".to_owned()));
    let folder = panic::catch_unwind(|| crate::read_if_present(scratch.path()));
    drop(folder.unwrap_err());
}
