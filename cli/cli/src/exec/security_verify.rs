#[cfg(test)]
#[path = "security_verify_tests.rs"]
mod tests;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use dx_error::DxError;
use dx_exec_core::common::{
    CODE_AUDIT_FAILED, CODE_INVALID_ARGUMENTS, Env, check_stdout_write, emit_built, emit_event,
    report_dx_error,
};
use dx_exec_core::notice_codes::CODE_SECURITY_VERIFIED;
use dx_exec_reports::pinned_tool::{PinnedTool, PinnedToolError, QueryBazel, resolve_pinned};
use dx_output::{FinishedCounts, NoticeEvent, OutputMode, command_finished, notice_event};
use dx_plan::args::Invocation;
use serde_json::Value;
use std::fs;
use std::io::ErrorKind;
use std::io::Write;
use std::path::{Path, PathBuf};

pub(crate) const COSIGN_VAR: &str = "DX_COSIGN_BIN";
pub(crate) const COSIGN_LABEL: &str = dx_families::COSIGN;
pub(crate) const ISSUER: &str = "https://token.actions.githubusercontent.com";
pub(crate) const PROVENANCE_TYPE: &str = "https://slsa.dev/provenance/v1";
pub(crate) const BUNDLE_SUFFIX: &str = ".sigstore.json";
const SAN_OID: [u8; 5] = [0x06, 0x03, 0x55, 0x1d, 0x11];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BundleKind {
    Attestation,
    Message,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BundleInfo {
    pub kind: BundleKind,
    pub signer: Option<String>,
}

pub(crate) fn check_repo(repo: &str) -> Result<(&str, &str), DxError> {
    let valid = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    };
    match repo.split_once('/') {
        Some((owner, name)) if valid(owner) && valid(name) => Ok((owner, name)),
        _ => Err(DxError::usage(format!(
            "--repo wants <owner/name>, got {repo:?}"
        ))),
    }
}

pub(crate) fn identity_regexp(owner: &str, name: &str) -> String {
    let escape = |part: &str| part.replace('.', "\\.");
    format!("^https://github\\.com/{}/{}/", escape(owner), escape(name))
}

pub(crate) fn cosign_argv(
    cosign: &Path,
    kind: BundleKind,
    bundle: &Path,
    regexp: &str,
    file: &Path,
) -> Vec<String> {
    let mut argv = vec![cosign.to_string_lossy().into_owned()];
    match kind {
        BundleKind::Message => argv.push("verify-blob".to_owned()),
        BundleKind::Attestation => argv.extend([
            "verify-blob-attestation".to_owned(),
            "--type".to_owned(),
            PROVENANCE_TYPE.to_owned(),
        ]),
    }
    argv.extend([
        "--bundle".to_owned(),
        bundle.to_string_lossy().into_owned(),
        "--certificate-identity-regexp".to_owned(),
        regexp.to_owned(),
        "--certificate-oidc-issuer".to_owned(),
        ISSUER.to_owned(),
        file.to_string_lossy().into_owned(),
    ]);
    argv
}

pub(crate) fn gh_argv(kind: BundleKind, bundle: &Path, repo: &str, file: &Path) -> Vec<String> {
    let mut argv = vec![
        "gh".to_owned(),
        "attestation".to_owned(),
        "verify".to_owned(),
        file.to_string_lossy().into_owned(),
        "--repo".to_owned(),
        repo.to_owned(),
        "--cert-oidc-issuer".to_owned(),
        ISSUER.to_owned(),
    ];
    if kind == BundleKind::Attestation {
        argv.extend(["--bundle".to_owned(), bundle.to_string_lossy().into_owned()]);
    }
    argv
}

pub(crate) fn read_bundle(text: &str) -> Result<BundleInfo, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| format!("not JSON: {error}"))?;
    let kind = if value.get("dsseEnvelope").is_some() {
        BundleKind::Attestation
    } else if value.pointer("/messageSignature").is_some() || value.get("base64Signature").is_some()
    {
        BundleKind::Message
    } else {
        return Err("neither a messageSignature nor a dsseEnvelope".to_owned());
    };
    Ok(BundleInfo {
        kind,
        signer: certificate_der(&value).and_then(|der| san_identity(&der)),
    })
}

fn certificate_der(value: &Value) -> Option<Vec<u8>> {
    let engine = STANDARD;
    let raw = value
        .pointer("/verificationMaterial/certificate/rawBytes")
        .or_else(|| {
            value.pointer("/verificationMaterial/x509CertificateChain/certificates/0/rawBytes")
        })
        .and_then(Value::as_str);
    if let Some(encoded) = raw {
        return engine.decode(encoded).ok();
    }
    let pem = engine.decode(value.get("cert")?.as_str()?).ok()?;
    let pem_text = String::from_utf8(pem).ok()?;
    let body: String = pem_text
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    engine.decode(body.trim()).ok()
}

fn der_element(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = bytes.split_first()?;
    let (&first, rest_5) = rest.split_first()?;
    let (len, rest_4) = if first < 0x80 {
        (usize::from(first), rest_5)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 {
            return None;
        }
        let (len_bytes, rest_3) = rest_5.split_at_checked(count)?;
        let len = len_bytes
            .iter()
            .fold(0usize, |len, &byte| (len << 8i32) | usize::from(byte));
        (len, rest_3)
    };
    let (contents, rest_2) = rest_4.split_at_checked(len)?;
    Some((tag, contents, rest_2))
}

pub(crate) fn san_identity(der: &[u8]) -> Option<String> {
    let at = der
        .windows(SAN_OID.len())
        .position(|window| window == SAN_OID)?;
    let (mut tag, mut contents, after) = der_element(der.get(at.saturating_add(SAN_OID.len())..)?)?;
    if tag == 0x01 {
        (tag, contents, _) = der_element(after)?;
    }
    if tag != 0x04 {
        return None;
    }
    let (names_tag, mut names, _) = der_element(contents)?;
    if names_tag != 0x30 {
        return None;
    }
    while let Some((name_tag, value, next)) = der_element(names) {
        if matches!(name_tag, 0x86 | 0x81) {
            return String::from_utf8(value.to_vec()).ok();
        }
        names = next;
    }
    None
}

fn absolute(path: &str) -> PathBuf {
    let path_2 = Path::new(path);
    if path_2.is_absolute() {
        return path_2.to_path_buf();
    }
    dx_process::current_directory().map_or_else(|_| path_2.to_path_buf(), |cwd| cwd.join(path_2))
}

fn emit_lines(output: OutputMode, out: &mut dyn Write, lines: &[String]) -> i32 {
    if output == OutputMode::Json {
        for line in lines {
            let notice = notice_event(&NoticeEvent {
                related_command: Some("security".to_owned()),
                ..NoticeEvent::info(CODE_SECURITY_VERIFIED, line.clone())
            });
            if let Err(exit) = emit_built(out, notice) {
                return exit;
            }
        }
        return match emit_event(out, &command_finished(0, &FinishedCounts::default())) {
            Ok(()) => 0,
            Err(exit) => exit,
        };
    }
    for line in lines {
        if let Err(exit) = check_stdout_write(writeln!(out, "{line}")) {
            return exit;
        }
    }
    0
}

fn read_bundle_file(bundle: &Path) -> Result<BundleInfo, String> {
    fs::read_to_string(bundle)
        .map_err(|error| error.to_string())
        .and_then(|text| read_bundle(&text))
        .map_err(|detail| format!("{}: not a Sigstore bundle ({detail})", bundle.display()))
}

fn resolve_cosign(
    runner: &dyn dx_process::Runner,
    bazel: &QueryBazel<'_>,
    offline: bool,
) -> Result<PathBuf, String> {
    let tool = PinnedTool {
        var: COSIGN_VAR,
        label: COSIGN_LABEL,
    };
    resolve_pinned(runner, bazel, &tool, offline).map_err(|error| match error {
        PinnedToolError::Invalid => {
            format!("{COSIGN_VAR} must be an absolute path to the pinned {COSIGN_LABEL}")
        }
        PinnedToolError::Unresolved { detail } => {
            format!("could not resolve {COSIGN_LABEL} through Bazel ({detail})")
        }
    })
}

fn run_cosign(
    runner: &dyn dx_process::Runner,
    argv: &[String],
    cwd: &Path,
    file: &Path,
    bundle: &Path,
    regexp: &str,
) -> Result<(), String> {
    match runner.run(argv, cwd, &[]) {
        Ok(status) if status.code == Some(0i32) => Ok(()),
        Ok(_) => Err(format!(
            "{}: cosign rejected the bundle {} for a signer matching {regexp}",
            file.display(),
            bundle.display()
        )),
        Err(error) => Err(format!("could not run cosign: {error}")),
    }
}

fn run_gh(
    runner: &dyn dx_process::Runner,
    argv: &[String],
    cwd: &Path,
    file: &Path,
    repo: &str,
) -> Result<(), String> {
    match runner.run(argv, cwd, &[]) {
        Ok(status) if status.code == Some(0i32) => Ok(()),
        Ok(_) => Err(format!(
            "{}: gh attestation verify failed for {repo}",
            file.display()
        )),
        Err(error) if error.kind() == ErrorKind::NotFound => Err(format!(
            "{}: gh not found on PATH; install the GitHub CLI so `gh attestation verify` can check the asset against {repo}",
            file.display()
        )),
        Err(error) => Err(format!("could not run gh: {error}")),
    }
}

pub(crate) fn execute_verify(invocation: &Invocation, env: Env<'_>) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        out,
        err,
        temp_dir: _temp_dir,
        tree: _tree,
        pid: _pid,
        nonce: _nonce,
        ci: _ci,
        audit_today: _audit_today,
        actions: _actions,
        proc_root: _proc_root,
        edit_commit_json: _edit_commit_json,
    } = env;
    let output = invocation.output;
    let usage = |stdout: &mut dyn Write, stderr: &mut dyn Write, error: &DxError| {
        report_dx_error(output, stdout, stderr, CODE_INVALID_ARGUMENTS, error)
    };
    let failed = |stdout: &mut dyn Write, stderr: &mut dyn Write, message: String| {
        report_dx_error(
            output,
            stdout,
            stderr,
            CODE_AUDIT_FAILED,
            &DxError::failure(message),
        )
    };
    let (Some(file), Some(repo)) = (invocation.verify.as_deref(), invocation.repo.as_deref())
    else {
        return usage(
            out,
            err,
            &DxError::usage("--verify needs --repo <owner/name>"),
        );
    };
    let (owner, name) = match check_repo(repo) {
        Ok(parts) => parts,
        Err(error) => return usage(out, err, &error),
    };
    let file_2 = absolute(file);
    let bundle = invocation.bundle.as_deref().map_or_else(
        || PathBuf::from(format!("{}{BUNDLE_SUFFIX}", file_2.display())),
        absolute,
    );
    if !file_2.is_file() {
        return failed(out, err, format!("{}: no such file", file_2.display()));
    }
    let info = match read_bundle_file(&bundle) {
        Ok(info) => info,
        Err(message) => return failed(out, err, message),
    };
    let bazel = QueryBazel {
        query_runner,
        workspace,
        startup: &invocation.bazel_startup_options,
    };
    let cosign = match resolve_cosign(runner, &bazel, invocation.offline) {
        Ok(path) => path,
        Err(message) => return failed(out, err, message),
    };
    let regexp = identity_regexp(owner, name);
    let cwd = file_2.parent().unwrap_or(workspace);
    let cosign_args = cosign_argv(&cosign, info.kind, &bundle, &regexp, &file_2);
    if let Err(message) = run_cosign(runner, &cosign_args, cwd, &file_2, &bundle, &regexp) {
        return failed(out, err, message);
    }
    let signer = info.signer.unwrap_or(regexp);
    let mut lines = vec![format!(
        "{}: cosign verified, signer {signer} (issuer {ISSUER})",
        file_2.display()
    )];
    let gh_args = gh_argv(info.kind, &bundle, repo, &file_2);
    if let Err(message) = run_gh(runner, &gh_args, cwd, &file_2, repo) {
        return failed(out, err, message);
    }
    lines.push(format!(
        "{}: gh attestation verified for {repo}",
        file_2.display()
    ));
    emit_lines(output, out, &lines)
}
