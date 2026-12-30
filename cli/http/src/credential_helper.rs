use core::time::Duration;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_process_core::capture::run_captured_with_input;
use serde_json::{Value, json};
use ureq::http::Uri;

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

const BARE_ENV: [&str; 2] = ["PATH", "SystemRoot"];
const WORKSPACE_PREFIX: &str = "%workspace%";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CredentialHelpers {
    workspace: PathBuf,
    values: Vec<String>,
    timeout: Duration,
}

impl CredentialHelpers {
    #[must_use]
    #[inline]
    pub fn new(workspace: &Path, values: Vec<String>, timeout: Option<&str>) -> Option<Self> {
        let timeout = timeout.and_then(duration).unwrap_or(DEFAULT_TIMEOUT);
        (!values.is_empty()).then(|| Self {
            workspace: workspace.to_path_buf(),
            values,
            timeout,
        })
    }

    #[must_use]
    #[inline]
    pub fn encode(&self) -> String {
        let workspace = self.workspace.to_string_lossy().into_owned();
        let timeout = format!("{}ms", self.timeout.as_millis());
        [workspace, timeout]
            .into_iter()
            .chain(self.values.iter().cloned())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[must_use]
    #[inline]
    pub fn decode(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let workspace = lines.next()?;
        let timeout = lines.next()?;
        Self::new(
            Path::new(workspace),
            lines.map(str::to_owned).collect(),
            Some(timeout),
        )
    }

    pub(crate) fn helper(&self, url: &str) -> Option<&str> {
        let uri: Uri = url.parse().ok()?;
        select(&self.values, &uri.host()?.to_ascii_lowercase())
    }

    pub(crate) fn headers(&self, helper: &str, url: &str) -> Result<Vec<(String, String)>, String> {
        ask(helper, &self.workspace, url, self.timeout)
    }
}

#[must_use]
#[inline]
pub fn select<'values>(values: &'values [String], host: &str) -> Option<&'values str> {
    values
        .iter()
        .filter_map(|value| match value.split_once('=') {
            None => Some((0usize, value.as_str())),
            Some((scope, helper)) if scope == host => Some((usize::MAX, helper)),
            Some((scope, helper)) => in_wildcard(host, scope).then_some((scope.len(), helper)),
        })
        .max_by_key(|&(rank, _)| rank)
        .map(|(_, helper)| helper)
}

fn in_wildcard(host: &str, scope: &str) -> bool {
    scope.strip_prefix("*.").is_some_and(|domain| {
        host == domain
            || host
                .strip_suffix(domain)
                .is_some_and(|rest| rest.ends_with('.'))
    })
}

#[inline]
pub fn ask(
    helper: &str,
    workspace: &Path,
    url: &str,
    timeout: Duration,
) -> Result<Vec<(String, String)>, String> {
    run(
        &mut Command::new(program(helper, workspace)),
        helper,
        workspace,
        url,
        timeout,
    )
}

#[must_use]
#[inline]
pub fn program_with_own_key(
    helper: &str,
    workspace: &Path,
    url: &str,
    timeout: Duration,
) -> Option<PathBuf> {
    let path = program(helper, workspace);
    if !path.is_absolute() {
        return None;
    }
    let mut command = Command::new(&path);
    let bare = command.env_clear().envs(
        BARE_ENV
            .iter()
            .filter_map(|name| Some((name, env::var_os(name)?))),
    );
    run(bare, helper, workspace, url, timeout)
        .is_ok_and(|headers| headers.iter().any(|(_, value)| !value.is_empty()))
        .then_some(path)
}

fn run(
    command: &mut Command,
    helper: &str,
    workspace: &Path,
    url: &str,
    timeout: Duration,
) -> Result<Vec<(String, String)>, String> {
    let failed = |reason: String| format!("credential helper {helper} failed for {url}: {reason}");
    let request = json!({ "uri": url }).to_string();
    let done = run_captured_with_input(
        command.arg("get").current_dir(workspace),
        Some(request.as_bytes()),
        timeout,
    )
    .map_err(|error| failed(error.to_string()))?;
    if !done.success() {
        return Err(failed(done.failure()));
    }
    let reply: Value = serde_json::from_slice(&done.stdout)
        .map_err(|error| failed(format!("its answer is not JSON: {error}")))?;
    Ok(reply
        .get("headers")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .flat_map(|(name, values)| {
            values
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|value| (name.clone(), value.to_owned()))
        })
        .collect())
}

fn program(helper: &str, workspace: &Path) -> PathBuf {
    let relative = match helper.strip_prefix(WORKSPACE_PREFIX) {
        Some(rest) => rest.trim_start_matches(['/', '\\']),
        None if helper.contains(['/', '\\']) => helper,
        None => return PathBuf::from(helper),
    };
    workspace.join(relative)
}

fn duration(text: &str) -> Option<Duration> {
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let amount: u64 = digits.parse().ok()?;
    let seconds = |each: u64| Some(Duration::from_secs(amount.saturating_mul(each)));
    match text.strip_prefix(digits)? {
        "ms" => Some(Duration::from_millis(amount)),
        "" | "s" => seconds(1),
        "m" => seconds(60),
        "h" => seconds(3600),
        "d" => seconds(86400),
        _ => None,
    }
}
