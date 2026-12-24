use std::io::Write;
use std::path::{Path, PathBuf};

use dx_atomic_fs::path_io::{PathIoError, read_to_string_if_exists};
use dx_error::DxError;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::ActionTally;
use dx_output::{NoticeEvent, OutputMode, write_stderr};
use dx_plan::args::{Command, Invocation};
use dx_process::rc::BazelRcPolicy;
use dx_process::remote_cache::RemoteStatus;
use serde_json::{Value, json};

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
        let key_file = policy
            .remote
            .as_ref()
            .and_then(|state| match &state.status {
                RemoteStatus::MissingKey(path) => {
                    path.as_ref().map(|file| file.display().to_string())
                }
                RemoteStatus::Active(_)
                | RemoteStatus::HelperFailed(_)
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
            &|| Ok(Some("x-buildbuddy-api-key".to_owned())),
            &env_get,
            &read,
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
        quiet(&policy(&[("DX_REMOTE_CACHE", "off")]), &["build"]);
        quiet(&BazelRcPolicy::hermetic(), &["build"]);
    }
}
