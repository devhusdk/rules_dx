use crate::Env;
use crate::http;
use crate::run::{OwnerGate, Refusal};
use crate::tar_archive;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};
use dx_archive::ZipWriter;
use dx_archive_testing::RawTar;
use dx_test_scratch::TempDir;
use dx_testing::CommandExt as _;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::net::TcpListener;
use std::net::TcpStream;
use std::path::Path;
use std::process;
use std::sync::Mutex;
use std::thread;

pub(crate) use dx_testing::stub_tool;

pub(crate) const FAKE_TOKEN: &str = "fake-bearer-token";

type FakeReply = (u16, Vec<(String, String)>, Vec<u8>);
pub(crate) type RawRequest = (String, Vec<(String, String)>, Vec<u8>);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FakeChallenge {
    Basic,
    Bearer,
    BearerOtherHost,
    #[default]
    None,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FakeDigestHeader {
    #[default]
    Correct,
    Missing,
    Wrong,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FakeLocation {
    Absolute,
    OtherHost,
    #[default]
    Relative,
    RelativeQuery,
}

pub(crate) struct FakeConfig {
    pub challenge: FakeChallenge,
    pub digest_header: FakeDigestHeader,
    pub existing: Vec<String>,
    pub fail: Vec<(String, String, u16)>,
    pub location: FakeLocation,
    pub secret: String,
    pub user: String,
}

impl Default for FakeConfig {
    fn default() -> Self {
        Self {
            challenge: FakeChallenge::None,
            digest_header: FakeDigestHeader::Correct,
            existing: Vec::new(),
            fail: Vec::new(),
            location: FakeLocation::Relative,
            secret: "s3cret-token-value".to_owned(),
            user: "me".to_owned(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct FakeRequest {
    pub authorization: Option<String>,
    pub body_digest: String,
    pub content_length: Option<String>,
    pub content_type: Option<String>,
    pub host: String,
    pub method: String,
    pub path: String,
    pub transfer_encoding: Option<String>,
}

pub(crate) struct FakeState {
    blobs: Vec<String>,
    config: FakeConfig,
    content: HashMap<String, (Vec<u8>, Option<String>)>,
    origin: String,
    other_origin: String,
    pending: HashMap<String, Vec<u8>>,
    requests: Vec<FakeRequest>,
    tags: HashMap<String, String>,
    uploads: usize,
}

pub(crate) struct FakeRegistry {
    pub(crate) origin: String,
    pub(crate) other_origin: String,
    pub(crate) state: Arc<Mutex<FakeState>>,
}

impl FakeRegistry {
    pub(crate) fn requests(&self) -> Vec<FakeRequest> {
        self.state.lock().expect("state").requests.clone()
    }

    pub(crate) fn start(config: FakeConfig) -> Self {
        let main = TcpListener::bind("127.0.0.1:0").expect("bind");
        let other = TcpListener::bind("127.0.0.1:0").expect("bind other");
        let origin = format!("http://{}", main.local_addr().expect("addr"));
        let other_origin = format!("http://{}", other.local_addr().expect("addr"));
        let shared = Arc::new(Mutex::new(FakeState {
            blobs: config.existing.clone(),
            config,
            content: HashMap::new(),
            origin: origin.clone(),
            other_origin: other_origin.clone(),
            pending: HashMap::new(),
            requests: Vec::new(),
            tags: HashMap::new(),
            uploads: 0,
        }));
        for listener in [main, other] {
            let for_listener = Arc::clone(&shared);
            drop(thread::spawn(move || {
                for incoming in listener.incoming() {
                    let Ok(stream) = incoming else { return };
                    let for_connection = Arc::clone(&for_listener);
                    drop(thread::spawn(move || {
                        fake_serve(stream, &for_connection);
                    }));
                }
            }));
        }
        Self {
            origin,
            other_origin,
            state: shared,
        }
    }
}

struct FakeCall<'call> {
    authorization: Option<String>,
    body: &'call [u8],
    body_digest: &'call str,
    content_type: Option<String>,
    method: &'call str,
    path: &'call str,
}

pub(crate) fn raw_tar_gz(name: &str, body: &[u8]) -> Vec<u8> {
    let mut tar = RawTar::new();
    tar.add_file(name, body).expect("append");
    dx_archive::gzip(&tar.finish().expect("tar")).expect("gz")
}

pub(crate) fn closed_origin() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    drop(listener);
    origin
}

pub(crate) fn static_registry(files: impl FnOnce(&str) -> Vec<(String, Vec<u8>)>) -> String {
    use std::io::{Read as _, Write as _};
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let origin = format!("http://{}", listener.local_addr().expect("addr"));
    let served = files(&origin);
    drop(thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(mut stream) = incoming else { return };
            let mut seen = Vec::new();
            let mut buf = [0u8; 4096];
            while !seen.windows(4).any(|window| window == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => seen.extend_from_slice(&buf[..n]),
                }
            }
            let head = String::from_utf8_lossy(&seen).into_owned();
            let path = head.split(' ').nth(1).unwrap_or("").to_owned();
            let (status, body) = match served.iter().find(|entry| entry.0 == path) {
                Some(entry) => ("200 OK", entry.1.clone()),
                None => ("404 Not Found", b"not found".to_vec()),
            };
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            drop(stream.write_all(reply.as_bytes()));
            drop(stream.write_all(&body));
        }
    }));
    origin
}

pub(crate) fn scratch_dir() -> TempDir {
    dx_test_scratch::tempdir("dx-deploy-rules-")
}

pub(crate) fn fake_env(vars: &[(&str, Option<&str>)]) -> Env {
    vars.iter()
        .filter_map(|pair| pair.1.map(|value| (pair.0, value)))
        .collect()
}

pub(crate) fn assert_needs_approval(
    test: &str,
    gate: &OwnerGate,
    runfiles: &Path,
    launch: impl FnOnce(&Env) -> i32,
) {
    let refusal = Refusal::NoApproval {
        action: gate.action,
        approved: gate.approved,
        tool: gate.tool,
    };
    assert_live_refusal(test, gate, "0", &refusal, runfiles, launch);
}

pub(crate) fn assert_refuses_placeholder(
    test: &str,
    gate: &OwnerGate,
    version: &str,
    runfiles: &Path,
    launch: impl FnOnce(&Env) -> i32,
) {
    let refusal = Refusal::Placeholder {
        tool: gate.tool,
        version: version.to_owned(),
    };
    assert_live_refusal(test, gate, "1", &refusal, runfiles, launch);
}

fn assert_live_refusal(
    test: &str,
    gate: &OwnerGate,
    approval: &str,
    refusal: &Refusal,
    runfiles: &Path,
    launch: impl FnOnce(&Env) -> i32,
) {
    const CHILD: &str = "DX_DEPLOY_LIVE_REFUSAL_CHILD";
    if env::var_os(CHILD).is_some() {
        let runfiles_dir = dx_testing::path_text(runfiles);
        let vars: Env = gate
            .credentials
            .iter()
            .map(|key| (*key, "fake"))
            .chain([
                (gate.approved, approval),
                ("DX_DEPLOY_LIVE", "1"),
                ("RUNFILES_DIR", runfiles_dir.as_str()),
            ])
            .collect();
        assert_eq!(launch(&vars), 1i32);
        return;
    }
    let run = process::Command::new(env::current_exe().expect("test binary"))
        .args([test, "--exact", "--nocapture"])
        .env(CHILD, "1")
        .env("https_proxy", dx_testing::closed_port_url())
        .env_remove("no_proxy")
        .env_remove("NO_PROXY")
        .run_output()
        .expect("spawn child");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{stderr}");
    assert!(
        stderr.lines().any(|line| line == refusal.to_string()),
        "{stderr}"
    );
}

#[cfg(unix)]
pub(crate) fn launch_env(runfiles: &Path, bin: &Path, vars: &[(&str, &str)]) -> Env {
    let search_path = dx_testing::path_text(Path::new(&dx_testing::path_with_system_tools(bin)));
    let runfiles_dir = dx_testing::path_text(runfiles);
    vars.iter()
        .copied()
        .chain([
            ("PATH", search_path.as_str()),
            ("RUNFILES_DIR", runfiles_dir.as_str()),
        ])
        .collect()
}

#[cfg(unix)]
pub(crate) fn live_env(runfiles: &Path, bin: &Path, vars: &[(&str, &str)]) -> Env {
    launch_env(runfiles, bin, &[vars, &[("DX_DEPLOY_LIVE", "1")]].concat())
}

pub(crate) struct HangupServer {
    pub(crate) host: String,
    connected: Arc<AtomicBool>,
}

impl HangupServer {
    pub(crate) fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let host = listener.local_addr().expect("addr").to_string();
        let connected = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&connected);
        drop(thread::spawn(move || {
            for stream in listener.incoming() {
                seen.store(true, Ordering::SeqCst);
                drop(stream);
            }
        }));
        Self { host, connected }
    }

    pub(crate) fn reached(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }
}

#[cfg(unix)]
pub(crate) fn logging_script(path: &Path, body: &str) {
    dx_testing::executable_script(
        path,
        &format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$0.calls\"\n{body}\n"),
    );
}

#[cfg(unix)]
pub(crate) fn script_calls(path: &Path) -> Vec<String> {
    let mut log = path.as_os_str().to_owned();
    log.push(".calls");
    match fs::read_to_string(&log) {
        Ok(text) => text.lines().map(str::to_owned).collect(),
        Err(error) => {
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
            Vec::new()
        }
    }
}

#[cfg(unix)]
pub(crate) fn calls_once_approved(
    tool: &Path,
    runfiles: &Path,
    approved: &[(&str, &str)],
    launch: impl Fn(&Env) -> i32,
) -> Vec<String> {
    let bin = tool.parent().expect("tool dir");
    for missing in 0..approved.len() {
        let mut vars = approved.to_vec();
        let (name, _) = vars.remove(missing);
        let code = launch(&live_env(runfiles, bin, &vars));
        assert_eq!((code, script_calls(tool)), (1, vec![]), "without {name}");
    }
    assert_eq!(launch(&live_env(runfiles, bin, approved)), 0);
    script_calls(tool)
}

pub(crate) fn runfiles_env(vars: &[(&str, Option<&str>)]) -> Env {
    let process = Env::process();
    let runfiles = ["RUNFILES_DIR", "RUNFILES_MANIFEST_FILE", "TEST_SRCDIR"]
        .into_iter()
        .filter_map(|key| process.var(key).map(|value| (key, value)));
    vars.iter()
        .filter_map(|pair| pair.1.map(|value| (pair.0, value)))
        .chain(runfiles)
        .collect()
}

pub(crate) fn write_nupkg(path: &Path, entries: &[(&str, &str)]) {
    let mut writer = ZipWriter::new();
    for entry in entries {
        writer
            .add_file(entry.0, entry.1.as_bytes(), 0o644)
            .expect("add entry");
    }
    fs::write(path, writer.finish().expect("finish nupkg")).expect("write nupkg");
}

pub(crate) fn nuspec(id: &str, version: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><package xmlns=\"http://schemas.microsoft.com/packaging/2013/05/nuspec.xsd\"><metadata><id>{id}</id><version>{version}</version><authors>a</authors></metadata></package>"
    )
}

pub(crate) fn set_readonly(path: &Path, readonly: bool) {
    let mut permissions = fs::metadata(path).expect("metadata").permissions();
    permissions.set_readonly(readonly);
    fs::set_permissions(path, permissions).expect("set_permissions");
}

#[cfg(unix)]
pub(crate) fn set_mode(path: &Path, mode: u32) {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, Permissions::from_mode(mode)).expect("chmod");
}

#[cfg(unix)]
pub(crate) fn mode_bits(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    fs::metadata(path).expect("metadata").permissions().mode() & 0o777
}

pub(crate) fn oci_test_layer(gzip: bool) -> Vec<u8> {
    let tar =
        tar_archive([("hello", b"hello world\n".as_slice(), 0o644)].into_iter()).expect("tar");
    if gzip {
        dx_archive::gzip(&tar).expect("gzip")
    } else {
        tar
    }
}

fn fake_header(headers: &[(String, String)], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|header| header.0 == name)
        .map(|header| header.1.clone())
}

pub(crate) fn fake_read_request(stream: &mut TcpStream) -> Option<RawRequest> {
    use std::io::Read as _;
    let mut seen = Vec::new();
    let mut buf = [0u8; 8192];
    let end = loop {
        if let Some(end) = seen.windows(4).position(|window| window == b"\r\n\r\n") {
            break end;
        }
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        seen.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&seen[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let mut rest = seen[end.saturating_add(4)..].to_vec();
    let mut fill = |buffer: &mut Vec<u8>, want: usize| -> Option<()> {
        while buffer.len() < want {
            let n = stream.read(&mut buf).ok()?;
            if n == 0 {
                return None;
            }
            buffer.extend_from_slice(&buf[..n]);
        }
        Some(())
    };
    let body = if fake_header(&headers, "transfer-encoding").is_some() {
        let mut body = Vec::new();
        loop {
            let line_end = loop {
                if let Some(pos) = rest.windows(2).position(|window| window == b"\r\n") {
                    break pos;
                }
                let have = rest.len();
                fill(&mut rest, have.saturating_add(1))?;
            };
            let size = usize::from_str_radix(
                String::from_utf8_lossy(&rest[..line_end])
                    .split(';')
                    .next()?
                    .trim(),
                16,
            )
            .ok()?;
            let chunk_start = line_end.saturating_add(2);
            let chunk_end = chunk_start.saturating_add(size);
            let frame_end = chunk_end.saturating_add(2);
            fill(&mut rest, frame_end)?;
            body.extend_from_slice(&rest[chunk_start..chunk_end]);
            drop(rest.drain(..frame_end));
            if size == 0 {
                break body;
            }
        }
    } else {
        let length = fake_header(&headers, "content-length")
            .and_then(|text| text.parse().ok())
            .unwrap_or(0);
        fill(&mut rest, length)?;
        rest.truncate(length);
        rest
    };
    Some((request_line, headers, body))
}

fn fake_serve(mut stream: TcpStream, shared: &Mutex<FakeState>) {
    use std::io::Write as _;
    let Some((request_line, headers, body)) = fake_read_request(&mut stream) else {
        return;
    };
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or("").to_owned();
    let path = parts.next().unwrap_or("").to_owned();
    let body_digest = format!("sha256:{}", dx_digest::sha256_hex(&body));
    let mut guard = shared.lock().expect("state");
    guard.requests.push(FakeRequest {
        authorization: fake_header(&headers, "authorization"),
        body_digest: body_digest.clone(),
        content_length: fake_header(&headers, "content-length"),
        content_type: fake_header(&headers, "content-type"),
        host: fake_header(&headers, "host").unwrap_or_default(),
        method: method.clone(),
        path: path.clone(),
        transfer_encoding: fake_header(&headers, "transfer-encoding"),
    });
    let (status, extra, reply) = fake_route(
        &mut guard,
        &FakeCall {
            authorization: fake_header(&headers, "authorization"),
            body: &body,
            body_digest: &body_digest,
            content_type: fake_header(&headers, "content-type"),
            method: &method,
            path: &path,
        },
    );
    drop(guard);
    let mut text = format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.len()
    );
    for (key, value) in extra {
        text.push_str(&key);
        text.push_str(": ");
        text.push_str(&value);
        text.push_str("\r\n");
    }
    text.push_str("\r\n");
    let mut bytes = text.into_bytes();
    if method != "HEAD" {
        bytes.extend_from_slice(&reply);
    }
    drop(stream.write_all(&bytes));
}

fn fake_stored(state: &FakeState, digest: &str) -> FakeReply {
    let Some(entry) = state.content.get(digest) else {
        return (404, Vec::new(), Vec::new());
    };
    let mut headers = vec![("Docker-Content-Digest".to_owned(), digest.to_owned())];
    if let Some(media_type) = entry.1.as_ref() {
        headers.push(("Content-Type".to_owned(), media_type.clone()));
    }
    (200, headers, entry.0.clone())
}

fn fake_gate(state: &FakeState, call: &FakeCall<'_>) -> Option<FakeReply> {
    let method = call.method;
    let path = call.path;
    let authorization = &call.authorization;
    if let Some(rule) = state
        .config
        .fail
        .iter()
        .find(|rule| rule.0 == method && path.contains(rule.1.as_str()))
    {
        return Some((rule.2, Vec::new(), Vec::new()));
    }
    let basic = http::basic_auth(&state.config.user, &state.config.secret);
    if path.starts_with("/token") {
        if authorization.as_deref() != Some(basic.as_str()) {
            return Some((401, Vec::new(), Vec::new()));
        }
        return Some((
            200,
            Vec::new(),
            format!("{{\"token\":\"{FAKE_TOKEN}\"}}").into_bytes(),
        ));
    }
    let authorized = match state.config.challenge {
        FakeChallenge::None => true,
        FakeChallenge::Bearer | FakeChallenge::BearerOtherHost => {
            authorization.as_deref() == Some(&format!("Bearer {FAKE_TOKEN}"))
        }
        FakeChallenge::Basic => authorization.as_deref() == Some(basic.as_str()),
    };
    if !authorized && !path.starts_with("/upload/") {
        let bearer = |origin: &str| {
            format!(
                "Bearer realm=\"{origin}/token\",service=\"fake.registry\",scope=\"repository:x:pull\""
            )
        };
        let challenge = match state.config.challenge {
            FakeChallenge::Bearer => bearer(&state.origin),
            FakeChallenge::BearerOtherHost => bearer(&state.other_origin),
            FakeChallenge::None | FakeChallenge::Basic => "Basic realm=\"fake\"".to_owned(),
        };
        return Some((
            401,
            vec![("WWW-Authenticate".to_owned(), challenge)],
            Vec::new(),
        ));
    }
    if path == "/v2/" {
        return Some((200, Vec::new(), Vec::new()));
    }
    None
}

fn fake_upload(state: &mut FakeState, call: &FakeCall<'_>, rest: &str) -> Option<FakeReply> {
    let method = call.method;
    let path = call.path;
    let upload_on_other = path.starts_with("/upload/");
    let upload_id = rest
        .trim_start_matches("blobs/uploads/")
        .trim_start_matches("/upload/")
        .split('?')
        .next()
        .unwrap_or_default()
        .to_owned();
    if method == "POST" && rest.split('?').next() == Some("blobs/uploads/") {
        state.uploads = state.uploads.saturating_add(1);
        let id = format!("u{}", state.uploads);
        let location = match state.config.location {
            FakeLocation::Absolute => format!("{}/v2/demo/app/blobs/uploads/{id}", state.origin),
            FakeLocation::OtherHost => format!("{}/upload/{id}?sig=signed", state.other_origin),
            FakeLocation::Relative => format!("/v2/demo/app/blobs/uploads/{id}"),
            FakeLocation::RelativeQuery => format!("/v2/demo/app/blobs/uploads/{id}?_state=abc"),
        };
        return Some((202, vec![("Location".to_owned(), location)], Vec::new()));
    }
    if method == "PATCH" && rest.starts_with("blobs/uploads/") {
        let pending = state.pending.entry(upload_id).or_default();
        pending.extend_from_slice(call.body);
        let range = format!("0-{}", pending.len().saturating_sub(1));
        let location = path.split('?').next().unwrap_or(path).to_owned();
        return Some((
            202,
            vec![
                ("Location".to_owned(), location),
                ("Range".to_owned(), range),
            ],
            Vec::new(),
        ));
    }
    if method == "PUT" && (rest.starts_with("blobs/uploads/") || upload_on_other) {
        let want = path
            .split_once("digest=")
            .map(|pair| pair.1.replace("%3A", ":"))
            .map(|text| text.split('&').next().unwrap_or_default().to_owned())
            .unwrap_or_default();
        let mut blob = state.pending.remove(&upload_id).unwrap_or_default();
        blob.extend_from_slice(call.body);
        if want != format!("sha256:{}", dx_digest::sha256_hex(&blob)) {
            return Some((400, Vec::new(), Vec::new()));
        }
        drop(state.content.insert(want.clone(), (blob, None)));
        state.blobs.push(want);
        return Some((201, Vec::new(), Vec::new()));
    }
    None
}

fn fake_manifest_put(state: &mut FakeState, call: &FakeCall<'_>, reference: &str) -> FakeReply {
    let body_digest = call.body_digest;
    drop(state.content.insert(
        body_digest.to_owned(),
        (call.body.to_vec(), call.content_type.clone()),
    ));
    if !reference.starts_with("sha256:") {
        drop(
            state
                .tags
                .insert(reference.to_owned(), body_digest.to_owned()),
        );
    }
    let header = match state.config.digest_header {
        FakeDigestHeader::Correct => {
            vec![("Docker-Content-Digest".to_owned(), body_digest.to_owned())]
        }
        FakeDigestHeader::Missing => Vec::new(),
        FakeDigestHeader::Wrong => vec![(
            "Docker-Content-Digest".to_owned(),
            format!("sha256:{}", "0".repeat(64)),
        )],
    };
    (201, header, Vec::new())
}

fn fake_route(state: &mut FakeState, call: &FakeCall<'_>) -> FakeReply {
    if let Some(reply) = fake_gate(state, call) {
        return reply;
    }
    let method = call.method;
    let path = call.path;
    let upload_on_other = path.starts_with("/upload/");
    let Some(rest) = path
        .strip_prefix("/v2/demo/app/")
        .or_else(|| upload_on_other.then_some(path))
    else {
        return (404, Vec::new(), Vec::new());
    };
    if let Some(reference) = rest.strip_prefix("manifests/")
        && (method == "GET" || method == "HEAD")
    {
        let digest = state
            .tags
            .get(reference)
            .cloned()
            .unwrap_or_else(|| reference.to_owned());
        return fake_stored(state, &digest);
    }
    if let Some(digest) = rest.strip_prefix("blobs/")
        && state.content.contains_key(digest)
        && (method == "GET" || method == "HEAD")
    {
        return fake_stored(state, digest);
    }
    if method == "HEAD" {
        let digest = rest.trim_start_matches("blobs/");
        let status = if state.blobs.iter().any(|blob| blob == digest) {
            200
        } else {
            404
        };
        return (status, Vec::new(), Vec::new());
    }
    if let Some(reply) = fake_upload(state, call, rest) {
        return reply;
    }
    if let Some(reference) = rest.strip_prefix("manifests/")
        && method == "PUT"
    {
        return fake_manifest_put(state, call, reference);
    }
    (404, Vec::new(), Vec::new())
}
