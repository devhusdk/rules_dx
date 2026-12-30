use core::time::Duration;
use std::io::Write;
use std::path::{Path, PathBuf};

use dx_atomic_fs::path_io::{PathIoError, read_to_string_if_exists};
use dx_error::DxError;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::ActionTally;
use dx_output::{NoticeEvent, OutputMode, write_stderr};
use dx_plan::args::{Command, Invocation};
use dx_process::rc::BazelRcPolicy;
use dx_process::remote_cache::{Credential, RemoteStatus};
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
    let url = format!("https://{host}");
    dx_http::credential_helper::ask(helper, workspace, &url, HELPER_TIMEOUT)
        .map_or(true, |headers| {
            headers.iter().any(|(_, value)| !value.is_empty())
        })
}

#[must_use]
#[inline]
pub fn helper_with_own_key(workspace: &Path, helper: &str, host: &str) -> Option<PathBuf> {
    let url = format!("https://{host}");
    dx_http::credential_helper::program_with_own_key(helper, workspace, &url, HELPER_TIMEOUT)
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
    fn only_a_helper_that_needs_no_environment_and_has_a_path_is_kept() {
        let _fork = dx_testing::forking();
        let scratch = dx_test_scratch::tempdir("dx-notices-own-key-");
        let root = scratch.path();
        let answer = |value: &str| format!(r#"{{"headers":{{"x-key":["{value}"]}}}}"#);
        for (name, value, exit, kept) in [
            ("own", "k3y", 0i32, true),
            ("empty", "", 0, false),
            ("failed", "k3y", 1, false),
            (
                "env",
                if cfg!(windows) {
                    "%CARGO_PKG_NAME%"
                } else {
                    "$TEST_TMPDIR"
                },
                0,
                false,
            ),
        ] {
            let text = answer(value);
            let (file, script) = if cfg!(windows) {
                (
                    format!("{name}.bat"),
                    format!("@echo off\r\necho {text}\r\nexit /b {exit}\r\n"),
                )
            } else {
                (
                    format!("{name}.sh"),
                    format!("#!/bin/sh\ncat > /dev/null\ncat <<EOF\n{text}\nEOF\nexit {exit}\n"),
                )
            };
            let path = root.join(&file);
            std::fs::write(&path, script).unwrap();
            dx_os_sys_core::fs::set_executable(&path).unwrap();
            assert_eq!(
                helper_with_own_key(root, &format!("%workspace%/{file}"), "cache.example"),
                kept.then_some(path),
                "{name}"
            );
        }
        assert_eq!(helper_with_own_key(root, "bare", "cache.example"), None);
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
