use core::time::Duration;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

use dx_atomic_fs::path_io::{PathIoError, read_to_string_if_exists};
use dx_error::DxError;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::ActionTally;
use dx_output::{NoticeEvent, OutputMode, write_stderr};
use dx_plan::args::{Command, Invocation};
use dx_process::rc::BazelRcPolicy;
use dx_process::remote_cache::{Credential, RemoteStatus};
use dx_process_core::capture::{Captured, run_captured_with_input};
use serde_json::{Value, json};

const HELPER_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct LastRun {
    pub disk: u64,
    pub executed: u64,
    pub local: u64,
    pub remote: u64,
}

impl LastRun {
    #[must_use]
    #[inline]
    pub const fn actions(&self) -> u64 {
        self.executed
            .saturating_add(self.disk)
            .saturating_add(self.local)
            .saturating_add(self.remote)
    }
}

#[inline]
pub fn key_header(workspace: &Path) -> Result<Option<String>, DxError> {
    dx_settings::load(workspace).map(|settings| settings.cache_key_header)
}

// Why: a helper that fails counts as having a key, so Bazel runs it too and reports its error.
#[must_use]
#[inline]
pub fn helper_has_key(workspace: &Path, helper: &str, host: &str) -> bool {
    let program = if helper.contains(['/', '\\']) {
        dx_rc::import_path(helper, workspace)
    } else {
        PathBuf::from(helper)
    };
    let request = json!({"uri": format!("https://{host}")}).to_string();
    let answer = run_captured_with_input(
        Process::new(program).arg("get").current_dir(workspace),
        Some(request.as_bytes()),
        HELPER_TIMEOUT,
    );
    answer
        .ok()
        .filter(Captured::success)
        .and_then(|done| serde_json::from_slice::<Value>(&done.stdout).ok())
        .is_none_or(|reply| names_a_key(&reply))
}

fn names_a_key(reply: &Value) -> bool {
    reply
        .get("headers")
        .and_then(Value::as_object)
        .is_some_and(|headers| {
            headers
                .values()
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(Value::as_str)
                .any(|value| !value.is_empty())
        })
}

#[inline]
pub fn warn_if_off(
    invocation: &Invocation,
    policy: &BazelRcPolicy,
    pending: &mut Vec<u8>,
    err: &mut dyn Write,
) {
    if !crate::first_run::bazel_backed(invocation.command) {
        return;
    }
    let verb = if invocation.command == Command::Coverage {
        "coverage"
    } else {
        "build"
    };
    let Some(message) = policy.remote_cache_gap(verb, &invocation.bazel_options) else {
        return;
    };
    write_stderr(err, format_args!("dx: {message}\n"));
    if invocation.output == OutputMode::Json {
        let state = policy.remote.as_ref().ok().and_then(Option::as_ref);
        let key_file = state.and_then(|state| match &state.status {
            RemoteStatus::MissingKey(path) => path.as_ref().map(|file| file.display().to_string()),
            RemoteStatus::RejectedKey(Credential::File(path))
            | RemoteStatus::UnreadableKey { path, .. } => Some(path.display().to_string()),
            RemoteStatus::Active(_)
            | RemoteStatus::HelperFailed(_)
            | RemoteStatus::RejectedKey(_)
            | RemoteStatus::TurnedOff => None,
        });
        let event = dx_output::notice_value(&NoticeEvent {
            path: key_file,
            related_command: Some(invocation.command.name().to_owned()),
            ..NoticeEvent::warning(NoticeCode::RemoteCacheOff, message)
        });
        drop(dx_output::lifecycle::write_event(pending, &event));
    }
}

#[inline]
pub fn warn_if_file_unread(
    invocation: &Invocation,
    workspace: &Path,
    pending: &mut Vec<u8>,
    err: &mut dyn Write,
) {
    if !crate::first_run::bazel_backed(invocation.command) {
        return;
    }
    let file = dx_path::state::local_dir(workspace).join(dx_path::state::REMOTE_CACHE_RC);
    if matches!(file.try_exists(), Ok(false)) {
        return;
    }
    let message = format!(
        "{} is no longer read; put its lines in user.bazelrc",
        file.display()
    );
    write_stderr(err, format_args!("dx: {message}\n"));
    if invocation.output == OutputMode::Json {
        let event = dx_output::notice_value(&NoticeEvent {
            path: Some(file.display().to_string()),
            related_command: Some(invocation.command.name().to_owned()),
            ..NoticeEvent::warning(NoticeCode::RemoteCacheFileUnread, message)
        });
        drop(dx_output::lifecycle::write_event(pending, &event));
    }
}

fn last_run_path(workspace: &Path) -> PathBuf {
    dx_path::state::local_dir(workspace).join(dx_path::state::REMOTE_CACHE_LAST_RUN)
}

#[inline]
pub fn record_last_run(workspace: &Path, tally: &ActionTally) {
    let Some(counts) = tally.total() else {
        return;
    };
    let body = json!({
        "disk": counts.disk,
        "executed": counts.executed,
        "local": counts.local,
        "remote": counts.remote,
    });
    drop(dx_atomic_fs::write_scratch(
        &last_run_path(workspace),
        format!("{body}\n").as_bytes(),
    ));
}

#[inline]
pub fn last_run(workspace: &Path) -> Result<Option<LastRun>, PathIoError> {
    let text = read_to_string_if_exists(&last_run_path(workspace))?;
    Ok(text.as_deref().and_then(parse_last_run))
}

fn parse_last_run(text: &str) -> Option<LastRun> {
    let value: Value = serde_json::from_str(text).ok()?;
    let count = |name: &str| value.get(name).and_then(Value::as_u64).unwrap_or(0);
    Some(LastRun {
        disk: count("disk"),
        executed: count("executed"),
        local: count("local"),
        remote: count("remote"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_cli_testing::invocation as parsed;
    use dx_process::rc::RemoteSetup;

    fn policy(env: &[(&str, &str)]) -> BazelRcPolicy {
        let env_get = |name: &str| {
            env.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        };
        let read = |path: &Path| {
            (path == Path::new("/ws/.bazelrc"))
                .then(|| "common --remote_cache=grpcs://remote.buildbuddy.io\n".to_owned())
        };
        let mut policy = BazelRcPolicy::from_env(&env_get, Path::new("/ws"), &read);
        policy.use_remote_cache(
            &RemoteSetup::new(&[], &|_, _| false, &|| {
                Ok(Some("x-buildbuddy-api-key".to_owned()))
            }),
            &env_get,
            &|path| Ok(read(path)),
        );
        policy
    }

    fn warn(policy: &BazelRcPolicy, words: &[&str]) -> (String, Vec<Value>) {
        let mut pending = Vec::new();
        let mut err = Vec::new();
        warn_if_off(&parsed(words), policy, &mut pending, &mut err);
        let events = String::from_utf8(pending)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        (String::from_utf8(err).unwrap(), events)
    }

    #[test]
    fn a_helper_has_a_key_when_it_answers_one_or_fails() {
        let _fork = dx_testing::forking();
        let scratch = dx_test_scratch::tempdir("dx-notices-helper-");
        let root = scratch.path();
        for (name, answer, exit, want) in [
            ("key", r#"{"headers":{"x-key":["k3y"]}}"#, 0, true),
            ("none", r#"{"headers":{}}"#, 0, false),
            ("empty", r#"{"headers":{"x-key":[""]}}"#, 0, false),
            ("broken", "no json", 0, true),
            ("failed", r#"{"headers":{}}"#, 1, true),
        ] {
            let (file, script) = if cfg!(windows) {
                (
                    format!("{name}.bat"),
                    format!("@echo off\r\necho {answer}\r\nexit /b {exit}\r\n"),
                )
            } else {
                (
                    format!("{name}.sh"),
                    format!("#!/bin/sh\ncat > /dev/null\necho '{answer}'\nexit {exit}\n"),
                )
            };
            let path = root.join(&file);
            std::fs::write(&path, script).unwrap();
            dx_os_sys_core::fs::set_executable(&path).unwrap();
            for helper in [format!("%workspace%/{file}"), path.display().to_string()] {
                assert_eq!(
                    helper_has_key(root, &helper, "cache.example"),
                    want,
                    "{helper}"
                );
            }
        }
        assert!(helper_has_key(root, "/no/such/helper", "cache.example"));
    }

    #[test]
    fn a_missing_key_warns_once_and_names_the_fix() {
        let missing = policy(&[("HOME", "/home/u")]);
        let (text, events) = warn(&missing, &["build", "//..."]);
        let key_file = Path::new("/home/u")
            .join(".config")
            .join("dx")
            .join("remote-cache")
            .join("remote.buildbuddy.io")
            .display()
            .to_string();
        assert_eq!(
            text,
            format!(
                "dx: remote cache grpcs://remote.buildbuddy.io is off: no key found; set DX_REMOTE_CACHE_KEY or write the key to {key_file}\n"
            )
        );
        assert_eq!(events, Vec::<Value>::new());
        let (json_text, json_events) = warn(&missing, &["test", "--output=json"]);
        assert_eq!(json_text.lines().count(), 1, "{json_text}");
        assert_eq!(json_events.len(), 1, "{json_events:?}");
        let event = &json_events[0];
        assert_eq!(event["code"], NoticeCode::RemoteCacheOff.name());
        assert_eq!(event["severity"], "warning");
        assert_eq!(event["path"], key_file.as_str());
        assert_eq!(event["related_command"], "test");
        assert!(
            event["message"]
                .as_str()
                .unwrap()
                .contains("DX_REMOTE_CACHE_KEY")
        );
    }

    #[test]
    fn a_rejected_key_warns_once_and_names_where_the_key_is() {
        let key_file = Path::new("/home/u").join("key");
        for (credential, path) in [
            (Credential::Env("DX_REMOTE_CACHE_KEY"), None),
            (
                Credential::File(key_file.clone()),
                Some(key_file.display().to_string()),
            ),
        ] {
            let mut rejected = policy(&[("DX_REMOTE_CACHE_KEY", "k3y")]);
            if let Ok(Some(state)) = rejected.remote.as_mut() {
                state.status = RemoteStatus::RejectedKey(credential);
            }
            let (text, events) = warn(&rejected, &["build", "--output=json"]);
            assert_eq!(text.lines().count(), 1, "{text}");
            assert!(text.contains("rejected the key"), "{text}");
            let [event] = events.as_slice() else {
                panic!("one event: {events:?}");
            };
            assert_eq!(event["code"], NoticeCode::RemoteCacheOff.name());
            assert_eq!(event["path"].as_str(), path.as_deref());
        }
    }

    #[test]
    fn a_leftover_remote_cache_rc_warns_without_being_touched() {
        let scratch = dx_test_scratch::tempdir("dx-notices-unread-rc-");
        let root = scratch.path();
        let run = |words: &[&str]| {
            let mut pending = Vec::new();
            let mut err = Vec::new();
            warn_if_file_unread(&parsed(words), root, &mut pending, &mut err);
            (
                String::from_utf8(err).unwrap(),
                String::from_utf8(pending).unwrap(),
            )
        };
        assert_eq!(run(&["build"]), (String::new(), String::new()));
        let file = dx_path::state::local_dir(root).join(dx_path::state::REMOTE_CACHE_RC);
        std::fs::create_dir_all(dx_path::state::local_dir(root)).unwrap();
        std::fs::write(&file, "build --x\n").unwrap();
        assert_eq!(run(&["status"]), (String::new(), String::new()));
        let (text, events) = run(&["build", "--output=json"]);
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(text.contains("user.bazelrc"), "{text}");
        let event: Value = serde_json::from_str(events.trim()).unwrap();
        assert_eq!(event["code"], NoticeCode::RemoteCacheFileUnread.name());
        assert_eq!(event["path"], file.display().to_string().as_str());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "build --x\n");
    }

    #[test]
    fn no_warning_when_the_cache_is_on_handed_to_the_rc_or_not_needed() {
        let quiet = |policy: &BazelRcPolicy, words: &[&str]| {
            let (text, events) = warn(policy, words);
            assert!(text.is_empty() && events.is_empty(), "{words:?}: {text}");
        };
        let missing = policy(&[("HOME", "/home/u")]);
        quiet(&missing, &["status"]);
        quiet(
            &missing,
            &["build", "--", "--remote_cache=grpc://other:9092"],
        );
        quiet(&policy(&[("DX_REMOTE_CACHE_KEY", "k3y")]), &["build"]);
        quiet(&policy(&[("DX_REMOTE_CACHE_OFF", "1")]), &["build"]);
        quiet(&BazelRcPolicy::hermetic(), &["build"]);
    }
}
