//! Cosign signing of release assets and images.

use alloc::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::config;
use base64::engine::general_purpose;
use core::error;
use core::time::Duration;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use std::fs::OpenOptions;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::process::Command;

pub(crate) const GITHUB_OIDC_ISSUER: &str = "https://token.actions.githubusercontent.com";

const REUSABLE_WORKFLOW_REPOSITORY: &str = "devhusdk/rules_dx";

const SIGN_TIMEOUT: Duration = Duration::from_secs(300);

/// Failure while verifying the cosign pin or signing assets and images.
#[derive(Debug)]
#[non_exhaustive]
pub enum CosignError {
    /// The output directory could not be created.
    CreateDir(PathIoError),
    /// The cosign binary hash differs from the pin.
    Digest {
        /// Path of the cosign binary.
        path: String,
        /// Digest found on disk.
        actual: String,
        /// Digest the pin requires.
        want: String,
    },
    /// An invocation had no binary.
    EmptyArgv,
    /// The cosign binary could not be hashed.
    Hash {
        /// Path of the cosign binary.
        path: String,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// A cosign image step exited with an error.
    ImageStepFailed {
        /// Command line that failed.
        argv: String,
        /// Image reference the step targeted.
        reference: String,
        /// Captured standard error.
        stderr: String,
    },
    /// An asset path had no file name.
    NoFileName {
        /// Asset path.
        path: PathBuf,
    },
    /// Signing was required but no identity was available.
    NoIdentity,
    /// The cosign process could not be run.
    Run {
        /// Command line that failed to start.
        argv: String,
        /// Underlying process error.
        source: RunError,
    },
    /// Cosign failed to sign an asset.
    SignFailed {
        /// Command line that failed.
        argv: String,
        /// Asset being signed.
        asset: String,
    },
    /// Cosign rejected a freshly written bundle.
    VerifyFailed {
        /// Command line that failed.
        argv: String,
        /// Asset being verified.
        asset: String,
    },
    /// The cosign binary reports a different version than the pin.
    Version {
        /// Version the pin requires.
        want: String,
        /// Version the binary reported.
        got: String,
    },
    /// The Docker config file could not be written.
    WriteDockerConfig {
        /// Docker config path.
        path: PathBuf,
        /// Underlying I/O error.
        source: io::Error,
    },
}

impl fmt::Display for CosignError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NoIdentity => f.write_str(
                "sign = \"required\" needs a signing identity (COSIGN_KEY or ACTIONS_ID_TOKEN_REQUEST_URL); publishing nothing",
            ),
            Self::EmptyArgv => f.write_str("signing: invocation needs a binary"),
            Self::Run { ref argv, ref source } => {
                write!(f, "signing: cannot run '{argv}': {source}")
            }
            Self::Hash { ref path, ref source } => {
                write!(f, "signing: cannot hash cosign at {path}: {source}")
            }
            Self::Digest { ref path, ref actual, ref want } => write!(
                f,
                "signing: cosign at {path} has sha256 {actual}, want {want} (pinned per deploy/private/release/pins.json); refusing to sign"
            ),
            Self::Version { ref want, ref got } => write!(
                f,
                "signing: cosign GitVersion must be {want} (pinned per deploy/private/release/pins.json); got: {got}"
            ),
            Self::SignFailed { ref argv, ref asset } => {
                write!(f, "signing: '{argv}' failed for {asset}; publishing nothing")
            }
            Self::VerifyFailed { ref argv, ref asset } => write!(
                f,
                "signing: '{argv}' failed for {asset}; bundle rejected, publishing nothing"
            ),
            Self::ImageStepFailed {
                ref argv,
                ref reference,
                ref stderr,
            } => write!(f, "signing: '{argv}' failed for {reference}: {stderr}"),
            Self::NoFileName { ref path } => {
                write!(f, "signing: {} has no file name", path.display())
            }
            Self::CreateDir(ref source) => write!(f, "signing: {source}"),
            Self::WriteDockerConfig { ref path, ref source } => {
                write!(f, "signing: cannot write {}: {source}", path.display())
            }
        }
    }
}

impl error::Error for CosignError {
    #[inline]
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::Run { ref source, .. } => Some(source),
            Self::Hash { ref source, .. } | Self::WriteDockerConfig { ref source, .. } => {
                Some(source)
            }
            Self::CreateDir(ref source) => Some(source),
            Self::NoIdentity
            | Self::EmptyArgv
            | Self::Digest { .. }
            | Self::Version { .. }
            | Self::SignFailed { .. }
            | Self::VerifyFailed { .. }
            | Self::ImageStepFailed { .. }
            | Self::NoFileName { .. } => None,
        }
    }
}

/// Pinned cosign binary: path, version and sha256.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct CosignPin<'pin> {
    /// Path of the cosign binary.
    pub path: &'pin str,
    /// Digest the binary must have.
    pub sha256: &'pin str,
    /// Version the binary must report.
    pub version: &'pin str,
}

impl<'pin> CosignPin<'pin> {
    /// Builds a pin from its three parts.
    #[inline]
    #[must_use]
    pub const fn new(path: &'pin str, version: &'pin str, sha256: &'pin str) -> Self {
        Self {
            path,
            sha256,
            version,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SignMode {
    Auto,
    Off,
    Required,
}

impl SignMode {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "auto" => Some(Self::Auto),
            "off" => Some(Self::Off),
            "required" => Some(Self::Required),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SignIdentity {
    Key,
    Oidc { repository: String },
}

impl SignIdentity {
    #[must_use]
    pub(crate) fn describe(&self) -> String {
        match *self {
            Self::Oidc { ref repository } if repository.is_empty() => {
                format!("keyless OIDC (issuer {GITHUB_OIDC_ISSUER})")
            }
            Self::Oidc { ref repository } => {
                format!("keyless OIDC (issuer {GITHUB_OIDC_ISSUER}, repository {repository})")
            }
            Self::Key => "key from COSIGN_KEY".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ImageSigning {
    pub(crate) cosign_rloc: String,
    pub(crate) cosign_sha256: String,
    pub(crate) cosign_version: String,
    pub(crate) mode: String,
    pub(crate) sbom_rloc: String,
}

impl Default for ImageSigning {
    fn default() -> Self {
        Self {
            mode: "off".to_owned(),
            cosign_rloc: String::new(),
            cosign_version: String::new(),
            cosign_sha256: String::new(),
            sbom_rloc: String::new(),
        }
    }
}

pub(crate) fn detect_identity(env: &dyn Fn(&str) -> String) -> Option<SignIdentity> {
    if !env("COSIGN_KEY").is_empty() {
        return Some(SignIdentity::Key);
    }
    if !env("ACTIONS_ID_TOKEN_REQUEST_URL").is_empty() {
        return Some(SignIdentity::Oidc {
            repository: env("GITHUB_REPOSITORY"),
        });
    }
    None
}

pub(crate) fn plan_identity(
    mode: SignMode,
    env: &dyn Fn(&str) -> String,
) -> Result<Option<SignIdentity>, CosignError> {
    match (mode, detect_identity(env)) {
        (SignMode::Off, _) => Ok(None),
        (SignMode::Auto, identity) => Ok(identity),
        (SignMode::Required, Some(identity)) => Ok(Some(identity)),
        (SignMode::Required, None) => Err(CosignError::NoIdentity),
    }
}

#[must_use]
pub(crate) fn bundle_name(base: &str) -> String {
    format!("{base}.sigstore.json")
}

fn escape_regexp(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '/') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

#[must_use]
pub(crate) fn identity_regexp(repository: &str) -> String {
    let reusable = escape_regexp(REUSABLE_WORKFLOW_REPOSITORY);
    if repository.is_empty() {
        return format!("^https://github\\.com/{reusable}/");
    }
    format!(
        "^https://github\\.com/({}|{reusable})/",
        escape_regexp(repository)
    )
}

/// Builds the cosign argv that signs an asset into a bundle.
#[must_use]
#[inline]
pub fn sign_argv(cosign: &str, asset: &str, bundle: &str) -> Vec<String> {
    vec![
        cosign.to_owned(),
        "sign-blob".to_owned(),
        "--yes".to_owned(),
        "--bundle".to_owned(),
        bundle.to_owned(),
        asset.to_owned(),
    ]
}

#[must_use]
pub(crate) fn sign_key_argv(cosign: &str, asset: &str, bundle: &str) -> Vec<String> {
    let mut argv = sign_argv(cosign, asset, bundle);
    let at = argv.len().saturating_sub(1);
    drop(argv.splice(at..at, ["--key".to_owned(), "env://COSIGN_KEY".to_owned()]));
    argv
}

/// Builds the cosign argv that verifies an asset against its bundle.
#[must_use]
#[inline]
pub fn verify_argv(
    cosign: &str,
    asset: &str,
    bundle: &str,
    identity: &str,
    issuer: &str,
) -> Vec<String> {
    verify_flag_argv(
        cosign,
        asset,
        bundle,
        "--certificate-identity",
        identity,
        issuer,
    )
}

fn verify_flag_argv(
    cosign: &str,
    asset: &str,
    bundle: &str,
    flag: &str,
    identity: &str,
    issuer: &str,
) -> Vec<String> {
    vec![
        cosign.to_owned(),
        "verify-blob".to_owned(),
        "--bundle".to_owned(),
        bundle.to_owned(),
        flag.to_owned(),
        identity.to_owned(),
        "--certificate-oidc-issuer".to_owned(),
        issuer.to_owned(),
        asset.to_owned(),
    ]
}

#[must_use]
pub(crate) fn verify_regexp_argv(
    cosign: &str,
    asset: &str,
    bundle: &str,
    regexp: &str,
    issuer: &str,
) -> Vec<String> {
    verify_flag_argv(
        cosign,
        asset,
        bundle,
        "--certificate-identity-regexp",
        regexp,
        issuer,
    )
}

/// Extracts the git version from the cosign version output.
#[inline]
pub fn cosign_git_version(version_output: &str) -> Option<&str> {
    version_output
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("GitVersion:"))
        .map(str::trim)
}

/// Whether the cosign version output reports the wanted version.
#[must_use]
#[inline]
pub fn signing_version_ok(version_output: &str, want: &str) -> bool {
    cosign_git_version(version_output) == Some(want)
}

pub(crate) fn run_output(argv: &[String]) -> Result<capture::Captured, CosignError> {
    let (binary, rest) = argv.split_first().ok_or(CosignError::EmptyArgv)?;
    capture::run_captured(inherited_command(binary).args(rest), SIGN_TIMEOUT).map_err(|source| {
        CosignError::Run {
            argv: argv.join(" "),
            source,
        }
    })
}

fn inherited_command(binary: &str) -> Command {
    let mut command = Command::new(binary);
    let _: &mut Command = command.env_remove(config::DEPLOY_CONFIG_ENV);
    command
}

/// Checks that the installed cosign matches the pinned version.
#[inline]
pub fn check_pin(pin: &CosignPin<'_>) -> Result<(), CosignError> {
    let actual =
        dx_digest::sha256_file_hex(Path::new(pin.path)).map_err(|source| CosignError::Hash {
            path: pin.path.to_owned(),
            source,
        })?;
    if actual != pin.sha256 {
        return Err(CosignError::Digest {
            path: pin.path.to_owned(),
            actual,
            want: pin.sha256.to_owned(),
        });
    }
    let argv = vec![pin.path.to_owned(), "version".to_owned()];
    let out = run_output(&argv)?;
    let mut text = out.stdout_text();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    if !out.success() || !signing_version_ok(&text, pin.version) {
        return Err(CosignError::Version {
            want: pin.version.to_owned(),
            got: cosign_git_version(&text).unwrap_or("none").to_owned(),
        });
    }
    Ok(())
}

/// Signs one asset into its bundle and verifies it when asked.
#[inline]
pub fn sign_one(
    pin: &CosignPin<'_>,
    asset: &str,
    bundle: &str,
    keyed: bool,
    verify: Option<Vec<String>>,
) -> Result<(), CosignError> {
    let sign = if keyed {
        sign_key_argv(pin.path, asset, bundle)
    } else {
        sign_argv(pin.path, asset, bundle)
    };
    let out = run_output(&sign)?;
    if !out.success() {
        return Err(CosignError::SignFailed {
            argv: sign.join(" "),
            asset: asset.to_owned(),
        });
    }
    if let Some(verify_args) = verify {
        let verified = run_output(&verify_args)?;
        if !verified.success() {
            return Err(CosignError::VerifyFailed {
                argv: verify_args.join(" "),
                asset: asset.to_owned(),
            });
        }
    }
    Ok(())
}

pub(crate) fn sign_assets(
    pin: &CosignPin<'_>,
    identity: &SignIdentity,
    assets: &[PathBuf],
    outdir: &Path,
) -> Result<Vec<PathBuf>, CosignError> {
    check_pin(pin)?;
    path_io::create_dir_all(outdir).map_err(CosignError::CreateDir)?;
    let mut bundles = Vec::new();
    for asset in assets {
        let base = asset
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| CosignError::NoFileName {
                path: asset.clone(),
            })?;
        let bundle = outdir.join(bundle_name(&base));
        let (asset_text, bundle_text) = (
            asset.to_string_lossy().into_owned(),
            bundle.to_string_lossy().into_owned(),
        );
        let (keyed, verify) = match *identity {
            SignIdentity::Key => (true, None),
            SignIdentity::Oidc { ref repository } => (
                false,
                Some(verify_regexp_argv(
                    pin.path,
                    &asset_text,
                    &bundle_text,
                    &identity_regexp(repository),
                    GITHUB_OIDC_ISSUER,
                )),
            ),
        };
        sign_one(pin, &asset_text, &bundle_text, keyed, verify)?;
        bundles.push(bundle);
    }
    Ok(bundles)
}

fn with_key(mut argv: Vec<String>, keyed: bool) -> Vec<String> {
    if keyed {
        drop(argv.splice(2..2, ["--key".to_owned(), "env://COSIGN_KEY".to_owned()]));
    }
    argv
}

#[must_use]
pub(crate) fn image_sign_argv(cosign: &str, reference: &str, keyed: bool) -> Vec<String> {
    with_key(
        vec![
            cosign.to_owned(),
            "sign".to_owned(),
            "--yes".to_owned(),
            reference.to_owned(),
        ],
        keyed,
    )
}

#[must_use]
pub(crate) fn image_attest_argv(
    cosign: &str,
    reference: &str,
    sbom: &str,
    keyed: bool,
) -> Vec<String> {
    with_key(
        vec![
            cosign.to_owned(),
            "attest".to_owned(),
            "--yes".to_owned(),
            "--type".to_owned(),
            "spdxjson".to_owned(),
            "--predicate".to_owned(),
            sbom.to_owned(),
            reference.to_owned(),
        ],
        keyed,
    )
}

#[must_use]
pub(crate) fn image_verify_argv(
    cosign: &str,
    reference: &str,
    regexp: &str,
    issuer: &str,
    attestation: bool,
) -> Vec<String> {
    let mut argv = vec![cosign.to_owned()];
    if attestation {
        argv.extend(["verify-attestation", "--type", "spdxjson"].map(str::to_owned));
    } else {
        argv.push("verify".to_owned());
    }
    argv.extend(
        [
            "--certificate-identity-regexp",
            regexp,
            "--certificate-oidc-issuer",
            issuer,
            reference,
        ]
        .map(str::to_owned),
    );
    argv
}

#[must_use]
pub(crate) fn image_steps(
    cosign: &str,
    identity: &SignIdentity,
    reference: &str,
    sbom: Option<&str>,
) -> Vec<Vec<String>> {
    let keyed = *identity == SignIdentity::Key;
    let mut steps = vec![image_sign_argv(cosign, reference, keyed)];
    if let Some(sbom_path) = sbom {
        steps.push(image_attest_argv(cosign, reference, sbom_path, keyed));
    }
    if let SignIdentity::Oidc { ref repository } = *identity {
        let regexp = identity_regexp(repository);
        steps.push(image_verify_argv(
            cosign,
            reference,
            &regexp,
            GITHUB_OIDC_ISSUER,
            false,
        ));
        if sbom.is_some() {
            steps.push(image_verify_argv(
                cosign,
                reference,
                &regexp,
                GITHUB_OIDC_ISSUER,
                true,
            ));
        }
    }
    steps
}

#[must_use]
pub(crate) fn docker_auth_key(registry: &str) -> String {
    let host = registry
        .split('/')
        .next()
        .unwrap_or(registry)
        .to_ascii_lowercase();
    if host == "docker.io" {
        return "https://index.docker.io/v1/".to_owned();
    }
    host
}

pub(crate) fn write_docker_config(
    dir: &Path,
    registry: &str,
    user: &str,
    secret: &str,
) -> Result<(), CosignError> {
    use base64::Engine as _;
    path_io::create_dir_all(dir).map_err(CosignError::CreateDir)?;
    let auth = general_purpose::STANDARD.encode(format!("{user}:{secret}"));
    let body = serde_json::json!({"auths": {docker_auth_key(registry): {"auth": auth}}});
    let path = dir.join("config.json");
    let mut options = OpenOptions::new();
    let _: &mut OpenOptions = options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    let _: &mut OpenOptions = OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = match options.open(&path) {
        Ok(file) => file,
        Err(source) => return Err(CosignError::WriteDockerConfig { path, source }),
    };
    Write::write_all(&mut file, body.to_string().as_bytes())
        .map_err(|source| CosignError::WriteDockerConfig { path, source })
}

pub(crate) fn sign_image(
    pin: &CosignPin<'_>,
    identity: &SignIdentity,
    reference: &str,
    sbom: Option<&str>,
    docker_config: &Path,
) -> Result<(), CosignError> {
    check_pin(pin)?;
    for step in image_steps(pin.path, identity, reference, sbom) {
        let (binary, rest) = step.split_first().ok_or(CosignError::EmptyArgv)?;
        let mut command = Command::new(binary);
        let _: &mut Command = command.args(rest).env("DOCKER_CONFIG", docker_config);
        let out = capture::run_captured(&mut command, SIGN_TIMEOUT).map_err(|source| {
            CosignError::Run {
                argv: step.join(" "),
                source,
            }
        })?;
        if !out.success() {
            return Err(CosignError::ImageStepFailed {
                argv: step.join(" "),
                reference: reference.to_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::fs;

    #[test]
    fn inherited_children_do_not_see_the_deploy_config() {
        let command = inherited_command("cosign");
        let envs: Vec<_> = command.get_envs().collect();
        assert_eq!(envs, [(OsStr::new(config::DEPLOY_CONFIG_ENV), None)]);
    }

    fn env_of<'pairs>(
        pairs: &'pairs [(&'pairs str, &'pairs str)],
    ) -> impl Fn(&str) -> String + 'pairs {
        move |name| {
            pairs
                .iter()
                .find(|key_row| {
                    let (key, _) = **key_row;
                    key == name
                })
                .map_or_else(String::new, |value_row| {
                    let (_, value) = *value_row;
                    value.to_owned()
                })
        }
    }

    #[test]
    fn sign_modes_parse() {
        assert_eq!(SignMode::parse("auto"), Some(SignMode::Auto));
        assert_eq!(SignMode::parse("off"), Some(SignMode::Off));
        assert_eq!(SignMode::parse("required"), Some(SignMode::Required));
        assert_eq!(SignMode::parse("on"), None);
    }

    #[test]
    fn the_key_wins_over_oidc() {
        let env = env_of(&[
            ("COSIGN_KEY", "k"),
            ("ACTIONS_ID_TOKEN_REQUEST_URL", "https://x"),
        ]);
        assert_eq!(detect_identity(&env), Some(SignIdentity::Key));
    }

    #[test]
    fn oidc_carries_the_repository() {
        let env = env_of(&[
            ("ACTIONS_ID_TOKEN_REQUEST_URL", "https://x"),
            ("GITHUB_REPOSITORY", "o/r"),
        ]);
        assert_eq!(
            detect_identity(&env),
            Some(SignIdentity::Oidc {
                repository: "o/r".to_owned()
            })
        );
    }

    #[test]
    fn modes_plan_an_identity() {
        let none = env_of(&[]);
        let key = env_of(&[("COSIGN_KEY", "k")]);
        assert_eq!(plan_identity(SignMode::Auto, &none).ok(), Some(None));
        assert_eq!(plan_identity(SignMode::Off, &key).ok(), Some(None));
        assert_eq!(
            plan_identity(SignMode::Required, &key).ok(),
            Some(Some(SignIdentity::Key))
        );
        let error = plan_identity(SignMode::Required, &none).expect_err("no identity");
        assert!(matches!(error, CosignError::NoIdentity), "{error}");
        assert!(
            error.to_string().contains("needs a signing identity"),
            "{error}"
        );
    }

    #[test]
    fn bundles_and_identities_are_named() {
        assert_eq!(bundle_name("a.tar.gz"), "a.tar.gz.sigstore.json");
        assert_eq!(
            identity_regexp("o/r.x"),
            "^https://github\\.com/(o/r\\.x|devhusdk/rules_dx)/"
        );
        assert_eq!(
            identity_regexp(""),
            "^https://github\\.com/devhusdk/rules_dx/"
        );
        assert!(SignIdentity::Key.describe().contains("COSIGN_KEY"));
        assert!(
            SignIdentity::Oidc {
                repository: "o/r".to_owned()
            }
            .describe()
            .contains(GITHUB_OIDC_ISSUER)
        );
    }

    #[test]
    fn argv_names_the_bundle_and_the_key() {
        let plain = sign_argv("c", "a", "b");
        assert_eq!(plain.last().map(String::as_str), Some("a"));
        assert!(!plain.contains(&"--key".to_owned()));
        let keyed = sign_key_argv("c", "a", "b");
        assert_eq!(
            &keyed[keyed.len() - 3..],
            ["--key", "env://COSIGN_KEY", "a"]
        );
        let verify = verify_regexp_argv("c", "a", "b", "^r", "i");
        assert!(verify.contains(&"--certificate-identity-regexp".to_owned()));
        assert!(!verify.contains(&"--certificate-identity".to_owned()));
    }

    #[test]
    fn the_version_must_match_exactly() {
        let real = "GitVersion:    v9.8.7\n";
        assert_eq!(cosign_git_version(real), Some("v9.8.7"));
        assert!(signing_version_ok(real, "v9.8.7"));
        assert!(!signing_version_ok("GitVersion:    v9.8.70\n", "v9.8.7"));
        assert!(!signing_version_ok("", "v9.8.7"));
    }

    #[test]
    fn image_steps_sign_attest_and_verify() {
        let oidc = SignIdentity::Oidc {
            repository: "o/r".to_owned(),
        };
        let steps = image_steps("c", &oidc, "r/p@sha256:1", Some("s.spdx.json"));
        let heads: Vec<&str> = steps.iter().map(|step| step[1].as_str()).collect();
        assert_eq!(heads, ["sign", "attest", "verify", "verify-attestation"]);
        let has = |step: &[String], flag: &str| step.iter().any(|item| item == flag);
        assert!(has(&steps[0], "--yes") && has(&steps[0], "r/p@sha256:1"));
        assert!(has(&steps[1], "--yes") && has(&steps[1], "r/p@sha256:1"));
        let predicate = steps[1]
            .iter()
            .position(|item| item == "--predicate")
            .expect("predicate flag");
        assert_eq!(steps[1][predicate + 1], "s.spdx.json");
        assert!(has(&steps[1], "spdxjson"));
        assert!(has(&steps[3], "spdxjson"));
        let keyed = image_steps("c", &SignIdentity::Key, "r/p@sha256:1", None);
        assert_eq!(keyed.len(), 1);
        assert_eq!(keyed[0][1], "sign");
        assert!(has(&keyed[0], "env://COSIGN_KEY") && has(&keyed[0], "r/p@sha256:1"));
    }

    #[test]
    fn docker_config_keys_the_registry_host() {
        assert_eq!(docker_auth_key("ghcr.io/example"), "ghcr.io");
        assert_eq!(docker_auth_key("docker.io"), "https://index.docker.io/v1/");
        let dir = tempfile::tempdir().expect("tempdir");
        write_docker_config(dir.path(), "localhost:5000", "u", "p").expect("write");
        let body: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.path().join("config.json")).expect("read"))
                .expect("json");
        assert_eq!(body["auths"]["localhost:5000"]["auth"], "dTpw");
    }
}
