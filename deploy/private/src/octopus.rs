use crate::Env;
use crate::archive::basename;
use crate::http;
use crate::http::query_escape;
use crate::run::{
    DeployRun, OwnerGate, deploy_build_mode, pages_redact, placeholder_refusal, resolve_version,
};
use crate::stage::copy_verified;
use alloc::fmt;
use core::error::Error;
use dx_atomic_fs::path_io::PathIoError;
use serde_json::{Value, json};
use std::fs;
use std::fs::File;
use std::io;
use std::io::Write as _;
use std::path::{Path, PathBuf};

const API_KEY_HEADER: &str = "X-Octopus-ApiKey";
const SPACES_ROUTE: &str = "spaces/all";
const UPLOAD_ROUTE: &str = "packages/raw?overwriteMode=FailIfExists";
const RELEASE_ROUTE: &str = "releases/create/v1";
const DEPLOY_ROUTE: &str = "deployments/create/untenanted/v1";
const SPACE_ID_PLACEHOLDER: &str = "{spaceId}";
const REPLY_LIMIT: u64 = 1 << 20;

pub(crate) const OCTOPUS_GATE: OwnerGate = OwnerGate {
    tool: "octopus_deploy",
    action: "push",
    credentials: &["OCTOPUS_API_TOKEN"],
    approved: "OCTOPUS_PUBLISH_APPROVED",
};

#[derive(Debug)]
#[non_exhaustive]
pub struct OctopusDrop<'src> {
    pub channel: &'src str,
    pub deploy_name: &'src str,
    pub deploy_to: &'src [String],
    pub project: &'src str,
    pub server: &'src str,
    pub space: &'src str,
    pub version: &'src str,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct OctopusLaunch<'src> {
    pub channel: &'src str,
    pub deploy_name: &'src str,
    pub deploy_to: &'src [String],
    pub package: &'src str,
    pub package_rloc: &'src str,
    pub project: &'src str,
    pub space_default: &'src str,
    pub url_default: &'src str,
    pub version: &'src str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OctopusStep {
    Deploy,
    Push,
    Release,
    Space,
}

impl fmt::Display for OctopusStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match *self {
            Self::Space => "space lookup",
            Self::Push => "package upload",
            Self::Release => "release create",
            Self::Deploy => "deployment create",
        })
    }
}

#[derive(Debug)]
pub(crate) enum OctopusError {
    BadSpaces {
        url: String,
        message: String,
    },
    NoDefaultSpace,
    NoFileName {
        path: PathBuf,
    },
    NoSpace {
        space: String,
    },
    Read(PathIoError),
    Rejected {
        step: OctopusStep,
        status: u16,
    },
    Status {
        step: OctopusStep,
        url: String,
        status: u16,
        detail: String,
    },
    Transport {
        step: OctopusStep,
        url: String,
        message: String,
    },
}

impl OctopusError {
    pub(crate) const fn step(&self) -> OctopusStep {
        match *self {
            Self::NoFileName { .. } | Self::Read(_) => OctopusStep::Push,
            Self::BadSpaces { .. } | Self::NoSpace { .. } | Self::NoDefaultSpace => {
                OctopusStep::Space
            }
            Self::Transport { ref step, .. }
            | Self::Rejected { ref step, .. }
            | Self::Status { ref step, .. } => *step,
        }
    }
}

impl fmt::Display for OctopusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NoFileName { ref path } => {
                write!(f, "octopus_deploy: {} has no file name", path.display())
            }
            Self::Read(ref source) => write!(f, "octopus_deploy: {source}"),
            Self::Transport {
                ref step,
                ref url,
                ref message,
            } => {
                write!(f, "octopus_deploy: {step} at {url} failed: {message}")
            }
            Self::Rejected {
                ref step,
                ref status,
            } => write!(
                f,
                "octopus_deploy: {step}: Octopus rejected OCTOPUS_API_TOKEN (HTTP {status})"
            ),
            Self::Status {
                ref step,
                ref url,
                ref status,
                ref detail,
            } => write!(
                f,
                "octopus_deploy: {step} at {url} failed with HTTP {status}: {detail}"
            ),
            Self::BadSpaces {
                ref url,
                ref message,
            } => {
                write!(
                    f,
                    "octopus_deploy: cannot read the spaces from {url}: {message}"
                )
            }
            Self::NoSpace { ref space } => write!(
                f,
                "octopus_deploy: no Octopus space has the name or id '{}'",
                space.escape_debug()
            ),
            Self::NoDefaultSpace => {
                f.write_str("octopus_deploy: the Octopus server has no default space")
            }
        }
    }
}

impl Error for OctopusError {
    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Read(ref source) => Some(source),
            Self::NoFileName { .. }
            | Self::Transport { .. }
            | Self::Rejected { .. }
            | Self::Status { .. }
            | Self::BadSpaces { .. }
            | Self::NoSpace { .. }
            | Self::NoDefaultSpace => None,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OctopusSpace {
    id: String,
    #[serde(default)]
    is_default: bool,
    name: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct OctopusErrorReply {
    error_message: String,
    #[serde(default)]
    errors: Vec<String>,
}

struct OctopusApi<'src> {
    api_key: &'src str,
    client: &'src dx_http::Client,
    server: &'src str,
}

impl OctopusApi<'_> {
    fn call(
        &self,
        step: OctopusStep,
        method: dx_http::Method,
        url: &str,
        body_headers: &[(&str, &str)],
        body: dx_http::Body<'_>,
    ) -> Result<dx_http::Response, OctopusError> {
        let mut headers = vec![
            (API_KEY_HEADER, self.api_key),
            ("Accept", "application/json"),
        ];
        headers.extend_from_slice(body_headers);
        let response = self
            .client
            .send(method, url, &headers, body, REPLY_LIMIT)
            .map_err(|error| OctopusError::Transport {
                step,
                url: url.to_owned(),
                message: pages_redact(&error.to_string(), self.api_key),
            })?;
        match response.status {
            200..=299 => Ok(response),
            401 | 403 => Err(OctopusError::Rejected {
                step,
                status: response.status,
            }),
            status => Err(OctopusError::Status {
                step,
                url: url.to_owned(),
                status,
                detail: pages_redact(&octopus_error_detail(&response.text()), self.api_key),
            }),
        }
    }

    fn post_json(
        &self,
        step: OctopusStep,
        space_id: &str,
        route: &str,
        body: &Value,
    ) -> Result<(), OctopusError> {
        let url = octopus_space_url(self.server, &query_escape(space_id), route);
        let bytes = body.to_string().into_bytes();
        self.call(
            step,
            dx_http::Method::Post,
            &url,
            &[("Content-Type", "application/json")],
            dx_http::Body::Bytes(&bytes),
        )
        .map(drop)
    }

    fn space_id(&self, space: &str) -> Result<String, OctopusError> {
        let url = octopus_api_url(self.server, SPACES_ROUTE);
        let response = self.call(
            OctopusStep::Space,
            dx_http::Method::Get,
            &url,
            &[],
            dx_http::Body::Empty,
        )?;
        let spaces: Vec<OctopusSpace> =
            serde_json::from_slice(&response.body).map_err(|error| OctopusError::BadSpaces {
                url: url.clone(),
                message: error.to_string(),
            })?;
        let found = if space.is_empty() {
            spaces.iter().find(|item| item.is_default)
        } else {
            spaces
                .iter()
                .find(|item| item.name.eq_ignore_ascii_case(space))
                .or_else(|| {
                    spaces
                        .iter()
                        .find(|item| item.id.eq_ignore_ascii_case(space))
                })
        };
        match found {
            Some(found_owned) => Ok(found_owned.id.clone()),
            None if space.is_empty() => Err(OctopusError::NoDefaultSpace),
            None => Err(OctopusError::NoSpace {
                space: space.to_owned(),
            }),
        }
    }

    fn upload(&self, space_id: &str, package: &Path) -> Result<(), OctopusError> {
        let name = package
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| OctopusError::NoFileName {
                path: package.to_path_buf(),
            })?;
        let mut file = File::open(package).map_err(|source| {
            OctopusError::Read(PathIoError::Read {
                path: package.to_path_buf(),
                source,
            })
        })?;
        let form = http::multipart_form(&[], "file", name, &mut file, package)
            .map_err(OctopusError::Read)?;
        let length = form.length.to_string();
        let url = octopus_space_url(self.server, &query_escape(space_id), UPLOAD_ROUTE);
        self.call(
            OctopusStep::Push,
            dx_http::Method::Post,
            &url,
            &[
                ("Content-Type", form.content_type.as_str()),
                ("Content-Length", length.as_str()),
            ],
            dx_http::Body::File(Box::new(form.file)),
        )
        .map(drop)
    }
}

pub(crate) fn octopus_api_url(server: &str, route: &str) -> String {
    format!("{}/api/{route}", server.trim_end_matches('/'))
}

fn octopus_space_url(server: &str, space_segment: &str, route: &str) -> String {
    octopus_api_url(server, &format!("{space_segment}/{route}"))
}

pub(crate) fn octopus_release_body(spec: &OctopusDrop<'_>, space_id: &str) -> Value {
    json!({
        "spaceId": space_id,
        "spaceIdOrName": space_id,
        "projectName": spec.project,
        "channelName": spec.channel,
        "releaseVersion": spec.version,
    })
}

pub(crate) fn octopus_deploy_body(spec: &OctopusDrop<'_>, space_id: &str) -> Option<Value> {
    (!spec.deploy_to.is_empty()).then(|| {
        json!({
            "spaceId": space_id,
            "spaceIdOrName": space_id,
            "projectName": spec.project,
            "releaseVersion": spec.version,
            "environmentNames": spec.deploy_to,
        })
    })
}

fn octopus_plan(spec: &OctopusDrop<'_>, package_name: &str) -> Vec<String> {
    let url = |route| octopus_space_url(spec.server, SPACE_ID_PLACEHOLDER, route);
    let space = if spec.space.is_empty() {
        "(default space)"
    } else {
        spec.space
    };
    let mut lines = vec![
        format!("space: {space}"),
        format!("POST {} file={package_name}", url(UPLOAD_ROUTE)),
        format!(
            "POST {} {}",
            url(RELEASE_ROUTE),
            octopus_release_body(spec, SPACE_ID_PLACEHOLDER)
        ),
    ];
    if let Some(body) = octopus_deploy_body(spec, SPACE_ID_PLACEHOLDER) {
        lines.push(format!("POST {} {body}", url(DEPLOY_ROUTE)));
    }
    lines
}

pub(crate) fn octopus_archive_version(package: &str, filename: &str) -> Option<String> {
    let rest = filename.strip_prefix(package)?.strip_prefix('.')?;
    let version = rest.strip_suffix(".tar.gz")?;
    (!version.is_empty()).then(|| version.to_owned())
}

pub(crate) fn octopus_build_drop(
    package_src: &Path,
    outdir: &Path,
    spec: &OctopusDrop<'_>,
) -> io::Result<PathBuf> {
    let src_str = package_src.to_string_lossy();
    if !src_str.ends_with(".tar.gz") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "octopus drop: want exactly one .tar.gz source (archive_deploy output), got '{src_str}'"
            ),
        ));
    }
    if spec.deploy_name.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "octopus drop: need a non-empty deploy name",
        ));
    }
    if spec.project.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "octopus drop: need a non-empty project",
        ));
    }
    if spec.channel.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "octopus drop: need a non-empty channel",
        ));
    }
    if spec.version.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "octopus drop: need a non-empty version",
        ));
    }
    let drop = outdir.join(format!("{}-drop", spec.deploy_name));
    fs::create_dir_all(&drop)?;
    let base = basename(package_src)?;
    let dest = drop.join(&base);
    let digest = copy_verified(package_src, &dest)?;
    let manifest = format!(
        "# would-run manifest for octopus_deploy (local default publishes nothing)\n{}\npackage-sha256: {digest}  {base}\n",
        octopus_plan(spec, &base).join("\n"),
    );
    fs::write(drop.join("would-run.txt"), manifest.as_bytes())?;
    Ok(drop)
}

fn octopus_error_detail(body: &str) -> String {
    match serde_json::from_str::<OctopusErrorReply>(body) {
        Ok(reply) if reply.errors.is_empty() => reply.error_message,
        Ok(reply) => format!("{}: {}", reply.error_message, reply.errors.join("; ")),
        Err(_) => body.trim().to_owned(),
    }
}

pub(crate) fn octopus_live_publish(
    client: &dx_http::Client,
    package: &Path,
    spec: &OctopusDrop<'_>,
    api_key: &str,
) -> Result<(), OctopusError> {
    let api = OctopusApi {
        client,
        server: spec.server,
        api_key,
    };
    let space_id = api.space_id(spec.space)?;
    api.upload(&space_id, package)?;
    api.post_json(
        OctopusStep::Release,
        &space_id,
        RELEASE_ROUTE,
        &octopus_release_body(spec, &space_id),
    )?;
    if let Some(body) = octopus_deploy_body(spec, &space_id) {
        api.post_json(OctopusStep::Deploy, &space_id, DEPLOY_ROUTE, &body)?;
    }
    Ok(())
}

fn octopus_rerun_hint(step: OctopusStep, name: &str, spec: &OctopusDrop<'_>) -> Option<String> {
    match step {
        OctopusStep::Space => None,
        OctopusStep::Push => Some(format!(
            "octopus_deploy: could not push package {name} ({} {}); if this version already exists in Octopus, publish a new version or delete it in Octopus first (FailIfExists)",
            spec.project, spec.version
        )),
        OctopusStep::Release => Some(format!(
            "octopus_deploy: package {name} is already pushed; a rerun will fail on push (FailIfExists)"
        )),
        OctopusStep::Deploy => Some(format!(
            "octopus_deploy: release {} {} is already created; a rerun will fail on push (FailIfExists)",
            spec.project, spec.version
        )),
    }
}

fn octopus_live_refusal(version: &str, server: &str) -> Option<String> {
    if let Some(refusal) = placeholder_refusal("octopus_deploy", version) {
        return Some(refusal.to_string());
    }
    if server.is_empty() || server == "https://octopus.example.invalid" {
        return Some(
            "octopus_deploy: live push needs OCTOPUS_URL plus explicit owner approval (OCTOPUS_PUBLISH_APPROVED=1); refusing"
                .to_owned(),
        );
    }
    let host = server
        .strip_prefix("https://")
        .map(|rest| rest.split(['/', '?', '#']).next().unwrap_or(""));
    match host {
        Some(host_inner) if host_inner.contains('@') => Some(
            "octopus_deploy: live push refuses a server URL with a user or password; refusing"
                .to_owned(),
        ),
        Some(host_next)
            if !host_next.is_empty()
                && !server
                    .chars()
                    .any(|ch| ch.is_control() || ch.is_whitespace()) =>
        {
            None
        }
        _ => Some(format!(
            "octopus_deploy: live push needs an https server URL, got '{}'; refusing",
            server.escape_debug()
        )),
    }
}

fn octopus_live_main(env: &Env, package: &Path, spec: &OctopusDrop<'_>) -> i32 {
    if let Some(refusal) = octopus_live_refusal(spec.version, spec.server) {
        drop(writeln!(io::stderr(), "{refusal}"));
        return 1;
    }
    let Some(secrets) = OCTOPUS_GATE.live_secrets(|key: &str| env.or_empty(key), None) else {
        return 1;
    };
    let client = match http::client() {
        Ok(client) => client,
        Err(error) => {
            drop(writeln!(io::stderr(), "octopus_deploy: {error}"));
            return 1;
        }
    };
    let name = package
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match octopus_live_publish(&client, package, spec, secrets.get("OCTOPUS_API_TOKEN")) {
        Ok(()) => {
            drop(writeln!(
                io::stdout(),
                "octopus_deploy: pushed package {name}"
            ));
            drop(writeln!(
                io::stdout(),
                "octopus_deploy: created release {} {} on channel {}",
                spec.project,
                spec.version,
                spec.channel
            ));
            for target in spec.deploy_to {
                drop(writeln!(
                    io::stdout(),
                    "octopus_deploy: queued deploy of {} {} to {target}",
                    spec.project,
                    spec.version
                ));
            }
            0
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            if let Some(hint) = octopus_rerun_hint(error.step(), &name, spec) {
                drop(writeln!(io::stderr(), "{hint}"));
            }
            1
        }
    }
}

fn env_override(value: String, default: &str) -> String {
    if value.is_empty() {
        default.to_owned()
    } else {
        value
    }
}

pub(crate) fn octopus_main(env: &Env, spec: &OctopusLaunch<'_>, argv: &[String]) -> i32 {
    let Some(run) = DeployRun::start(
        env,
        "octopus_deploy",
        "the drop is exactly the file pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let outdir = run.outdir();
    let Some(package) = run.resolve(spec.package_rloc) else {
        return 1;
    };
    let filename = package
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let found = octopus_archive_version(spec.package, &filename);
    let version = match resolve_version("octopus_deploy", &filename, found.as_deref(), spec.version)
    {
        Ok(version) => version,
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            return 1;
        }
    };
    let space = env_override(env.or_empty("OCTOPUS_SPACE"), spec.space_default);
    let server = env_override(env.or_empty("OCTOPUS_URL"), spec.url_default);
    let deploy_to: Vec<String> = spec
        .deploy_to
        .iter()
        .filter(|item| !item.is_empty())
        .cloned()
        .collect();
    let drop_spec = OctopusDrop {
        deploy_name: spec.deploy_name,
        project: spec.project,
        channel: spec.channel,
        version: &version,
        deploy_to: &deploy_to,
        space: &space,
        server: &server,
    };
    if OwnerGate::requested(|key: &str| env.or_empty(key)) {
        return octopus_live_main(env, &package, &drop_spec);
    }
    match octopus_build_drop(&package, outdir, &drop_spec) {
        Ok(drop_dir) => {
            let build_mode = deploy_build_mode(env);
            drop(writeln!(
                io::stdout(),
                "octopus_deploy: staged {} {} (build_mode: {build_mode})",
                spec.project,
                version
            ));
            drop(writeln!(io::stdout(), "  drop: {}", drop_dir.display()));
            drop(writeln!(
                io::stdout(),
                "  manifest: {}",
                drop_dir.join("would-run.txt").display()
            ));
            0
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "octopus_deploy: {error}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use alloc::sync::Arc;
    use std::net::TcpListener;
    use std::sync::Mutex;
    use std::thread;

    const FAKE_KEY: &str = "API-FAKEOCTOPUSKEY";
    const FAKE_SPACES: &str = r#"[{"Id":"Spaces-1","Name":"Default","IsDefault":true},{"Id":"Spaces-2","Name":"Team A","IsDefault":false}]"#;

    struct SeenRequest {
        body: Vec<u8>,
        headers: Vec<(String, String)>,
        line: String,
    }

    impl SeenRequest {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|key_row| {
                    let (ref key, _) = **key_row;
                    key == name
                })
                .map(|value_row| {
                    let (_, ref value) = *value_row;
                    value.as_str()
                })
        }
    }

    struct FakeOctopus {
        origin: String,
        seen: Arc<Mutex<Vec<SeenRequest>>>,
    }

    impl FakeOctopus {
        fn lines(&self) -> Vec<String> {
            self.seen
                .lock()
                .expect("seen")
                .iter()
                .map(|request| request.line.clone())
                .collect()
        }

        fn start(routes: &[(&str, u16, &str)]) -> Self {
            use std::io::Write as _;
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            let origin = format!("http://{}", listener.local_addr().expect("addr"));
            let seen = Arc::new(Mutex::new(Vec::new()));
            let routes_next: Vec<(String, u16, String)> = routes
                .iter()
                .map(|route_row| {
                    let (route, ref status, body) = *route_row;
                    (route.to_owned(), *status, body.to_owned())
                })
                .collect();
            let record = Arc::clone(&seen);
            let _unused1 = thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream_next) = stream else { return };
                    let Some((line, headers, body)) = fake_read_request(&mut stream_next) else {
                        continue;
                    };
                    let route = line
                        .rsplit_once(' ')
                        .map_or(line.as_str(), |(item, _)| item);
                    let (status, reply) = routes_next
                        .iter()
                        .find(|want_row| {
                            let (ref want, _, _) = **want_row;
                            want == route
                        })
                        .map_or_else(
                            || (404, "{}".to_owned()),
                            |status_row| {
                                let (_, ref status, ref body_owned) = *status_row;
                                (*status, body_owned.clone())
                            },
                        );
                    record.lock().expect("seen").push(SeenRequest {
                        body,
                        headers,
                        line,
                    });
                    let head = format!(
                        "HTTP/1.1 {status} Fake\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        reply.len()
                    );
                    drop(stream_next.write_all(head.as_bytes()));
                    drop(stream_next.write_all(reply.as_bytes()));
                }
            });
            Self { origin, seen }
        }
    }

    #[test]
    fn archive_version_comes_from_the_filename() {
        assert_eq!(
            octopus_archive_version("demo", "demo.1.2.3-rc.1.tar.gz").as_deref(),
            Some("1.2.3-rc.1")
        );
        assert_eq!(octopus_archive_version("demo", "demo.tar.gz"), None);
        assert_eq!(octopus_archive_version("demo", "other.1.0.0.tar.gz"), None);
        assert_eq!(octopus_archive_version("demo", "demo.1.0.0.zip"), None);
    }

    #[test]
    fn live_refusal_wants_a_real_version_and_an_https_server() {
        let ok = "https://octopus.example.com";
        assert_eq!(octopus_live_refusal("1.2.3", ok), None);
        assert_eq!(
            octopus_live_refusal("1.2.3", "https://o.example:8443/api"),
            None
        );
        for version in ["0.0.0", "v0.0.0", "0.0.0-dryrun"] {
            let refusal = octopus_live_refusal(version, ok).expect("placeholder version");
            assert!(refusal.contains("placeholder version"), "{refusal}");
        }
        for server in ["", "https://octopus.example.invalid"] {
            let refusal = octopus_live_refusal("1.2.3", server).expect("no server");
            assert!(refusal.contains("needs OCTOPUS_URL"), "{refusal}");
        }
        for server in [
            "http://octopus.example.com",
            "octopus.example.com",
            "https://",
            "https:///api",
            "https://o.example/a b",
            "https://o.example/\n--apiKey",
        ] {
            let refusal = octopus_live_refusal("1.2.3", server).expect("bad server");
            assert!(
                refusal.contains("needs an https server URL"),
                "{server}: {refusal}"
            );
            assert!(!refusal.contains('\n'), "{refusal:?}");
        }
        let refusal =
            octopus_live_refusal("1.2.3", "https://bot:hunter2@o.example").expect("credentials");
        assert!(refusal.contains("user or password"), "{refusal}");
        assert!(!refusal.contains("hunter2"), "{refusal}");
    }

    #[test]
    fn octopus_drop_rejects_empty_spec_fields() {
        let scratch = scratch_dir();
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        let package = scratch.path().join("release_demo.tar.gz");
        fs::write(&package, b"package").expect("write package");
        let base = OctopusDrop {
            deploy_name: "octopus_demo",
            project: "octopus_demo",
            channel: "Default",
            version: "1.0.0",
            deploy_to: &[],
            space: "",
            server: "https://octopus.example.invalid",
        };
        let empties = [
            (
                "deploy_name",
                OctopusDrop {
                    deploy_name: "",
                    ..base
                },
            ),
            (
                "project",
                OctopusDrop {
                    project: "",
                    ..base
                },
            ),
            (
                "channel",
                OctopusDrop {
                    channel: "",
                    ..base
                },
            ),
            (
                "version",
                OctopusDrop {
                    version: "",
                    ..base
                },
            ),
        ];
        for (field, spec) in empties {
            let error = octopus_build_drop(&package, &outdir, &spec).expect_err("empty spec field");
            assert_eq!(
                error.kind(),
                io::ErrorKind::InvalidInput,
                "{field}: {error}"
            );
        }
    }

    #[test]
    fn octopus_drop_writes_manifest() {
        let scratch = scratch_dir();
        let package = scratch.path().join("release_demo.tar.gz");
        fs::write(&package, b"package-bytes-v1").expect("write package");
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        let spec = OctopusDrop {
            deploy_name: "octopus_demo",
            project: "octopus_demo",
            channel: "Default",
            version: "0.0.0",
            deploy_to: &["Production".to_owned()],
            space: "",
            server: "https://octopus.example.invalid",
        };
        let drop_dir = octopus_build_drop(&package, &outdir, &spec).expect("drop");
        assert!(drop_dir.join("release_demo.tar.gz").is_file());
        let manifest = fs::read_to_string(drop_dir.join("would-run.txt")).expect("manifest");
        let lines: Vec<&str> = manifest.lines().collect();
        assert_eq!(
            lines[1..5],
            [
                "space: (default space)",
                "POST https://octopus.example.invalid/api/{spaceId}/packages/raw?overwriteMode=FailIfExists file=release_demo.tar.gz",
                r#"POST https://octopus.example.invalid/api/{spaceId}/releases/create/v1 {"channelName":"Default","projectName":"octopus_demo","releaseVersion":"0.0.0","spaceId":"{spaceId}","spaceIdOrName":"{spaceId}"}"#,
                r#"POST https://octopus.example.invalid/api/{spaceId}/deployments/create/untenanted/v1 {"environmentNames":["Production"],"projectName":"octopus_demo","releaseVersion":"0.0.0","spaceId":"{spaceId}","spaceIdOrName":"{spaceId}"}"#,
            ]
        );
        assert!(lines[5].starts_with("package-sha256: "), "{manifest}");
        assert!(!manifest.to_lowercase().contains("key"), "{manifest}");
    }

    #[test]
    fn octopus_plan_skips_the_deploy_call_without_environments() {
        let spec = OctopusDrop {
            deploy_name: "demo",
            project: "demo",
            channel: "Beta",
            version: "1.0.0",
            deploy_to: &[],
            space: "Team A",
            server: "https://o.invalid/octopus/",
        };
        assert_eq!(
            octopus_plan(&spec, "demo.1.0.0.tar.gz"),
            [
                "space: Team A",
                "POST https://o.invalid/octopus/api/{spaceId}/packages/raw?overwriteMode=FailIfExists file=demo.1.0.0.tar.gz",
                r#"POST https://o.invalid/octopus/api/{spaceId}/releases/create/v1 {"channelName":"Beta","projectName":"demo","releaseVersion":"1.0.0","spaceId":"{spaceId}","spaceIdOrName":"{spaceId}"}"#,
            ]
        );
    }

    fn fake_spec<'src>(
        server: &'src str,
        envs: &'src [String],
        space: &'src str,
    ) -> OctopusDrop<'src> {
        OctopusDrop {
            deploy_name: "p",
            project: "p",
            channel: "Default",
            version: "1.0.0",
            deploy_to: envs,
            space,
            server,
        }
    }

    fn fake_package(dir: &Path) -> PathBuf {
        let package = dir.join("p.1.0.0.tar.gz");
        fs::write(&package, b"octopus-package-bytes").expect("package");
        package
    }

    fn publish(
        fake: &FakeOctopus,
        package: &Path,
        envs: &[String],
        space: &str,
    ) -> Result<(), OctopusError> {
        octopus_live_publish(
            &http::test_client(),
            package,
            &fake_spec(&fake.origin, envs, space),
            FAKE_KEY,
        )
    }

    #[test]
    fn a_live_run_reaches_the_server_only_when_every_gate_passes() {
        let scratch = scratch_dir();
        drop(fake_package(scratch.path()));
        let server = HangupServer::start();
        let url = format!("https://{}", server.host);
        let runfiles = dx_testing::path_text(scratch.path());
        let argv = [
            "prog".to_owned(),
            dx_testing::path_text(&scratch.path().join("out")),
        ];
        let launch = |version: &str, url_default: &str, vars: &[(&str, &str)]| {
            let env: Env = [
                ("DX_DEPLOY_LIVE", "1"),
                ("RUNFILES_DIR", &runfiles),
                ("OCTOPUS_URL", &url),
            ]
            .iter()
            .chain(vars)
            .copied()
            .collect();
            let spec = OctopusLaunch {
                package_rloc: "p.1.0.0.tar.gz",
                package: "p",
                deploy_name: "p",
                project: "p",
                channel: "Default",
                version,
                deploy_to: &[],
                space_default: "",
                url_default,
            };
            octopus_main(&env, &spec, &argv)
        };
        let approval = ("OCTOPUS_PUBLISH_APPROVED", "1");
        let approved = [approval, ("OCTOPUS_API_TOKEN", FAKE_KEY)];
        for (name, version, vars) in [
            ("no approval", "1.0.0", &approved[1..]),
            ("no token", "1.0.0", &approved[..1]),
            ("other version", "2.0.0", &approved),
        ] {
            assert_eq!(launch(version, "", vars), 1, "{name}");
            assert!(!server.reached(), "{name}");
        }
        assert_eq!(launch("1.0.0", "https://default.invalid", &approved), 1);
        assert!(server.reached());
    }

    #[test]
    fn live_publish_uploads_then_creates_and_deploys_the_release() {
        let fake = FakeOctopus::start(&[
            ("GET /api/spaces/all", 200, FAKE_SPACES),
            (
                "POST /api/Spaces-2/packages/raw?overwriteMode=FailIfExists",
                201,
                "{}",
            ),
            (
                "POST /api/Spaces-2/releases/create/v1",
                200,
                r#"{"ReleaseId":"Releases-1"}"#,
            ),
            (
                "POST /api/Spaces-2/deployments/create/untenanted/v1",
                200,
                "{}",
            ),
        ]);
        let scratch = scratch_dir();
        let package = fake_package(scratch.path());
        let envs = ["Production".to_owned(), "Staging".to_owned()];
        publish(&fake, &package, &envs, "team a").expect("publish");
        assert_eq!(
            fake.lines(),
            [
                "GET /api/spaces/all HTTP/1.1",
                "POST /api/Spaces-2/packages/raw?overwriteMode=FailIfExists HTTP/1.1",
                "POST /api/Spaces-2/releases/create/v1 HTTP/1.1",
                "POST /api/Spaces-2/deployments/create/untenanted/v1 HTTP/1.1",
            ]
        );
        let seen = fake.seen.lock().expect("seen");
        for request in seen.iter() {
            assert_eq!(request.header("x-octopus-apikey"), Some(FAKE_KEY));
            assert!(!request.line.contains(FAKE_KEY));
        }
        let upload = &seen[1];
        assert!(
            upload
                .header("content-type")
                .is_some_and(|value| value.starts_with("multipart/form-data; boundary="))
        );
        let upload_text = String::from_utf8_lossy(&upload.body);
        assert!(upload_text.contains("name=\"file\"; filename=\"p.1.0.0.tar.gz\"\r\n"));
        assert!(upload_text.contains("octopus-package-bytes"));
        let spec = fake_spec(&fake.origin, &envs, "team a");
        let json = |request: &SeenRequest| -> Value {
            serde_json::from_slice(&request.body).expect("json body")
        };
        assert_eq!(seen[2].header("content-type"), Some("application/json"));
        assert_eq!(json(&seen[2]), octopus_release_body(&spec, "Spaces-2"));
        assert_eq!(Some(json(&seen[3])), octopus_deploy_body(&spec, "Spaces-2"));
        assert_eq!(
            json(&seen[3])["environmentNames"],
            json!(["Production", "Staging"])
        );
    }

    #[test]
    fn live_publish_uses_the_default_space_and_skips_deploy_without_environments() {
        let fake = FakeOctopus::start(&[
            ("GET /api/spaces/all", 200, FAKE_SPACES),
            (
                "POST /api/Spaces-1/packages/raw?overwriteMode=FailIfExists",
                201,
                "{}",
            ),
            ("POST /api/Spaces-1/releases/create/v1", 200, "{}"),
        ]);
        let scratch = scratch_dir();
        publish(&fake, &fake_package(scratch.path()), &[], "").expect("publish");
        assert_eq!(fake.lines().len(), 3);
        let by_id = FakeOctopus::start(&[
            ("GET /api/spaces/all", 200, FAKE_SPACES),
            (
                "POST /api/Spaces-2/packages/raw?overwriteMode=FailIfExists",
                201,
                "{}",
            ),
            ("POST /api/Spaces-2/releases/create/v1", 200, "{}"),
        ]);
        publish(&by_id, &fake_package(scratch.path()), &[], "Spaces-2").expect("by id");
        assert_eq!(by_id.lines().len(), 3);
    }

    #[test]
    fn live_publish_stops_after_a_failed_push_and_names_fail_if_exists() {
        let fake = FakeOctopus::start(&[
            ("GET /api/spaces/all", 200, FAKE_SPACES),
            (
                "POST /api/Spaces-1/packages/raw?overwriteMode=FailIfExists",
                400,
                r#"{"ErrorMessage":"Bad request","Errors":["A package with the same ID and version already exists API-FAKEOCTOPUSKEY"]}"#,
            ),
        ]);
        let scratch = scratch_dir();
        let envs = ["Production".to_owned()];
        let error = publish(&fake, &fake_package(scratch.path()), &envs, "").expect_err("push");
        assert_eq!(fake.lines().len(), 2);
        assert_eq!(error.step(), OctopusStep::Push);
        let text = error.to_string();
        assert!(
            text.ends_with("failed with HTTP 400: Bad request: A package with the same ID and version already exists [redacted]"),
            "{text}"
        );
        assert!(
            text.starts_with("octopus_deploy: package upload at "),
            "{text}"
        );
        let spec = fake_spec(&fake.origin, &envs, "");
        let hint = octopus_rerun_hint(error.step(), "p.1.0.0.tar.gz", &spec).expect("hint");
        assert!(hint.contains("p.1.0.0.tar.gz (p 1.0.0)"), "{hint}");
        assert!(hint.contains("publish a new version"), "{hint}");
        assert!(hint.contains("FailIfExists"), "{hint}");
    }

    #[test]
    fn live_publish_surfaces_release_and_deploy_failures() {
        let scratch = scratch_dir();
        let envs = ["Production".to_owned()];
        let release = FakeOctopus::start(&[
            ("GET /api/spaces/all", 200, FAKE_SPACES),
            (
                "POST /api/Spaces-1/packages/raw?overwriteMode=FailIfExists",
                201,
                "{}",
            ),
            (
                "POST /api/Spaces-1/releases/create/v1",
                500,
                "server exploded\n",
            ),
        ]);
        let error =
            publish(&release, &fake_package(scratch.path()), &envs, "").expect_err("release");
        assert_eq!(release.lines().len(), 3);
        assert_eq!(error.step(), OctopusStep::Release);
        assert!(
            error
                .to_string()
                .ends_with("failed with HTTP 500: server exploded"),
            "{error}"
        );
        let spec = fake_spec(&release.origin, &envs, "");
        let hint = octopus_rerun_hint(OctopusStep::Release, "p.1.0.0.tar.gz", &spec).expect("hint");
        assert!(hint.contains("already pushed"), "{hint}");
        let deploy = FakeOctopus::start(&[
            ("GET /api/spaces/all", 200, FAKE_SPACES),
            (
                "POST /api/Spaces-1/packages/raw?overwriteMode=FailIfExists",
                201,
                "{}",
            ),
            ("POST /api/Spaces-1/releases/create/v1", 200, "{}"),
            (
                "POST /api/Spaces-1/deployments/create/untenanted/v1",
                400,
                r#"{"ErrorMessage":"Environment not found"}"#,
            ),
        ]);
        let error_4 =
            publish(&deploy, &fake_package(scratch.path()), &envs, "").expect_err("deploy");
        assert_eq!(deploy.lines().len(), 4);
        assert_eq!(error_4.step(), OctopusStep::Deploy);
        assert!(
            error_4
                .to_string()
                .ends_with("HTTP 400: Environment not found"),
            "{error_4}"
        );
        let hint_checked =
            octopus_rerun_hint(OctopusStep::Deploy, "p.1.0.0.tar.gz", &spec).expect("hint");
        assert!(
            hint_checked.contains("release p 1.0.0 is already created"),
            "{hint_checked}"
        );
    }

    #[test]
    fn live_publish_reports_space_lookup_failures() {
        let scratch = scratch_dir();
        let package = fake_package(scratch.path());
        let rejected = FakeOctopus::start(&[("GET /api/spaces/all", 401, "{}")]);
        let error = publish(&rejected, &package, &[], "").expect_err("401");
        assert_eq!(
            error.to_string(),
            "octopus_deploy: space lookup: Octopus rejected OCTOPUS_API_TOKEN (HTTP 401)"
        );
        assert_eq!(
            octopus_rerun_hint(error.step(), "p", &fake_spec("", &[], "")),
            None
        );
        let missing = FakeOctopus::start(&[("GET /api/spaces/all", 200, FAKE_SPACES)]);
        let error_3 = publish(&missing, &package, &[], "Nope").expect_err("missing");
        assert_eq!(
            error_3.to_string(),
            "octopus_deploy: no Octopus space has the name or id 'Nope'"
        );
        assert_eq!(missing.lines().len(), 1);
        let no_default = FakeOctopus::start(&[(
            "GET /api/spaces/all",
            200,
            r#"[{"Id":"Spaces-2","Name":"Team A","IsDefault":false}]"#,
        )]);
        let error_2 = publish(&no_default, &package, &[], "").expect_err("no default");
        assert!(matches!(error_2, OctopusError::NoDefaultSpace), "{error_2}");
        let garbled = FakeOctopus::start(&[("GET /api/spaces/all", 200, "<html>")]);
        let error_inner = publish(&garbled, &package, &[], "").expect_err("garbled");
        assert!(
            matches!(error_inner, OctopusError::BadSpaces { .. }),
            "{error_inner}"
        );
        let redirect = FakeOctopus::start(&[("GET /api/spaces/all", 302, "")]);
        let error_next = publish(&redirect, &package, &[], "").expect_err("redirect");
        assert!(
            matches!(error_next, OctopusError::Status { status: 302, .. }),
            "{error_next}"
        );
    }

    #[test]
    fn empty_environment_overrides_keep_the_build_defaults() {
        assert_eq!(env_override(String::new(), "Ops"), "Ops");
        assert_eq!(env_override("Spaces-2".to_owned(), "Ops"), "Spaces-2");
        assert_eq!(env_override(String::new(), ""), "");
    }

    #[test]
    fn api_urls_join_the_server_and_escape_the_space_id() {
        assert_eq!(
            octopus_api_url("https://o.example/octopus/", "spaces/all"),
            "https://o.example/octopus/api/spaces/all"
        );
        assert_eq!(
            octopus_space_url(
                "https://o.example",
                &query_escape("Spaces 1/x"),
                RELEASE_ROUTE
            ),
            "https://o.example/api/Spaces%201%2Fx/releases/create/v1"
        );
    }
}
