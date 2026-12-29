use core::time::Duration;
use dx_atomic_fs::commit::{ManagedRoot, acquire_commit_lock};
use dx_atomic_fs::lease;
use dx_atomic_fs::managed::{EntryKind, classify, remove_managed};
use dx_atomic_fs::path_io::{PathIoError, if_exists};
use dx_error::DxError;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common;
use dx_exec_core::common::{
    Env, check_stdout_write, emit_built, emit_event, emit_started, operational, report_dx_error,
    run_bazel_output,
};
use dx_output::{FinishedCounts, NoticeEvent, command_finished, notice_event};
use dx_path::host::Os;
use dx_path::state::{CLEAN_ENTRIES, LEASES, LOCAL_DIR, local_dir};
use dx_plan::args::Invocation;
use dx_shim::protocol::{EnvGet, cache_root};
use dx_worktree::bazel;
use dx_worktree::host::same_path;
use std::fs;
use std::io;
use std::path::Path;

struct Removed {
    bytes: u64,
    path: String,
}

fn bazel_clean_argv(invocation: &Invocation) -> Option<Vec<String>> {
    if !invocation.clean_bazel && !invocation.expunge {
        return None;
    }
    let mut argv = dx_process::settingless_argv(
        dx_process::SettinglessVerb::Clean,
        &invocation.bazel_startup_options,
    );
    if invocation.expunge {
        argv.push("--expunge".to_owned());
    }
    Some(argv)
}

#[must_use]
#[inline]
pub fn execute_clean(
    invocation: &Invocation,
    env: Env<'_>,
    env_get: EnvGet<'_>,
    lock_timeout: Duration,
) -> i32 {
    let Env {
        workspace,
        runner,
        out,
        err,
        ..
    } = env;
    let bazel_clean = bazel_clean_argv(invocation);
    if let Some(argv) = bazel_clean.as_ref()
        && let Some(reason) = bazel::refusal(workspace, argv.get(1..).unwrap_or_default())
    {
        return common::refusal(invocation.output, out, err, reason);
    }
    let json = invocation.output == dx_output::OutputMode::Json;
    if json && let Err(exit) = emit_started(invocation, out) {
        return exit;
    }
    let mut removed = Vec::new();
    let failure = remove_local_state(workspace, env_get, lock_timeout, &mut removed).err();
    if (failure.is_none() || !removed.is_empty())
        && let Err(exit) = emit_removed(invocation, out, &removed)
    {
        return exit;
    }
    if let Some(error) = failure {
        return report_dx_error(invocation.output, out, err, ErrorCode::CleanFailed, &error);
    }
    if let Some(argv) = bazel_clean.as_ref() {
        match run_bazel_output(invocation.output, out, err, workspace, runner, argv, &[]) {
            Ok(0i32) => {}
            Ok(code) => {
                let message = format!("`bazel clean` exited with {code}");
                return operational(invocation, out, err, ErrorCode::BazelFailed, &message);
            }
            Err(exit) => return exit,
        }
    }
    if json {
        return match emit_event(out, &command_finished(0, &FinishedCounts::default())) {
            Ok(()) => 0,
            Err(exit) => exit,
        };
    }
    if invocation.chatty()
        && let Err(exit) = check_stdout_write(writeln!(out, "next: dx sync"))
    {
        return exit;
    }
    0
}

fn emit_removed(
    invocation: &Invocation,
    out: &mut dyn io::Write,
    removed: &[Removed],
) -> Result<(), i32> {
    let total: u64 = removed.iter().map(|entry| entry.bytes).sum();
    let summary = format!("removed {} paths ({total} bytes)", removed.len());
    if invocation.output == dx_output::OutputMode::Json {
        for entry in removed {
            let notice = NoticeEvent {
                related_command: Some("clean".to_owned()),
                path: Some(entry.path.clone()),
                ..NoticeEvent::info(
                    NoticeCode::CleanRemoved,
                    format!("removed {} ({} bytes)", entry.path, entry.bytes),
                )
            };
            emit_built(out, notice_event(&notice))?;
        }
        let notice = NoticeEvent {
            related_command: Some("clean".to_owned()),
            ..NoticeEvent::info(NoticeCode::CleanRemoved, summary)
        };
        emit_built(out, notice_event(&notice))?;
    } else if invocation.chatty() {
        for entry in removed {
            let line = writeln!(out, "removed {} ({} bytes)", entry.path, entry.bytes);
            check_stdout_write(line)?;
        }
        check_stdout_write(writeln!(out, "dx clean: {summary}"))?;
    }
    Ok(())
}

fn remove_local_state(
    workspace: &Path,
    env_get: EnvGet<'_>,
    lock_timeout: Duration,
    removed: &mut Vec<Removed>,
) -> Result<(), DxError> {
    let local = local_dir(workspace);
    if !local.is_dir() {
        return Ok(());
    }
    let user_cache =
        cache_root(env_get, Os::host()).map_err(|error| DxError::failure(error.message))?;
    if user_cache.is_some_and(|root| same_path(&root, &local)) {
        return Err(DxError::failure(format!(
            "{} is also the dx cache that every workspace shares; \
             set DX_CACHE_DIR to another directory in every shell, then run dx clean again",
            local.display()
        )));
    }
    let _lock = acquire_commit_lock(&ManagedRoot::new(local.clone()), lock_timeout)
        .map_err(|error| DxError::failure(error.to_string()))?;
    for entry in CLEAN_ENTRIES {
        let path = local.join(entry);
        let display = format!("{LOCAL_DIR}/{entry}");
        let result = if entry == LEASES {
            remove_dead_leases(&path, &display, removed)
        } else {
            remove_entry(&path, &display, removed)
        };
        result.map_err(|error| {
            DxError::from_io(format!("cannot remove {display}: {error}"), &error)
        })?;
    }
    Ok(())
}

fn remove_entry(path: &Path, display: &str, removed: &mut Vec<Removed>) -> io::Result<()> {
    let kind = classify(path)?;
    let bytes = match kind {
        EntryKind::Missing => return Ok(()),
        EntryKind::Directory => tree_bytes(path),
        EntryKind::File | EntryKind::Link => fs::symlink_metadata(path)?.len(),
    };
    match kind {
        EntryKind::Directory => fs::remove_dir_all(path)?,
        EntryKind::Missing | EntryKind::File | EntryKind::Link => remove_managed(path)?,
    }
    removed.push(Removed {
        path: display.to_owned(),
        bytes,
    });
    Ok(())
}

fn remove_empty_dir(path: &Path) {
    let Err(error) = fs::remove_dir(path) else {
        return;
    };
    let kind = error.kind();
    if kind != io::ErrorKind::NotFound && kind != io::ErrorKind::DirectoryNotEmpty {
        tracing::info!(%error, path = %path.display(), "cannot remove lease directory");
    }
}

fn remove_dead_leases(root: &Path, display: &str, removed: &mut Vec<Removed>) -> io::Result<()> {
    let list = |path: &Path| {
        if_exists(fs::read_dir(path)).map_err(|source| PathIoError::List {
            path: path.to_path_buf(),
            source,
        })
    };
    let Some(kinds) = list(root)? else {
        return Ok(());
    };
    for kind in kinds {
        let kind_dir = kind?;
        if !kind_dir.file_type()?.is_dir() {
            continue;
        }
        for file in list(&kind_dir.path())?.into_iter().flatten() {
            let file_entry = file?;
            let path = file_entry.path();
            let Some(held) = lease::try_lock_file(&path, false)? else {
                continue;
            };
            drop(held);
            let shown = format!(
                "{display}/{}/{}",
                kind_dir.file_name().to_string_lossy(),
                file_entry.file_name().to_string_lossy()
            );
            remove_entry(&path, &shown, removed)?;
        }
        remove_empty_dir(&kind_dir.path());
    }
    remove_empty_dir(root);
    Ok(())
}

fn tree_bytes(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => tree_bytes(&entry.path()),
            _ => entry.metadata().map_or(0, |meta| meta.len()),
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use core::time::Duration;
    use dx_atomic_fs::commit::{DEFAULT_COMMIT_LOCK_TIMEOUT, ManagedRoot, acquire_commit_lock};
    use dx_atomic_fs::lease;
    use dx_atomic_fs::lease::GenerationUse;
    use dx_cli_testing::*;
    use dx_exec_core::common::Env;
    use dx_plan::args::Invocation;
    use dx_worktree::bazel::SLOT_CLEAN;
    use std::ffi::OsString;
    use std::fs;
    use std::path::PathBuf;

    #[derive(Debug)]
    enum Clean {}

    impl Cli for Clean {
        fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
            super::execute_clean(invocation, env, &|_name| None, DEFAULT_COMMIT_LOCK_TIMEOUT)
        }
    }

    type Harness = dx_cli_testing::Harness<Clean>;

    fn local(harness: &Harness, name: &str) -> PathBuf {
        harness.workspace.join(".cache/dx").join(name)
    }

    fn fill(harness: &Harness, name: &str) {
        dx_testing::write(&local(harness, name).join("data"), "x");
    }

    #[test]
    fn clean_removes_rebuildable_entries_and_keeps_user_data() {
        let harness = Harness::new("clean-reset");
        drop(commit_clean_pair(&harness, '1', '2'));
        for name in [
            "bin",
            "bin.next",
            "bin.prev",
            "ide",
            "docs",
            "profile",
            "generate_clean",
        ] {
            fill(&harness, name);
        }
        for name in ["fuzz", "bench", "advisory", "launcher"] {
            fill(&harness, name);
        }
        fs::write(local(&harness, "results.json"), "{}").expect("results");
        fs::write(local(&harness, "sync.targets"), "t").expect("sync targets");
        fs::write(local(&harness, "remote_cache_last_run.json"), "{}").expect("last run");
        let (code, out, err) = harness.run(&["clean"]);
        assert_eq!(code, 0i32, "{out}{err}");
        for name in [
            "setups",
            "environments",
            "generated",
            "bin",
            "bin.next",
            "bin.prev",
            "ide",
            "docs",
            "profile",
            "results.json",
            "sync.targets",
            "remote_cache_last_run.json",
            "generate_clean",
        ] {
            assert!(
                fs::symlink_metadata(local(&harness, name)).is_err(),
                "{name} survived"
            );
        }
        for name in ["fuzz", "bench", "advisory", "launcher"] {
            assert!(local(&harness, name).join("data").exists(), "{name} lost");
        }
        assert_eq!(next_steps(&out), ["dx sync"], "{out}");
        assert!(out.contains("removed .cache/dx/bin ("), "{out}");
        assert!(harness.build_argv.borrow().is_empty(), "no Bazel launch");
    }

    #[test]
    fn clean_keeps_the_cache_every_workspace_shares() {
        let harness = Harness::new("clean-shared");
        fill(&harness, "bin");
        let workspace = harness.workspace.to_str().expect("utf8").to_owned();
        let elsewhere = format!("{workspace}/cache");
        let clean = |vars: &[(&str, &str)]| {
            let invocation = harness
                .parse_words(&["clean", "--output=json"], false)
                .expect("invocation");
            let runner = harness.runner();
            let mut out = Vec::new();
            let mut err = Vec::new();
            let code = super::execute_clean(
                &invocation,
                harness.env(&runner, &mut out, &mut err),
                &|name| {
                    vars.iter()
                        .find(|(key, _value)| *key == name)
                        .map(|(_key, value)| OsString::from(*value))
                },
                DEFAULT_COMMIT_LOCK_TIMEOUT,
            );
            (code, String::from_utf8(out).expect("stdout"))
        };
        let home = [("HOME", workspace.as_str()), ("USERPROFILE", &workspace)];
        let (code, out) = clean(&home);
        assert_eq!(code, 1i32, "{out}");
        assert_eq!(event(&json_events(&out), "error")["code"], "clean_failed");
        assert!(local(&harness, "bin").join("data").exists(), "{out}");
        let [unix, windows] = home;
        let (moved_code, moved_out) = clean(&[unix, windows, ("DX_CACHE_DIR", &elsewhere)]);
        assert_eq!(moved_code, 0i32, "{moved_out}");
        assert!(!local(&harness, "bin").exists(), "{moved_out}");
    }

    #[test]
    fn clean_without_local_state_succeeds() {
        let harness = Harness::new("clean-empty");
        let (code, out, err) = harness.run(&["clean"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(!local(&harness, "").exists());
    }

    #[test]
    fn clean_leaves_the_files_outside_its_cache() {
        let harness = Harness::new("clean-outside");
        fill(&harness, "bin");
        let committed = harness.workspace.join(".dx/advisory.toml");
        dx_testing::write(&committed, "keep");
        let (code, out, err) = harness.run(&["clean"]);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(committed.exists());
    }

    #[test]
    fn clean_removes_a_link_and_keeps_what_it_points_at() {
        let harness = Harness::new("clean-links");
        let outside = harness.workspace.join("my files");
        dx_testing::write(&outside.join("data"), "keep");
        fill(&harness, "ide");
        for link in [local(&harness, "bin"), local(&harness, "ide").join("deep")] {
            dx_os_sys_core::fs::link_dir(&outside, &link).expect("link");
        }
        let (code, out, err) = harness.run(&["clean"]);
        assert_eq!(code, 0i32, "{out}{err}");
        for name in ["bin", "ide"] {
            assert!(
                fs::symlink_metadata(local(&harness, name)).is_err(),
                "{name} survived"
            );
        }
        assert_eq!(
            fs::read_to_string(outside.join("data")).expect("linked file"),
            "keep"
        );
    }

    #[test]
    fn clean_keeps_a_lease_a_live_holder_has() {
        let harness = Harness::new("clean-leases");
        let root = local(&harness, "");
        let held = "a".repeat(64);
        let dead = "b".repeat(64);
        let _lease =
            lease::acquire_shared(&root, GenerationUse::Environment, &held, Duration::ZERO)
                .expect("live lease");
        drop(
            lease::try_acquire_exclusive(&root, GenerationUse::Environment, &dead)
                .expect("dead lease"),
        );
        let (code, out, err) = harness.run(&["clean"]);
        assert_eq!(code, 0i32, "{out}{err}");
        let dir = local(&harness, "leases/environments");
        assert!(dir.join(format!("{held}.lock")).exists());
        assert!(!dir.join(format!("{dead}.lock")).exists());
    }

    #[cfg(unix)]
    #[test]
    fn clean_names_a_lease_directory_it_cannot_read() {
        let harness = Harness::new("clean-unreadable-leases");
        fs::create_dir_all(local(&harness, "")).expect("local");
        let leases = local(&harness, "leases");
        std::os::unix::fs::symlink("leases", &leases).expect("link to itself");
        let (code, out, err) = harness.run(&["clean"]);
        assert_ne!(code, 0i32, "{out}{err}");
        assert!(err.contains(&leases.display().to_string()), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn a_partial_failure_still_lists_what_was_removed() {
        for (args, removed) in [
            (&["clean"][..], "removed .cache/dx/bin (1 bytes)\n"),
            (
                &["clean", "--output=json"][..],
                "removed .cache/dx/bin (1 bytes)",
            ),
        ] {
            let harness = Harness::new("clean-partial");
            fill(&harness, "bin");
            std::os::unix::fs::symlink("leases", local(&harness, "leases"))
                .expect("link to itself");
            let (code, out, err) = harness.run(args);
            assert_ne!(code, 0i32, "{out}{err}");
            assert!(!local(&harness, "bin").exists());
            assert!(out.contains(removed), "{out}{err}");
        }
    }

    #[test]
    fn clean_json_emits_one_notice_per_path_and_a_total() {
        let harness = Harness::new("clean-json");
        fill(&harness, "bin");
        fill(&harness, "ide");
        let (code, out, err) = harness.run(&["clean", "--output=json"]);
        assert_eq!(code, 0i32, "{out}{err}");
        let events = json_events(&out);
        let notices: Vec<_> = events_of_kind(&events, "notice");
        assert_eq!(notices.len(), 3, "{out}");
        assert!(notices.iter().all(|n| n["code"] == "clean_removed"));
        assert_eq!(notices[0]["path"], ".cache/dx/bin");
        assert_eq!(notices[0]["message"], "removed .cache/dx/bin (1 bytes)");
        assert_eq!(notices[2]["message"], "removed 2 paths (2 bytes)");
        assert_eq!(events.last().expect("finished")["exit_code"], 0i32);
    }

    #[test]
    fn clean_exits_one_naming_the_holder_of_the_commit_lock() {
        let harness = Harness::new("clean-busy");
        fill(&harness, "bin");
        let _held = acquire_commit_lock(
            &ManagedRoot::new(local(&harness, "")),
            Duration::from_secs(10),
        )
        .expect("hold the lock");
        fs::write(local(&harness, ".commit.lock.holder"), "dx sync (pid 7)").expect("holder");
        let invocation = harness
            .parse_words(&["clean", "--output=json"], false)
            .expect("invocation");
        let runner = harness.runner();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = super::execute_clean(
            &invocation,
            harness.env(&runner, &mut out, &mut err),
            &|_name| None,
            Duration::ZERO,
        );
        let out = String::from_utf8(out).expect("stdout");
        let err = String::from_utf8(err).expect("stderr");
        assert_eq!(code, 1i32, "{out}{err}");
        let events = json_events(&out);
        let error = event(&events, "error");
        assert_eq!(error["code"], "clean_failed", "{out}");
        assert!(
            error["message"]
                .as_str()
                .is_some_and(|message| message.contains("dx sync (pid 7)")),
            "{out}"
        );
        assert!(
            local(&harness, "bin").exists(),
            "a busy lock deletes nothing"
        );
    }

    #[test]
    fn clean_bazel_and_expunge_run_bazel_clean_with_the_startup_options() {
        for (flag, want) in [
            ("--bazel", vec!["clean"]),
            ("--expunge", vec!["clean", "--expunge"]),
        ] {
            let harness = Harness::new("clean-bazel");
            let startup = "--bazel-startup-option=--output_base=/slot/ob";
            let (code, out, err) = harness.run(&["clean", flag, startup]);
            assert_eq!(code, 0i32, "{out}{err}");
            let calls = harness.build_argv.borrow();
            assert_eq!(calls.len(), 1, "{calls:?}");
            let argv = &calls[0];
            assert!(
                argv.iter().any(|arg| arg == "--output_base=/slot/ob"),
                "{argv:?}"
            );
            let tail: Vec<_> = argv.iter().rev().take(want.len()).rev().collect();
            assert_eq!(tail, want, "{argv:?}");
        }
    }

    #[test]
    fn bazel_clean_in_a_slot_is_refused_before_it_removes_anything() {
        let scratch = dx_test_scratch::tempdir("clean-slot-");
        let main = scratch.path().join("main");
        let slot = scratch.path().join("pool").join("1");
        fs::create_dir_all(&main).expect("main");
        fs::create_dir_all(scratch.path().join("pool").join(".dx")).expect("meta");
        let git = |args: &[&str]| dx_test_git::git_ok(&main, scratch.path(), args);
        dx_test_git::init_main(&main, scratch.path());
        drop(git(&["commit", "--quiet", "--allow-empty", "-m", "base"]));
        drop(git(&[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            slot.to_str().expect("utf8"),
        ]));
        let record = serde_json::json!({
            "slot": 1u32,
            "held": true,
            "branch": Some("feature/a".to_owned()),
            "last_branch": null,
            "session": null,
            "agent": null,
            "pid": null,
            "pid_start": null,
            "boot_id": null,
            "gone": false,
            "stopped_at": null,
            "unclaimed": false,
            "broken": false,
            "leased_at": 0u64,
            "last_used": 0u64,
            "lock_digest": null,
        });
        fs::write(
            scratch.path().join("pool").join(".dx").join("1.json"),
            serde_json::to_vec(&record).expect("json"),
        )
        .expect("record");
        let mut harness = Harness::new("clean-slot");
        harness.workspace = slot.clone();
        harness.cwd = slot;
        fill(&harness, "bin");
        let startup = "--bazel-startup-option=--output_base=/slot/ob";
        let (code, out, err) = harness.run(&["clean", "--bazel", startup]);
        assert_eq!(code, 2i32, "{out}{err}");
        assert!(err.contains(SLOT_CLEAN), "{err}");
        assert!(harness.build_argv.borrow().is_empty());
        assert!(
            local(&harness, "bin").exists(),
            "a refused clean deletes nothing"
        );
        let (retry_code, retry_out, retry_err) = harness.run(&["clean"]);
        assert_eq!(retry_code, 0i32, "{retry_out}{retry_err}");
    }

    #[test]
    fn clean_reports_a_failing_bazel_clean() {
        let mut harness = Harness::new("clean-bazel-fails");
        harness.bazel_code = 7i32;
        let (code, out, err) = harness.run(&["clean", "--bazel"]);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(err.contains("bazel clean"), "{err}");
        let (json_code, json_out, json_err) = harness.run(&["clean", "--bazel", "--output=json"]);
        assert_eq!(json_code, 1i32, "{json_out}{json_err}");
        let events = json_events(&json_out);
        let errors = events_of_kind(&events, "error");
        assert_eq!(errors.len(), 1, "{json_out}");
        assert_eq!(errors[0]["code"], "bazel_failed", "{json_out}");
    }

    #[test]
    fn clean_refuses_apply_and_scopes() {
        let harness = Harness::new("clean-refusals");
        for words in [&["clean", "--apply"][..], &["clean", "//a:b"][..]] {
            let (code, out, err) = harness.run(words);
            assert_eq!(code, 2i32, "{out}{err}");
        }
    }
}
