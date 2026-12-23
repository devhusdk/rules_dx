use crate::Env;
use crate::http;
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, deploy_build_mode, exit_text, pages_redact,
    run_publish, scrubbed_command,
};
use alloc::fmt;
use base64::Engine as _;
use base64::engine::general_purpose;
use core::error::Error;
use core::time::Duration;
use dx_atomic_fs::path_io;
use dx_process_core::capture::RunError;
use std::io;
use std::io::Write as _;
use std::path::Path;
use std::thread;

pub(crate) const OPAM_GATE: OwnerGate = OwnerGate {
    tool: "opam_deploy",
    action: "pull request",
    credentials: &["OPAM_API_TOKEN"],
    approved: "OPAM_PUBLISH_APPROVED",
};

const GITHUB_API: &str = "https://api.github.com";
const UPSTREAM: &str = "ocaml/opam-repository";
const UPSTREAM_BASE: &str = "master";

#[derive(Debug)]
pub(crate) enum OpamError {
    Client(dx_http::Error),
    ForkNotReady {
        fork: String,
    },
    Lint(RunError),
    LintFailed(String),
    NoField {
        pointer: String,
    },
    PackageMismatch {
        declared: String,
        expected: String,
    },
    Status {
        method: String,
        path: String,
        status: u16,
        body: String,
    },
    Transport {
        message: String,
    },
    VersionMismatch {
        declared: String,
        expected: String,
    },
}

impl OpamError {
    fn already_exists(&self) -> bool {
        matches!(self, Self::Status { status: 422, body, method: _method, path: _path } if body.contains("already exists"))
    }
}

impl fmt::Display for OpamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::PackageMismatch {
                ref declared,
                ref expected,
            } => write!(
                f,
                "package mismatch: opam file declares {declared}, BUILD declares {expected}"
            ),
            Self::VersionMismatch {
                ref declared,
                ref expected,
            } => write!(
                f,
                "version mismatch: opam file declares {declared}, BUILD declares {expected}"
            ),
            Self::Client(ref source) => write!(f, "{source}"),
            Self::Lint(ref source) => write!(f, "{source}"),
            Self::LintFailed(ref exit) => write!(f, "opam lint failed with {exit}"),
            Self::Transport { ref message } => f.write_str(message),
            Self::Status {
                ref method,
                ref path,
                ref status,
                ref body,
            } => write!(f, "{method} {path}: HTTP {status}: {body}"),
            Self::NoField { ref pointer } => write!(f, "response has no {pointer}"),
            Self::ForkNotReady { ref fork } => write!(f, "fork {fork} did not become available"),
        }
    }
}

impl Error for OpamError {
    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Client(ref source) => Some(source),
            Self::Lint(ref source) => Some(source),
            Self::LintFailed(_)
            | Self::PackageMismatch { .. }
            | Self::VersionMismatch { .. }
            | Self::Transport { .. }
            | Self::Status { .. }
            | Self::NoField { .. }
            | Self::ForkNotReady { .. } => None,
        }
    }
}

struct Github<'src> {
    client: dx_http::Client,
    token: &'src str,
}

impl Github<'_> {
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<(u16, serde_json::Value), OpamError> {
        let url = format!("{GITHUB_API}{path}");
        let authorization = format!("Bearer {}", self.token);
        let mut headers = vec![
            ("Authorization", authorization.as_str()),
            ("Accept", "application/vnd.github+json"),
            ("User-Agent", "dx-opam-deploy"),
        ];
        let payload;
        let (verb, body_inner) = match (method, body) {
            ("GET", _) => (dx_http::Method::Get, dx_http::Body::Empty),
            (_, body_next) => {
                payload = body_next.unwrap_or(serde_json::Value::Null).to_string();
                headers.push(("Content-Type", "application/json"));
                let verb = match method {
                    "PUT" => dx_http::Method::Put,
                    _ => dx_http::Method::Post,
                };
                (verb, dx_http::Body::Bytes(payload.as_bytes()))
            }
        };
        let response = self
            .client
            .send(verb, &url, &headers, body_inner, 1 << 20)
            .map_err(|error| OpamError::Transport {
                message: pages_redact(&error.to_string(), self.token),
            })?;
        let status = response.status;
        let text = pages_redact(&response.text(), self.token);
        if !(200..300).contains(&status) {
            return Err(OpamError::Status {
                method: method.to_owned(),
                path: path.to_owned(),
                status,
                body: text.trim().to_owned(),
            });
        }
        Ok((status, serde_json::from_str(&text).unwrap_or_default()))
    }
}

pub(crate) fn opam_read_identity(text: &str) -> (Option<String>, Option<String>) {
    let field = |key: &str| {
        text.lines().find_map(|line| {
            let value = line.strip_prefix(key)?.strip_prefix(':')?;
            let value_trimmed = value.split(" #").next().unwrap_or("").trim();
            Some(value_trimmed.trim_matches('"').to_owned())
        })
    };
    (field("name"), field("version"))
}

pub(crate) fn opam_check_identity(
    text: &str,
    package: &str,
    version: &str,
) -> Result<(), OpamError> {
    let (name, declared) = opam_read_identity(text);
    if let Some(name_inner) = name.filter(|name_next| name_next != package) {
        return Err(OpamError::PackageMismatch {
            declared: name_inner,
            expected: package.to_owned(),
        });
    }
    if let Some(declared_inner) = declared.filter(|declared_next| declared_next != version) {
        return Err(OpamError::VersionMismatch {
            declared: declared_inner,
            expected: version.to_owned(),
        });
    }
    Ok(())
}

pub(crate) fn opam_repository_path(package: &str, version: &str) -> String {
    format!("packages/{package}/{package}.{version}/opam")
}

pub(crate) fn opam_branch_name(package: &str, version: &str) -> String {
    let mut branch = String::new();
    for ch in format!("{package}.{version}").chars() {
        let ch_next = if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            ch
        } else {
            '-'
        };
        if ch_next == '.' && branch.ends_with('.') {
            continue;
        }
        branch.push(ch_next);
    }
    let trimmed = branch.trim_matches(|ch| ch == '.' || ch == '-');
    let mut branch_owned = trimmed.to_owned();
    if branch_owned.strip_suffix(".lock").is_some() {
        branch_owned.push_str("-release");
    }
    branch_owned
}

fn opam_lint(env: &Env, opam: &Path, file: &Path, home: &Path) -> Result<(), OpamError> {
    let home_text = home.to_string_lossy().into_owned();
    let mut cmd = scrubbed_command(
        env,
        opam,
        &[PUBLISH_CHILD_ENV_KEEP],
        &[
            ("HOME", home_text.as_str()),
            ("OPAMROOT", home_text.as_str()),
            ("OPAMYES", "1"),
        ],
    );
    let out = run_publish(cmd.arg("lint").arg(file)).map_err(OpamError::Lint)?;
    drop(write!(
        io::stdout(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    ));
    drop(write!(
        io::stderr(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    ));
    if out.success() {
        Ok(())
    } else {
        Err(OpamError::LintFailed(exit_text(&out)))
    }
}

fn text_field(value: &serde_json::Value, pointer: &str) -> Result<String, OpamError> {
    value
        .pointer(pointer)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| OpamError::NoField {
            pointer: pointer.to_owned(),
        })
}

fn fork_ready(probe: Result<(u16, serde_json::Value), OpamError>) -> Result<bool, OpamError> {
    match probe {
        Ok(_) => Ok(true),
        Err(OpamError::Status {
            status: 404,
            method: _method,
            path: _path,
            body: _body,
        }) => Ok(false),
        Err(error) => Err(error),
    }
}

fn opam_live_pull_request(
    package: &str,
    version: &str,
    contents: &[u8],
    token: &str,
) -> Result<String, OpamError> {
    let github = Github {
        client: http::client().map_err(OpamError::Client)?,
        token,
    };
    let fork = text_field(
        &github
            .call(
                "POST",
                &format!("/repos/{UPSTREAM}/forks"),
                Some(serde_json::json!({})),
            )?
            .1,
        "/full_name",
    )?;
    let mut ready = false;
    for _ in 0i32..30i32 {
        if fork_ready(github.call("GET", &format!("/repos/{fork}"), None))? {
            ready = true;
            break;
        }
        thread::sleep(Duration::from_secs(2));
    }
    if !ready {
        return Err(OpamError::ForkNotReady { fork });
    }
    let _unused3 = github.call(
        "POST",
        &format!("/repos/{fork}/merge-upstream"),
        Some(serde_json::json!({"branch": UPSTREAM_BASE})),
    )?;
    let base = text_field(
        &github
            .call(
                "GET",
                &format!("/repos/{UPSTREAM}/git/ref/heads/{UPSTREAM_BASE}"),
                None,
            )?
            .1,
        "/object/sha",
    )?;
    let branch = opam_branch_name(package, version);
    let owner = fork.split('/').next().unwrap_or_default().to_owned();
    match github.call(
        "POST",
        &format!("/repos/{fork}/git/refs"),
        Some(serde_json::json!({"ref": format!("refs/heads/{branch}"), "sha": base})),
    ) {
        Ok(_) => {}
        Err(error) if error.already_exists() => {}
        Err(error) => return Err(error),
    }
    let path = opam_repository_path(package, version);
    let existing = match github.call(
        "GET",
        &format!("/repos/{fork}/contents/{path}?ref={branch}"),
        None,
    ) {
        Ok((_, value)) => Some(text_field(&value, "/sha")?),
        Err(OpamError::Status {
            status: 404,
            method: _method,
            path: _path,
            body: _body,
        }) => None,
        Err(error) => return Err(error),
    };
    let mut put = serde_json::json!({
        "message": format!("Add {package}.{version}"),
        "content": general_purpose::STANDARD.encode(contents),
        "branch": branch,
    });
    if let Some(sha) = existing
        && let Some(object) = put.as_object_mut()
    {
        let _unused2 = object.insert("sha".to_owned(), serde_json::Value::String(sha));
    }
    let _unused1 = github.call("PUT", &format!("/repos/{fork}/contents/{path}"), Some(put))?;
    let head = format!("{owner}:{branch}");
    match github.call(
        "POST",
        &format!("/repos/{UPSTREAM}/pulls"),
        Some(serde_json::json!({
            "title": format!("[new release] {package} ({version})"),
            "head": head,
            "base": UPSTREAM_BASE,
            "body": format!("Adds {package}.{version}."),
        })),
    ) {
        Ok((_, pull)) => text_field(&pull, "/html_url"),
        Err(error) if error.already_exists() => {
            let (_, pulls) = github.call(
                "GET",
                &format!("/repos/{UPSTREAM}/pulls?state=open&head={head}"),
                None,
            )?;
            text_field(&pulls, "/0/html_url")
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn opam_main(
    env: &Env,
    opam_rloc: &str,
    opam_file_rloc: &str,
    target_name: &str,
    package: &str,
    version: &str,
    argv: &[String],
) -> i32 {
    let Some(run) = DeployRun::start(
        env,
        "opam_deploy",
        "the pull request adds exactly the opam file pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    if opam_rloc.is_empty() {
        drop(writeln!(
            io::stderr(),
            "opam_deploy: {target_name}: no opam is pinned for this platform"
        ));
        return 1;
    }
    let (Some(opam), Some(file)) = (run.resolve(opam_rloc), run.resolve(opam_file_rloc)) else {
        return 1;
    };
    let contents = match path_io::read(&file) {
        Ok(contents) => contents,
        Err(error) => {
            drop(writeln!(
                io::stderr(),
                "opam_deploy: {target_name}: {error}"
            ));
            return 1;
        }
    };
    if let Err(error) = opam_check_identity(&String::from_utf8_lossy(&contents), package, version) {
        drop(writeln!(
            io::stderr(),
            "opam_deploy: {target_name}: {error}"
        ));
        return 1;
    }
    let home = run.outdir().join(format!("{target_name}-opam-home"));
    if let Err(error) = path_io::create_dir_all(&home) {
        drop(writeln!(
            io::stderr(),
            "opam_deploy: {target_name}: {error}"
        ));
        return 1;
    }
    if let Err(error) = opam_lint(env, &opam, &file, &home) {
        drop(writeln!(
            io::stderr(),
            "opam_deploy: {target_name}: {error}"
        ));
        return 1;
    }
    if OwnerGate::requested(|key: &str| env.or_empty(key)) {
        let Some(secrets) = OPAM_GATE.live_secrets(|key: &str| env.or_empty(key), Some(version))
        else {
            return 1;
        };
        return match opam_live_pull_request(
            package,
            version,
            &contents,
            secrets.get("OPAM_API_TOKEN"),
        ) {
            Ok(url) => {
                drop(writeln!(io::stdout(), "opam_deploy: opened {url}"));
                0
            }
            Err(error) => {
                drop(writeln!(
                    io::stderr(),
                    "opam_deploy: {target_name}: {error}"
                ));
                1
            }
        };
    }
    drop(writeln!(
        io::stdout(),
        "opam_deploy: would open a pull request to {UPSTREAM} adding {} (build_mode: {})",
        opam_repository_path(package, version),
        deploy_build_mode(env)
    ));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_checks_identity() {
        let text = "opam-version: \"2.0\"\nname: \"demo\"\nversion: \"1.0.0\" # pinned\n";
        assert_eq!(
            opam_read_identity(text),
            (Some("demo".to_owned()), Some("1.0.0".to_owned()))
        );
        opam_check_identity(text, "demo", "1.0.0").expect("expected success");
        let name = opam_check_identity(text, "other", "1.0.0").expect_err("name");
        assert!(matches!(name, OpamError::PackageMismatch { .. }));
        assert_eq!(
            name.to_string(),
            "package mismatch: opam file declares demo, BUILD declares other"
        );
        let version = opam_check_identity(text, "demo", "2.0.0").expect_err("version");
        assert!(matches!(version, OpamError::VersionMismatch { .. }));
        assert_eq!(
            version.to_string(),
            "version mismatch: opam file declares 1.0.0, BUILD declares 2.0.0"
        );
    }

    #[test]
    fn identity_fields_are_optional() {
        let text = "opam-version: \"2.0\"\nsynopsis: \"x\"\n";
        assert_eq!(opam_read_identity(text), (None, None));
        opam_check_identity(text, "demo", "1.0.0").expect("expected success");
    }

    fn status(status: u16, body: &str) -> OpamError {
        OpamError::Status {
            method: "POST".to_owned(),
            path: "/repos/a/b/git/refs".to_owned(),
            status,
            body: body.to_owned(),
        }
    }

    #[test]
    fn status_errors_render_and_detect_existing_objects() {
        let exists = status(422, r#"{"message":"Reference already exists"}"#);
        assert_eq!(
            exists.to_string(),
            r#"POST /repos/a/b/git/refs: HTTP 422: {"message":"Reference already exists"}"#
        );
        assert!(exists.already_exists());
        assert!(
            status(
                422,
                r#"{"message":"A pull request already exists for a:b."}"#
            )
            .already_exists()
        );
        assert!(!status(422, r#"{"message":"Validation Failed"}"#).already_exists());
        assert!(!status(409, "already exists").already_exists());
        assert!(
            !OpamError::NoField {
                pointer: "/sha".to_owned()
            }
            .already_exists()
        );
    }

    #[test]
    fn fork_wait_retries_only_while_the_fork_is_missing() {
        assert!(fork_ready(Ok((200, serde_json::Value::Null))).expect("ready"));
        assert!(!fork_ready(Err(status(404, "Not Found"))).expect("pending"));
        let denied = fork_ready(Err(status(401, "Bad credentials"))).expect_err("denied");
        assert!(
            matches!(denied, OpamError::Status { status: 401, .. }),
            "{denied}"
        );
        let transport = fork_ready(Err(OpamError::Transport {
            message: "connection reset".to_owned(),
        }))
        .expect_err("transport");
        assert_eq!(transport.to_string(), "connection reset");
    }

    #[test]
    fn branch_name_is_a_valid_git_ref() {
        assert_eq!(opam_branch_name("demo", "1.0.0"), "demo.1.0.0");
        assert_eq!(opam_branch_name("demo", "1.2.0~rc1"), "demo.1.2.0-rc1");
        assert_eq!(opam_branch_name("demo", "1..2"), "demo.1.2");
        assert_eq!(opam_branch_name("demo+x", "1.0.0+a b"), "demo-x.1.0.0-a-b");
        assert_eq!(opam_branch_name("demo", "1."), "demo.1");
        assert_eq!(opam_branch_name("demo", "lock"), "demo.lock-release");
    }

    fn stub_opam(dir: &Path, mode: &str) -> std::path::PathBuf {
        dx_testing::stub_tool(dir, mode)
    }

    #[test]
    fn lint_reports_how_opam_ended() {
        let scratch = crate::test_support::scratch_dir();
        let file = scratch.path().join("demo.opam");
        let failing = stub_opam(scratch.path(), "lint-fails");
        assert_eq!(
            opam_lint(&Env::default(), &failing, &file, scratch.path())
                .expect_err("lint fails")
                .to_string(),
            "opam lint failed with exit status: 3"
        );
        let passing = stub_opam(scratch.path(), "succeed");
        opam_lint(&Env::default(), &passing, &file, scratch.path()).expect("lint passes");
    }

    #[cfg(unix)]
    #[test]
    fn lint_reports_a_signal_death() {
        let scratch = crate::test_support::scratch_dir();
        let fake = scratch.path().join("opam");
        let file = scratch.path().join("demo.opam");
        dx_testing::executable_script(&fake, "#!/bin/sh\nkill -9 $$\n");
        assert_eq!(
            opam_lint(&Env::default(), &fake, &file, scratch.path())
                .expect_err("lint dies")
                .to_string(),
            "opam lint failed with signal"
        );
    }

    #[test]
    fn repository_path_follows_the_layout() {
        assert_eq!(
            opam_repository_path("demo", "1.0.0"),
            "packages/demo/demo.1.0.0/opam"
        );
    }

    fn launch_demo(dir: &Path, version: &str, env: &Env) -> i32 {
        let opam = dx_testing::path_text(&stub_opam(dir, "succeed"));
        let text = format!("opam-version: \"2.0\"\nname: \"demo\"\nversion: \"{version}\"\n");
        let file = dx_testing::path_text(&dx_testing::write_at(dir, "demo.opam", text));
        let argv = ["prog".to_owned(), dx_testing::path_text(&dir.join("out"))];
        opam_main(env, &opam, &file, "demo", "demo", version, &argv)
    }

    #[test]
    fn a_live_run_without_approval_opens_no_pull_request() {
        let scratch = crate::test_support::scratch_dir();
        crate::test_support::assert_needs_approval(
            "opam::tests::a_live_run_without_approval_opens_no_pull_request",
            &OPAM_GATE,
            scratch.path(),
            |env| launch_demo(scratch.path(), "1.0.0", env),
        );
    }

    #[test]
    fn a_live_run_of_a_placeholder_version_opens_no_pull_request() {
        let scratch = crate::test_support::scratch_dir();
        crate::test_support::assert_refuses_placeholder(
            "opam::tests::a_live_run_of_a_placeholder_version_opens_no_pull_request",
            &OPAM_GATE,
            "0.0.0",
            scratch.path(),
            |env| launch_demo(scratch.path(), "0.0.0", env),
        );
    }

    #[cfg(unix)]
    #[test]
    fn dry_run_lints_the_pinned_file_and_stops_at_the_first_problem() {
        use crate::test_support::{launch_env, logging_script, script_calls};

        let scratch = crate::test_support::scratch_dir();
        let dir = scratch.path();
        let opam = dir.join("opam");
        let text = "opam-version: \"2.0\"\nname: \"demo\"\nversion: \"1.0.0\"\n";
        let file = dx_testing::path_text(&dx_testing::write_at(dir, "demo.opam", text));
        let argv = ["prog".to_owned(), dx_testing::path_text(&dir.join("out"))];
        for (name, script, opam_rloc, version, code, lints) in [
            ("passes", "exit 0", "opam", "1.0.0", 0, 1),
            ("lint fails", "exit 1", "opam", "1.0.0", 1, 1),
            ("other version", "exit 0", "opam", "2.0.0", 1, 0),
            ("no opam", "exit 0", "", "1.0.0", 1, 0),
        ] {
            logging_script(&opam, script);
            let before = script_calls(&opam).len();
            let env = launch_env(dir, dir, &[]);
            assert_eq!(
                opam_main(&env, opam_rloc, &file, "demo", "demo", version, &argv),
                code,
                "{name}"
            );
            let calls = script_calls(&opam);
            assert_eq!(calls.len() - before, lints, "{name}: {calls:?}");
            assert!(calls.iter().all(|call| call.ends_with(&file)), "{calls:?}");
        }
    }
}
