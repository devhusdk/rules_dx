use crate::config::{stderr_line, stdout_line};
use core::fmt;
use std::io;
use std::path::{Path, PathBuf};

use pgp::composed::{ArmorOptions, Deserializable as _, DetachedSignature, SignedSecretKey};
use pgp::crypto::hash::HashAlgorithm;
use pgp::types::Password;

use crate::api_compat::{
    ApiCheckError, ApiCheckMode, Baseline, Outcome, changes_or_failure, conclude, fetch, fetch_to,
    previous_git_tag, previous_release, workspace_dir,
};
use crate::http;
use crate::run::{
    OwnerGate, PUBLISH_CHILD_ENV_KEEP, env_or_empty, placeholder_refusal, resolve_version,
    run_publish, scrubbed_command,
};
use crate::{DeployRun, copy_verified, deploy_build_mode, tempfile_stage_dir, zip_archive};
use core::error::Error;
use core::iter;
use core::str;
use core::str::Utf8Error;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_process_core::capture::RunError;
use pgp::errors::Error as PgpError;
use pgp::packet::SecretKey;
use pgp::packet::SecretSubkey;
use quick_xml::escape;
use std::collections::HashMap;
use std::collections::HashSet;
use std::fs;

const MAVEN_CHECKSUMS: [&str; 4] = ["md5", "sha1", "sha256", "sha512"];

pub(crate) const MAVEN_CENTRAL_CLASSIFIERS: [&str; 2] = ["sources", "javadoc"];

const MAVEN_PUBLISHER_URL: &str = "https://central.sonatype.com/api/v1/publisher/";

pub(crate) const MAVEN_GATE: OwnerGate = OwnerGate {
    tool: "maven_deploy",
    action: "staging",
    credentials: &["MAVEN_USERNAME", "MAVEN_PASSWORD"],
    approved: "MAVEN_PUBLISH_APPROVED",
};

const MAVEN_CENTRAL_READ_URL: &str = "https://repo1.maven.org/maven2";

/// Failures of the maven deploy.
#[derive(Debug)]
#[non_exhaustive]
pub(crate) enum MavenError {
    /// Failure: api check.
    ApiCheck(ApiCheckError),
    /// Failure: bad credentials.
    BadCredentials,
    /// Failure: http client.
    HttpClient(dx_http::Error),
    /// Failure: japicmp.
    Japicmp(RunError),
    /// Failure: no deployment id.
    NoDeploymentId(String),
    /// Failure: passphrase.
    Passphrase(PgpError),
    /// Failure: passphrase without key.
    PassphraseWithoutKey,
    /// Failure: pom entity.
    PomEntity(String),
    /// Failure: pom no project.
    PomNoProject,
    /// Failure: pom root.
    PomRoot(String),
    /// Failure: pom text.
    PomText(quick_xml::Error),
    /// Failure: pom utf8.
    PomUtf8(Utf8Error),
    /// Failure: pom version.
    PomVersion(String),
    /// Failure: pom xml.
    PomXml(quick_xml::Error),
    /// Failure: public key.
    /// Failure: read pom.
    ReadPom(PathIoError),
    /// Failure: refused.
    Refused(String),
    /// Failure: signature.
    Signature(PgpError),
    /// Failure: signature mismatch.
    SignatureMismatch,
    /// Failure: signing key.
    SigningKey(PgpError),
    /// Failure: snapshot.
    Snapshot,
    /// Failure: temp dir.
    TempDir(io::Error),
    /// Failure: unsigned.
    Unsigned,
    /// Failure: upload.
    Upload {
        /// The url.
        url: String,
        /// The source.
        source: dx_http::Error,
    },
    /// Failure: upload failed.
    UploadFailed {
        /// The url.
        url: String,
        /// The status.
        status: u16,
        /// The text.
        text: String,
    },
}

enum MavenSigningKey {
    Primary(SecretKey),
    Subkey(SecretSubkey),
}

pub(crate) struct MavenFiles<'input> {
    pub(crate) classified: &'input [(&'input str, &'input Path)],
    pub(crate) jar: &'input Path,
    pub(crate) pom: &'input Path,
}

pub(crate) struct MavenSigner {
    key: MavenSigningKey,
}

pub(crate) struct MavenLive {
    pub(crate) password: String,
    pub(crate) signer: Option<MavenSigner>,
    pub(crate) unsigned: bool,
    pub(crate) username: String,
}

#[derive(Default)]
pub(crate) struct MavenLaunch<'input> {
    pub(crate) api_baseline: &'input str,
    pub(crate) api_compat: &'input str,
    pub(crate) artifact: &'input str,
    pub(crate) group: &'input str,
    pub(crate) japicmp_rloc: &'input str,
    pub(crate) jar_rloc: &'input str,
    pub(crate) java_rloc: &'input str,
    pub(crate) javadoc_rloc: &'input str,
    pub(crate) pom_rloc: &'input str,
    pub(crate) sources_rloc: &'input str,
    pub(crate) version: &'input str,
}

impl MavenError {
    fn tool_message(&self) -> String {
        match *self {
            Self::PomVersion(_) | Self::Refused(_) | Self::ApiCheck(_) => self.to_string(),
            Self::PomUtf8(_)
            | Self::PomXml(_)
            | Self::PomText(_)
            | Self::PomEntity(_)
            | Self::PomRoot(_)
            | Self::PomNoProject
            | Self::ReadPom(_)
            | Self::SigningKey(_)
            | Self::Passphrase(_)
            | Self::Signature(_)
            | Self::SignatureMismatch
            | Self::Snapshot
            | Self::PassphraseWithoutKey
            | Self::Unsigned
            | Self::HttpClient(_)
            | Self::NoDeploymentId(_)
            | Self::BadCredentials
            | Self::TempDir(_)
            | Self::Japicmp(_) => format!("maven_deploy: {self}"),
            Self::Upload {
                url: ref _url,
                source: ref _source,
            } => format!("maven_deploy: {self}"),
            Self::UploadFailed {
                url: ref _url,
                status: ref _status,
                text: ref _text,
            } => format!("maven_deploy: {self}"),
        }
    }
}

impl fmt::Display for MavenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::PomUtf8(ref source) => write!(f, "pom is not UTF-8: {source}"),
            Self::PomXml(ref source) => write!(f, "pom is not valid XML: {source}"),
            Self::PomText(ref source) => write!(f, "pom text is not valid: {source}"),
            Self::PomEntity(ref name) => write!(f, "pom uses unknown entity &{name};"),
            Self::PomRoot(ref root) => write!(f, "pom root is <{root}>, want <project>"),
            Self::PomNoProject => f.write_str("pom has no <project> element"),
            Self::ReadPom(ref source) => write!(f, "{source}"),
            Self::PomVersion(ref message) | Self::Refused(ref message) => f.write_str(message),
            Self::SigningKey(ref source) => write!(
                f,
                "MAVEN_GPG_KEY is not an armored OpenPGP secret key ({source}); refusing"
            ),
            Self::Passphrase(ref source) => write!(
                f,
                "MAVEN_GPG_PASSPHRASE does not unlock MAVEN_GPG_KEY ({source}); refusing"
            ),
            Self::Signature(ref source) => write!(f, "signature is not valid: {source}"),
            Self::SignatureMismatch => f.write_str("signature does not match the data and key"),
            Self::Snapshot => f.write_str(
                "live staging refuses -SNAPSHOT versions; set a release version",
            ),
            Self::PassphraseWithoutKey => f.write_str(
                "MAVEN_GPG_PASSPHRASE is set without MAVEN_GPG_KEY; refusing (set MAVEN_GPG_KEY, or unset the passphrase and record unsigned staging with MAVEN_ALLOW_UNSIGNED=1 plus owner approval)",
            ),
            Self::Unsigned => f.write_str(
                "no MAVEN_GPG_KEY; refusing unsigned publish (set MAVEN_GPG_KEY and MAVEN_GPG_PASSPHRASE, or record unsigned staging explicitly with MAVEN_ALLOW_UNSIGNED=1 plus owner approval)",
            ),
            Self::HttpClient(ref source) => write!(f, "{source}"),
            Self::Upload { ref url, ref source } => write!(f, "upload to {url} failed: {source}"),
            Self::NoDeploymentId(ref url) => {
                write!(f, "upload to {url} returned 201 without a deployment id")
            }
            Self::BadCredentials => f.write_str(
                "the Central Portal rejected MAVEN_USERNAME/MAVEN_PASSWORD; refusing (set them to a Portal user token from https://central.sonatype.com/usertoken)",
            ),
            Self::UploadFailed { ref url, ref status, ref text } => {
                write!(f, "upload to {url} failed with HTTP {status}: {text}")
            }
            Self::TempDir(ref source) => write!(f, "{source}"),
            Self::Japicmp(ref source) => write!(f, "japicmp: {source}"),
            Self::ApiCheck(ref source) => write!(f, "{source}"),
        }
    }
}

impl Error for MavenError {
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::PomUtf8(ref source) => Some(source),
            Self::PomXml(ref source) | Self::PomText(ref source) => Some(source),
            Self::ReadPom(ref source) => Some(source),
            Self::SigningKey(ref source)
            | Self::Passphrase(ref source)
            | Self::Signature(ref source) => Some(source),
            Self::HttpClient(ref source) => Some(source),
            Self::Upload {
                ref source,
                url: ref _url,
            } => Some(source),
            Self::TempDir(ref source) => Some(source),
            Self::Japicmp(ref source) => Some(source),
            Self::ApiCheck(ref source) => Some(source),
            Self::PomEntity(_)
            | Self::PomRoot(_)
            | Self::PomNoProject
            | Self::PomVersion(_)
            | Self::SignatureMismatch
            | Self::Refused(_)
            | Self::Snapshot
            | Self::PassphraseWithoutKey
            | Self::Unsigned
            | Self::NoDeploymentId(_)
            | Self::BadCredentials => None,
            Self::UploadFailed {
                url: ref _url,
                status: ref _status,
                text: ref _text,
            } => None,
        }
    }
}

impl MavenSigner {
    pub(crate) fn from_armored(key: &str, passphrase: &str) -> Result<Self, MavenError> {
        let (secret, _) =
            SignedSecretKey::from_armor_single(key.as_bytes()).map_err(MavenError::SigningKey)?;
        let password = Password::from(passphrase);
        let subkey = secret
            .secret_subkeys
            .into_iter()
            .find(|sub| sub.signatures.iter().any(|sig| sig.key_flags().sign()));
        let mut key_next = match subkey {
            Some(sub) => MavenSigningKey::Subkey(sub.key),
            None => MavenSigningKey::Primary(secret.primary_key),
        };
        let unlocked = match key_next {
            MavenSigningKey::Primary(ref mut primary) => primary.remove_password(&password),
            MavenSigningKey::Subkey(ref mut sub) => sub.remove_password(&password),
        };
        unlocked.map_err(MavenError::Passphrase)?;
        Ok(Self { key: key_next })
    }

    fn verify(&self, data: &[u8], asc: &str) -> Result<(), MavenError> {
        let (signature, _) =
            DetachedSignature::from_armor_single(asc.as_bytes()).map_err(MavenError::Signature)?;
        let ok = match self.key {
            MavenSigningKey::Primary(ref key) => signature.verify(&key.public_key(), data).is_ok(),
            MavenSigningKey::Subkey(ref key) => signature.verify(&key.public_key(), data).is_ok(),
        };
        if ok {
            Ok(())
        } else {
            Err(MavenError::SignatureMismatch)
        }
    }
}

fn report(error: &MavenError) {
    stderr_line(format_args!("{}", error.tool_message()));
}

pub(crate) fn maven_group_path(group: &str) -> String {
    group.replace('.', "/")
}

pub(crate) fn maven_coordinates_check(
    group: &str,
    artifact: &str,
    version: &str,
) -> io::Result<()> {
    let bad = |message: String| Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    if group.is_empty() {
        return bad("maven file repo: need a non-empty groupId".to_owned());
    }
    if artifact.is_empty() {
        return bad("maven file repo: need a non-empty artifactId".to_owned());
    }
    if version.is_empty() {
        return bad("maven file repo: need a non-empty version".to_owned());
    }
    let plain = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-');
    if !group.chars().all(plain) || group.split('.').any(str::is_empty) {
        return bad(format!(
            "maven file repo: invalid groupId '{group}': want non-empty [A-Za-z0-9_-] segments separated by single dots"
        ));
    }
    if !artifact.chars().all(plain) || artifact.chars().all(|ch| ch == '.') {
        return bad(format!(
            "maven file repo: invalid artifactId '{artifact}': want [A-Za-z0-9._-] that is not only dots"
        ));
    }
    if !version.chars().all(|ch| plain(ch) || ch == '+') || version.chars().all(|ch| ch == '.') {
        return bad(format!(
            "maven file repo: invalid version '{version}': want [A-Za-z0-9._+-] that is not only dots"
        ));
    }
    Ok(())
}

pub(crate) fn maven_central_completeness_error(classified: &[&str]) -> Option<String> {
    let missing: Vec<&str> = MAVEN_CENTRAL_CLASSIFIERS
        .into_iter()
        .filter(|ch| !classified.contains(ch))
        .collect();
    if missing.is_empty() {
        return None;
    }
    Some(format!(
        "maven_deploy: Central requires a -sources.jar and a -javadoc.jar; missing: {}; set the maven_deploy attrs (a jar holding only a README is accepted as a placeholder)",
        missing.join(", ")
    ))
}

fn maven_classifiers_check(classified: &[(&str, &Path)]) -> io::Result<()> {
    let bad = |message: String| Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    let mut seen = HashSet::new();
    for classifier_row in classified {
        let (classifier, _) = *classifier_row;
        if classifier.is_empty()
            || !classifier
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
            || classifier.chars().all(|ch| ch == '.')
        {
            return bad(format!(
                "maven file repo: invalid classifier '{classifier}': want [A-Za-z0-9._-] that is not only dots"
            ));
        }
        if !seen.insert(classifier) {
            return bad(format!(
                "maven file repo: duplicate classifier '{classifier}'"
            ));
        }
    }
    Ok(())
}

fn maven_reject_symlinks(
    outdir: &Path,
    rel: &Path,
    artifact: &str,
    version: &str,
    classifiers: &[&str],
) -> io::Result<()> {
    let mut current = outdir.to_path_buf();
    let check = |path: &Path| -> io::Result<()> {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "maven file repo: {artifact}:{version}: refusing symlink at {}",
                    path.display()
                ),
            )),
            _ => Ok(()),
        }
    };
    for component in rel.components() {
        current.push(component);
        check(&current)?;
    }
    let mut bases = vec![
        format!("{artifact}-{version}.jar"),
        format!("{artifact}-{version}.pom"),
    ];
    for classifier in classifiers {
        bases.push(format!("{artifact}-{version}-{classifier}.jar"));
    }
    for base in bases {
        check(&current.join(&base))?;
        for suffix in MAVEN_CHECKSUMS.into_iter().chain(["asc"]) {
            check(&current.join(format!("{base}.{suffix}")))?;
        }
    }
    check(
        &current
            .parent()
            .unwrap_or(&current)
            .join("maven-metadata.xml"),
    )
}

pub(crate) fn maven_checksums(bytes: &[u8]) -> [(&'static str, String); 4] {
    use sha1::Digest as _;
    let [md5_name, sha1_name, sha256_name, sha512_name] = MAVEN_CHECKSUMS;
    [
        (md5_name, format!("{:x}", md5::Md5::digest(bytes))),
        (sha1_name, format!("{:x}", sha1::Sha1::digest(bytes))),
        (sha256_name, dx_digest::sha256_hex(bytes)),
        (sha512_name, dx_digest::sha512_hex(bytes)),
    ]
}

pub(crate) fn maven_build_file_repo(
    files: &MavenFiles<'_>,
    outdir: &Path,
    group: &str,
    artifact: &str,
    version: &str,
    signer: Option<&MavenSigner>,
) -> io::Result<PathBuf> {
    maven_coordinates_check(group, artifact, version)?;
    maven_classifiers_check(files.classified)?;
    let mut all_classifiers: Vec<&str> = files.classified.iter().map(|pair| pair.0).collect();
    for known in MAVEN_CENTRAL_CLASSIFIERS {
        if !all_classifiers.contains(&known) {
            all_classifiers.push(known);
        }
    }
    let (jar_src, pom_src) = (files.jar, files.pom);
    let rel = PathBuf::from(format!("{artifact}-repo"))
        .join(maven_group_path(group))
        .join(artifact)
        .join(version);
    maven_reject_symlinks(outdir, &rel, artifact, version, &all_classifiers)?;
    let pom_bytes = fs::read(pom_src)?;
    if let Some(error) = maven_pom_metadata_error(&pom_bytes, group, artifact, version) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("maven file repo: {artifact}:{version}: {error}"),
        ));
    }
    let house = outdir.join(format!("{artifact}-repo"));
    let dest_dir = house
        .join(maven_group_path(group))
        .join(artifact)
        .join(version);
    fs::create_dir_all(&dest_dir)?;
    let jar_base = format!("{artifact}-{version}.jar");
    let pom_base = format!("{artifact}-{version}.pom");
    for known in MAVEN_CENTRAL_CLASSIFIERS {
        if files.classified.iter().any(|pair| pair.0 == known) {
            continue;
        }
        let base = format!("{artifact}-{version}-{known}.jar");
        for name in iter::once(base.clone()).chain(
            MAVEN_CHECKSUMS
                .into_iter()
                .chain(["asc"])
                .map(|suffix| format!("{base}.{suffix}")),
        ) {
            let stale = dest_dir.join(name);
            if stale.is_file() {
                fs::remove_file(&stale)?;
            }
        }
    }
    let mut staged = vec![(jar_src, jar_base), (pom_src, pom_base)];
    for classifier_row in files.classified {
        let (classifier, src) = *classifier_row;
        staged.push((src, format!("{artifact}-{version}-{classifier}.jar")));
    }
    for (src, base) in staged {
        let dest = dest_dir.join(&base);
        drop(copy_verified(src, &dest)?);
        let bytes = fs::read(&dest)?;
        for (suffix, digest) in maven_checksums(&bytes) {
            fs::write(dest_dir.join(format!("{base}.{suffix}")), digest.as_bytes())?;
        }
        let asc = dest_dir.join(format!("{base}.asc"));
        match signer {
            Some(signer_next) => {
                let out = maven_sign_detached(signer_next, &dest)?;
                signer_next
                    .verify(&bytes, &fs::read_to_string(&out)?)
                    .map_err(|error| io::Error::other(format!("{error}: {}", out.display())))?;
            }
            None if asc.is_file() => fs::remove_file(&asc)?,
            None => {}
        }
    }
    let metadata_dir = house.join(maven_group_path(group)).join(artifact);
    fs::create_dir_all(&metadata_dir)?;
    let metadata = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<metadata>\n  <groupId>{group}</groupId>\n  <artifactId>{artifact}</artifactId>\n  <version>{version}</version>\n  <versioning>\n    <latest>{version}</latest>\n    <release>{version}</release>\n    <versions>\n      <version>{version}</version>\n    </versions>\n  </versioning>\n</metadata>\n"
    );
    fs::write(metadata_dir.join("maven-metadata.xml"), metadata.as_bytes())?;
    Ok(house)
}

fn maven_pom_fields(pom: &[u8]) -> Result<HashMap<String, String>, MavenError> {
    use quick_xml::events::Event;
    let xml = str::from_utf8(pom).map_err(MavenError::PomUtf8)?;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut stack: Vec<String> = Vec::new();
    let mut fields = HashMap::new();
    let mut root: Option<String> = None;
    loop {
        let event = reader.read_event().map_err(MavenError::PomXml)?;
        match event {
            Event::Start(start) => {
                let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                let _unused1 = root.get_or_insert_with(|| name.clone());
                stack.push(name);
                let _unused2 = fields.entry(stack.join("/")).or_insert_with(String::new);
            }
            Event::Empty(start) => {
                let name = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
                let _unused1 = root.get_or_insert_with(|| name.clone());
                stack.push(name);
                let _unused2 = fields.entry(stack.join("/")).or_insert_with(String::new);
                drop(stack.pop());
            }
            Event::End(_) => {
                drop(stack.pop());
            }
            Event::Text(text) => {
                let text_inner = text
                    .xml10_content()
                    .map_err(|error| MavenError::PomText(error.into()))?;
                if let Some(value) = fields.get_mut(&stack.join("/")) {
                    value.push_str(&text_inner);
                }
            }
            Event::CData(text) => {
                let text_next = text
                    .decode()
                    .map_err(|error| MavenError::PomText(error.into()))?;
                if let Some(value) = fields.get_mut(&stack.join("/")) {
                    value.push_str(&text_next);
                }
            }
            Event::GeneralRef(reference) => {
                let resolved =
                    if let Some(ch) = reference.resolve_char_ref().map_err(MavenError::PomText)? {
                        ch.to_string()
                    } else {
                        let name = reference
                            .decode()
                            .map_err(|error| MavenError::PomText(error.into()))?;
                        escape::resolve_predefined_entity(&name)
                            .ok_or_else(|| MavenError::PomEntity(name.into_owned()))?
                            .to_owned()
                    };
                if let Some(value) = fields.get_mut(&stack.join("/")) {
                    value.push_str(&resolved);
                }
            }
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => {}
        }
    }
    match root.as_deref() {
        Some("project") => Ok(fields),
        Some(other) => Err(MavenError::PomRoot(other.to_owned())),
        None => Err(MavenError::PomNoProject),
    }
}

pub(crate) fn maven_pom_metadata_error(
    pom: &[u8],
    group: &str,
    artifact: &str,
    version: &str,
) -> Option<String> {
    let fields = match maven_pom_fields(pom) {
        Ok(fields) => fields,
        Err(error) => return Some(error.to_string()),
    };
    let text = |path: &str| {
        fields
            .get(&format!("project/{path}"))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let mut problems = Vec::new();
    let mut missing = Vec::new();
    let found_group = text("groupId").or_else(|| text("parent/groupId"));
    for (field, found, want) in [
        ("groupId", found_group, group),
        ("artifactId", text("artifactId"), artifact),
        ("version", text("version"), version),
    ] {
        match found {
            None => missing.push(field),
            Some(found_next) if found_next != want => {
                problems.push(format!("{field} is '{found_next}', want '{want}'"));
            }
            Some(_) => {}
        }
    }
    if let Some(packaging) = text("packaging")
        && packaging != "jar"
    {
        problems.push(format!("packaging is '{packaging}', want jar"));
    }
    for field in [
        "name",
        "description",
        "url",
        "licenses/license/name",
        "scm/url",
        "scm/connection",
        "scm/developerConnection",
    ] {
        if text(field).is_none() {
            missing.push(field);
        }
    }
    if !fields.contains_key("project/developers/developer") {
        missing.push("developers/developer");
    }
    if !missing.is_empty() {
        problems.push(format!("missing {}", missing.join(", ")));
    }
    if problems.is_empty() {
        None
    } else {
        Some(format!("pom is not Central-ready: {}", problems.join("; ")))
    }
}

fn maven_pom_version(pom: &[u8], expected: &str) -> Result<String, MavenError> {
    let fields = maven_pom_fields(pom)?;
    let found = fields
        .get("project/version")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    resolve_version("maven_deploy", "pom", found.as_deref(), expected)
        .map_err(MavenError::PomVersion)
}

pub(crate) fn maven_sign_detached(signer: &MavenSigner, path: &Path) -> io::Result<PathBuf> {
    let data = fs::read(path)?;
    let fail = |_| io::Error::other(format!("maven signing: cannot sign {}", path.display()));
    let rng = rand::thread_rng();
    let empty = Password::empty();
    let signature = match signer.key {
        MavenSigningKey::Primary(ref key) => DetachedSignature::sign_binary_data(
            rng,
            key,
            &empty,
            HashAlgorithm::Sha256,
            data.as_slice(),
        ),
        MavenSigningKey::Subkey(ref key) => DetachedSignature::sign_binary_data(
            rng,
            key,
            &empty,
            HashAlgorithm::Sha256,
            data.as_slice(),
        ),
    }
    .map_err(fail)?;
    let armored = signature
        .to_armored_string(ArmorOptions::default())
        .map_err(fail)?;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".asc");
    let out = path.with_file_name(name);
    fs::write(&out, armored.as_bytes())?;
    Ok(out)
}

fn maven_bundle_walk(dir: &Path, rel: &str, out: &mut Vec<(String, Vec<u8>)>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry_checked = entry?;
        let name = entry_checked.file_name().to_string_lossy().into_owned();
        let path = format!("{rel}{name}");
        let kind = entry_checked.file_type()?;
        if kind.is_dir() {
            maven_bundle_walk(&entry_checked.path(), &format!("{path}/"), out)?;
        } else if !kind.is_dir() && !kind.is_symlink() && name != "maven-metadata.xml" {
            out.push((path, fs::read(entry_checked.path())?));
        }
    }
    Ok(())
}

pub(crate) fn maven_bundle_zip(house: &Path) -> io::Result<Vec<u8>> {
    let mut files = Vec::new();
    maven_bundle_walk(house, "", &mut files)?;
    files.sort();
    let members: Vec<(&str, &[u8], u32)> = files
        .iter()
        .map(|name_row| {
            let (ref name, ref bytes) = *name_row;
            (name.as_str(), bytes.as_slice(), 0o644)
        })
        .collect();
    zip_archive(&members)
}

pub(crate) fn maven_upload_bundle(
    client: &dx_http::Client,
    base_url: &str,
    bearer: &str,
    name: &str,
    zip: &[u8],
) -> Result<String, MavenError> {
    let url = format!(
        "{base_url}upload?publishingType=USER_MANAGED&name={}",
        http::query_escape(name)
    );
    let (content_type, body) = http::multipart_single_file("bundle", "bundle.zip", zip);
    let response = client
        .send(
            dx_http::Method::Post,
            &url,
            &[
                ("Authorization", bearer),
                ("Content-Type", content_type.as_str()),
            ],
            dx_http::Body::Bytes(&body),
            2048,
        )
        .map_err(|source| MavenError::Upload {
            url: url.clone(),
            source,
        })?;
    let status = response.status;
    let text = response.text().trim().to_owned();
    match status {
        201 if !text.is_empty() => Ok(text),
        201 => Err(MavenError::NoDeploymentId(url)),
        401 | 403 => Err(MavenError::BadCredentials),
        _ => Err(MavenError::UploadFailed { url, status, text }),
    }
}

pub(crate) fn maven_live_gate(
    env: &dyn Fn(&str) -> String,
    version: &str,
) -> Result<MavenLive, MavenError> {
    if let Some(error) = placeholder_refusal("maven_deploy", version) {
        return Err(MavenError::Refused(error));
    }
    if version.contains("-SNAPSHOT") {
        return Err(MavenError::Snapshot);
    }
    let secrets = MAVEN_GATE.authorize(env).map_err(MavenError::Refused)?;
    let passphrase = env("MAVEN_GPG_PASSPHRASE");
    let key = env("MAVEN_GPG_KEY");
    let signer = if key.is_empty() {
        None
    } else {
        Some(MavenSigner::from_armored(&key, &passphrase)?)
    };
    if key.is_empty() && !passphrase.is_empty() {
        return Err(MavenError::PassphraseWithoutKey);
    }
    let unsigned = signer.is_none();
    if unsigned && env("MAVEN_ALLOW_UNSIGNED") != "1" {
        return Err(MavenError::Unsigned);
    }
    Ok(MavenLive {
        username: secrets.get("MAVEN_USERNAME").to_owned(),
        password: secrets.get("MAVEN_PASSWORD").to_owned(),
        signer,
        unsigned,
    })
}

fn japicmp_changes(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("---!") || line.starts_with("***!"))
        .filter(|line| !line.contains("MODIFIED CLASS") && !line.contains("MODIFIED INTERFACE"))
        .map(str::to_owned)
        .collect()
}

fn maven_api_check(
    (java, japicmp): (&Path, &Path),
    baseline: Baseline,
    (group, artifact, version): (&str, &str, &str),
    jar: &Path,
    base_url: &str,
) -> Result<Outcome, MavenError> {
    let dir = format!(
        "{}/{}/{}",
        base_url.trim_end_matches('/'),
        maven_group_path(group),
        artifact
    );
    let previous = if baseline == Baseline::Git {
        match previous_git_tag(&workspace_dir(), version) {
            Ok(tag) => tag.map(|tag_owned| tag_owned.trim_start_matches('v').to_owned()),
            Err(error) => return Ok(Outcome::Skipped(error.to_string())),
        }
    } else {
        match fetch(&format!("{dir}/maven-metadata.xml"), 1 << 20) {
            Ok(Some(body)) => previous_release(&String::from_utf8_lossy(&body), version),
            Ok(None) => None,
            Err(error) => return Ok(Outcome::Skipped(error.to_string())),
        }
    };
    let Some(previous_next) = previous else {
        return Ok(Outcome::FirstRelease);
    };
    let url = format!("{dir}/{previous_next}/{artifact}-{previous_next}.jar");
    let staging = tempfile_stage_dir("maven-api-").map_err(MavenError::TempDir)?;
    let baseline_jar = staging.join("baseline.jar");
    let outcome = match fetch_to(&url, &baseline_jar, 512 << 20) {
        Ok(true) => maven_api_compare((java, japicmp), &previous_next, jar, &baseline_jar),
        Ok(false) => Ok(Outcome::Skipped(format!("{url} not found"))),
        Err(error) => Ok(Outcome::Skipped(error.to_string())),
    };
    dx_atomic_fs::discard_dir(&staging);
    outcome
}

fn maven_api_compare(
    (java, japicmp): (&Path, &Path),
    previous: &str,
    jar: &Path,
    baseline_jar: &Path,
) -> Result<Outcome, MavenError> {
    let mut cmd = scrubbed_command(java, &[PUBLISH_CHILD_ENV_KEEP], &[]);
    let _unused1 = cmd
        .arg("-jar")
        .arg(japicmp)
        .arg("--old")
        .arg(baseline_jar)
        .arg("--new")
        .arg(jar)
        .args([
            "--only-incompatible",
            "--error-on-binary-incompatibility",
            "--error-on-source-incompatibility",
            "--ignore-missing-classes",
        ]);
    let output = run_publish(&mut cmd).map_err(MavenError::Japicmp)?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let changes = if output.success() {
        Vec::new()
    } else {
        changes_or_failure(japicmp_changes(&text), false, "japicmp", &text)
    };
    Ok(Outcome::Compared {
        previous: previous.to_owned(),
        changes,
    })
}

pub(crate) fn maven_main(spec: &MavenLaunch<'_>, argv: &[String]) -> i32 {
    let MavenLaunch {
        jar_rloc,
        pom_rloc,
        sources_rloc,
        javadoc_rloc,
        group,
        artifact,
        version,
        api_compat,
        api_baseline,
        japicmp_rloc,
        java_rloc,
    } = *spec;
    if argv.len() > 2 {
        stderr_line(format_args!(
            "maven_deploy: this deploy target takes at most an output directory; the file repo is exactly the files pinned at analysis time"
        ));
        return 1;
    }
    if !version.is_empty()
        && let Err(error) = maven_coordinates_check(group, artifact, version)
    {
        stderr_line(format_args!("maven_deploy: {error}"));
        return 1;
    }
    let Some(run) = DeployRun::start(
        "maven_deploy",
        "the file repo is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let outdir = run.outdir();
    let Some(jar) = run.resolve(jar_rloc) else {
        return 1;
    };
    let Some(pom) = run.resolve(pom_rloc) else {
        return 1;
    };
    let version_inner = match path_io::read(&pom)
        .map_err(MavenError::ReadPom)
        .and_then(|bytes| maven_pom_version(&bytes, version))
    {
        Ok(version_next) => version_next,
        Err(error) => {
            report(&error);
            return 1;
        }
    };
    let version_ref = version_inner.as_str();
    if let Err(error) = maven_coordinates_check(group, artifact, version_ref) {
        stderr_line(format_args!("maven_deploy: {error}"));
        return 1;
    }
    let mut extra: Vec<(&str, PathBuf)> = Vec::new();
    for (classifier, rloc) in [("sources", sources_rloc), ("javadoc", javadoc_rloc)] {
        if rloc.is_empty() {
            continue;
        }
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        extra.push((classifier, path));
    }
    let mode = ApiCheckMode::parse(api_compat);
    let (Some(mode_next), Some(baseline)) = (mode, Baseline::parse(api_baseline)) else {
        stderr_line(format_args!(
            "maven_deploy: invalid api_compat '{api_compat}' or api_baseline '{api_baseline}'"
        ));
        return 1;
    };
    if mode_next != ApiCheckMode::Off {
        let tools = (run.resolve(java_rloc), run.resolve(japicmp_rloc));
        let (Some(java), Some(japicmp)) = tools else {
            return 1;
        };
        let checked = maven_api_check(
            (&java, &japicmp),
            baseline,
            (group, artifact, version_ref),
            &jar,
            MAVEN_CENTRAL_READ_URL,
        )
        .and_then(|outcome| {
            conclude("maven_deploy", mode_next, version_ref, outcome).map_err(MavenError::ApiCheck)
        });
        if let Err(error) = checked {
            report(&error);
            return 1;
        }
    }
    let classified: Vec<(&str, &Path)> = extra
        .iter()
        .map(|pair| (pair.0, pair.1.as_path()))
        .collect();
    let files = MavenFiles {
        jar: &jar,
        pom: &pom,
        classified: &classified,
    };
    if OwnerGate::requested(env_or_empty) {
        let live = match maven_live_gate(&env_or_empty, version_ref) {
            Ok(live) => live,
            Err(error) => {
                report(&error);
                return 1;
            }
        };
        let names: Vec<&str> = classified.iter().map(|pair| pair.0).collect();
        if let Some(error) = maven_central_completeness_error(&names) {
            stderr_line(format_args!("{error}"));
            return 1;
        }
        let workdir = match tempfile_stage_dir("maven-deploy-") {
            Ok(dir) => dir,
            Err(error) => {
                stderr_line(format_args!("maven_deploy: {error}"));
                return 1;
            }
        };
        let bundle = maven_build_file_repo(
            &files,
            &workdir,
            group,
            artifact,
            version_ref,
            live.signer.as_ref(),
        )
        .and_then(|house| maven_bundle_zip(&house));
        dx_atomic_fs::discard_dir(&workdir);
        let bundle_inner = match bundle {
            Ok(bundle_next) => bundle_next,
            Err(error) => {
                stderr_line(format_args!("maven_deploy: {error}"));
                return 1;
            }
        };
        if live.unsigned {
            stdout_line(format_args!(
                "maven_deploy: unsigned staging recorded (MAVEN_ALLOW_UNSIGNED=1 with owner approval; no GPG signature attached)"
            ));
            stdout_line(format_args!(
                "maven_deploy: Central Portal validation rejects unsigned bundles"
            ));
        }
        let name = format!("{group}:{artifact}:{version_ref}");
        match http::client()
            .map_err(MavenError::HttpClient)
            .and_then(|client| {
                maven_upload_bundle(
                    &client,
                    MAVEN_PUBLISHER_URL,
                    &http::bearer_basic(&live.username, &live.password),
                    &name,
                    &bundle_inner,
                )
            }) {
            Ok(id) => {
                stdout_line(format_args!(
                    "maven_deploy: uploaded {name} to {MAVEN_PUBLISHER_URL} as deployment {id}"
                ));
                stdout_line(format_args!(
                    "maven_deploy: not published yet; validate and publish the deployment in the Central Portal"
                ));
                stdout_line(format_args!(
                    "  https://central.sonatype.com/publishing/deployments"
                ));
                return 0;
            }
            Err(error) => {
                report(&error);
                return 1;
            }
        }
    }
    let key = env_or_empty("MAVEN_GPG_KEY");
    let signer = if key.is_empty() {
        None
    } else {
        match MavenSigner::from_armored(&key, &env_or_empty("MAVEN_GPG_PASSPHRASE")) {
            Ok(signer) => Some(signer),
            Err(error) => {
                report(&error);
                return 1;
            }
        }
    };
    match maven_build_file_repo(
        &files,
        outdir,
        group,
        artifact,
        version_ref,
        signer.as_ref(),
    ) {
        Ok(house) => {
            let build_mode = deploy_build_mode();
            stdout_line(format_args!(
                "maven_deploy: staged {group}:{artifact}:{version_ref} (build_mode: {build_mode})"
            ));
            stdout_line(format_args!("  repo: {}", house.display()));
            stdout_line(format_args!("  url: file://{}", house.display()));
            stdout_line(format_args!(
                "  signed: {}",
                if signer.is_some() { "yes" } else { "no" }
            ));
            for known in MAVEN_CENTRAL_CLASSIFIERS {
                let present = classified.iter().any(|pair| pair.0 == known);
                stdout_line(format_args!(
                    "  {known}: {}",
                    if present { "yes" } else { "no" }
                ));
            }
            0
        }
        Err(error) => {
            stderr_line(format_args!("maven_deploy: {error}"));
            1
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use pgp::composed::SignedPublicKey;

    use super::*;

    use crate::resolve_runfile;
    use crate::test_support::{env_test_in_child, scratch_dir, with_env};
    use pgp::composed::{EncryptionCaps, KeyType, SecretKeyParamsBuilder, SubkeyParamsBuilder};
    use std::env;
    use std::io::Cursor;
    use std::net::TcpListener;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use std::sync::mpsc;
    use std::sync::mpsc::Receiver;
    use std::thread;
    const PASSPHRASE: &str = "maven-test-passphrase";

    const APPROVED: [(&str, &str); 3] = [
        ("MAVEN_USERNAME", "user"),
        ("MAVEN_PASSWORD", "pass"),
        ("MAVEN_PUBLISH_APPROVED", "1"),
    ];

    struct Stub {
        request: Receiver<Vec<u8>>,
        url: String,
    }

    fn maven_verify_detached(
        public_armored: &str,
        data: &[u8],
        asc: &str,
    ) -> Result<(), MavenError> {
        let (public, _) = SignedPublicKey::from_armor_single(public_armored.as_bytes())
            .map_err(MavenError::SigningKey)?;
        let (signature, _) =
            DetachedSignature::from_armor_single(asc.as_bytes()).map_err(MavenError::Signature)?;
        if signature.verify(&public, data).is_ok()
            || public
                .public_subkeys
                .iter()
                .any(|sub| signature.verify(sub, data).is_ok())
        {
            Ok(())
        } else {
            Err(MavenError::SignatureMismatch)
        }
    }

    pub(crate) fn central_pom(group: &str, artifact: &str, version: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<project xmlns=\"http://maven.apache.org/POM/4.0.0\">\n  <modelVersion>4.0.0</modelVersion>\n  <groupId>{group}</groupId>\n  <artifactId>{artifact}</artifactId>\n  <version>{version}</version>\n  <packaging>jar</packaging>\n  <name>{artifact}</name>\n  <description>Test &amp; demo.</description>\n  <url>https://example.com/{artifact}</url>\n  <licenses><license><name>MIT</name></license></licenses>\n  <developers><developer><name>dx</name></developer></developers>\n  <scm>\n    <connection>scm:git:https://example.com/{artifact}.git</connection>\n    <developerConnection>scm:git:ssh://git@example.com/{artifact}.git</developerConnection>\n    <url>https://example.com/{artifact}</url>\n  </scm>\n</project>\n"
        )
    }

    fn test_key(signing_subkey: bool) -> (String, String) {
        let mut params = SecretKeyParamsBuilder::default();
        let _unused1 = params
            .key_type(KeyType::Ed25519Legacy)
            .can_certify(true)
            .can_sign(!signing_subkey)
            .can_encrypt(EncryptionCaps::None)
            .passphrase(Some(PASSPHRASE.to_owned()))
            .primary_user_id("dx maven test <maven-test@example.invalid>".into());
        if signing_subkey {
            let mut sub = SubkeyParamsBuilder::default();
            let _unused2 = sub
                .key_type(KeyType::Ed25519Legacy)
                .can_sign(true)
                .can_encrypt(EncryptionCaps::None)
                .passphrase(Some(PASSPHRASE.to_owned()));
            let _unused3 = params.subkeys(vec![sub.build().expect("subkey params")]);
        }
        let secret = params
            .build()
            .expect("key params")
            .generate(rand::thread_rng())
            .expect("generate key");
        let public = secret.to_public_key();
        (
            secret
                .to_armored_string(ArmorOptions::default())
                .expect("armor secret"),
            public
                .to_armored_string(ArmorOptions::default())
                .expect("armor public"),
        )
    }

    fn gate_env<'input>(
        vars: &'input [(&'input str, &'input str)],
    ) -> impl Fn(&str) -> String + 'input {
        move |key: &str| {
            vars.iter()
                .find(|name_row| {
                    let (ref name, _) = **name_row;
                    *name == key
                })
                .map(|value_row| {
                    let (_, ref value) = *value_row;
                    (*value).to_owned()
                })
                .unwrap_or_default()
        }
    }

    fn gate_error(vars: &[(&str, &str)], version: &str) -> Option<String> {
        maven_live_gate(&gate_env(vars), version)
            .err()
            .map(|error| error.tool_message())
    }

    #[test]
    fn maven_live_gate_refuses_placeholder_versions() {
        for version in ["0.0.0", "v0.0.0", "0.0.0-dryrun", "v0.0.0-dryrun"] {
            let error = gate_error(&APPROVED, version).expect("placeholder refused");
            assert!(error.contains("set a real version"), "{error}");
            assert!(error.contains(version), "{error}");
        }
    }

    #[test]
    fn maven_checksums_match_known_vectors() {
        let sums = maven_checksums(b"abc");
        assert_eq!(
            sums,
            [
                ("md5", "900150983cd24fb0d6963f7d28e17f72".to_owned()),
                ("sha1", "a9993e364706816aba3e25717850c26c9cd0d89d".to_owned()),
                (
                    "sha256",
                    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_owned()
                ),
                (
                    "sha512",
                    "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn maven_bundle_writes_checksums_and_signatures() {
        let scratch = scratch_dir();
        let jar = dx_testing::env_file("MAVEN_DEMO_JAR");
        let pom = dx_testing::env_file("MAVEN_DEMO_POM");
        let jar_bytes = fs::read(&jar).expect("read jar");
        assert!(jar_bytes.starts_with(b"PK\x03\x04"), "jar is not a zip");
        let (secret, public) = test_key(true);
        let signer = MavenSigner::from_armored(&secret, PASSPHRASE).expect("signer");
        let house = maven_build_file_repo(
            &MavenFiles {
                jar: &jar,
                pom: &pom,
                classified: &[],
            },
            scratch.path(),
            "com.example",
            "maven_demo",
            "0.0.0",
            Some(&signer),
        )
        .expect("repo");
        let dir = house.join("com/example/maven_demo/0.0.0");
        for (base, src) in [
            ("maven_demo-0.0.0.jar", &jar),
            ("maven_demo-0.0.0.pom", &pom),
        ] {
            let staged = fs::read(dir.join(base)).expect("staged");
            assert_eq!(staged, fs::read(src).expect("source"), "{base}");
            for (suffix, digest) in maven_checksums(&staged) {
                let written =
                    fs::read_to_string(dir.join(format!("{base}.{suffix}"))).expect("sum");
                assert_eq!(written, digest, "{base}.{suffix}");
                assert!(
                    written
                        .chars()
                        .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
                );
            }
            let asc = fs::read_to_string(dir.join(format!("{base}.asc"))).expect("asc");
            assert!(asc.starts_with("-----BEGIN PGP SIGNATURE-----"), "{asc}");
            maven_verify_detached(&public, &staged, &asc).expect("signature verifies");
            let mut tampered = staged.clone();
            tampered[0] ^= 1;
            assert!(maven_verify_detached(&public, &tampered, &asc).is_err());
        }
        let unsigned = maven_build_file_repo(
            &MavenFiles {
                jar: &jar,
                pom: &pom,
                classified: &[],
            },
            scratch.path(),
            "com.example",
            "maven_demo",
            "0.0.0",
            None,
        )
        .expect("unsigned repo");
        assert!(
            !unsigned
                .join("com/example/maven_demo/0.0.0/maven_demo-0.0.0.jar.asc")
                .exists()
        );
    }

    #[test]
    fn maven_verify_accepts_gnupg_fixture() {
        let public =
            fs::read_to_string(dx_testing::env_file("MAVEN_GNUPG_PUBKEY")).expect("pubkey");
        let payload = fs::read(dx_testing::env_file("MAVEN_GNUPG_PAYLOAD")).expect("payload");
        let asc = fs::read_to_string(dx_testing::env_file("MAVEN_GNUPG_SIGNATURE")).expect("asc");
        maven_verify_detached(&public, &payload, &asc).expect("gnupg signature verifies");
        let mut flipped = payload;
        flipped[0] ^= 1;
        assert!(matches!(
            maven_verify_detached(&public, &flipped, &asc),
            Err(MavenError::SignatureMismatch)
        ));
    }

    #[test]
    fn maven_pom_metadata_error_reports_missing_central_fields() {
        let good = central_pom("com.example", "demo", "1.0.0");
        assert_eq!(
            maven_pom_metadata_error(good.as_bytes(), "com.example", "demo", "1.0.0"),
            None
        );
        let fixture = fs::read(dx_testing::env_file("MAVEN_DEMO_POM")).expect("pom fixture");
        assert_eq!(
            maven_pom_metadata_error(&fixture, "com.example", "maven_demo", "0.0.0"),
            None
        );
        let parent = good.replace(
            "<groupId>com.example</groupId>",
            "<parent><groupId>com.example</groupId></parent>",
        );
        assert_eq!(
            maven_pom_metadata_error(parent.as_bytes(), "com.example", "demo", "1.0.0"),
            None
        );
        for (from, field) in [
            ("<groupId>com.example</groupId>", "groupId"),
            ("<artifactId>demo</artifactId>", "artifactId"),
            ("<version>1.0.0</version>", "version"),
            ("<name>demo</name>", "name"),
            ("<description>Test &amp; demo.</description>", "description"),
            ("<url>https://example.com/demo</url>\n  <licenses>", "url"),
            ("<name>MIT</name>", "licenses/license/name"),
            (
                "<developer><name>dx</name></developer>",
                "developers/developer",
            ),
            ("<url>https://example.com/demo</url>\n  </scm>", "scm/url"),
            (
                "<connection>scm:git:https://example.com/demo.git</connection>",
                "scm/connection",
            ),
            (
                "<developerConnection>scm:git:ssh://git@example.com/demo.git</developerConnection>",
                "scm/developerConnection",
            ),
        ] {
            assert!(good.contains(from), "{from}");
            let to = if from.ends_with("<licenses>") {
                "<licenses>"
            } else if from.ends_with("</scm>") {
                "</scm>"
            } else {
                ""
            };
            let pom = good.replacen(from, to, 1);
            assert_eq!(
                maven_pom_metadata_error(pom.as_bytes(), "com.example", "demo", "1.0.0"),
                Some(format!("pom is not Central-ready: missing {field}")),
                "{field}"
            );
        }
        assert_eq!(
            maven_pom_metadata_error(good.as_bytes(), "com.other", "demo", "2.0.0"),
            Some(
                "pom is not Central-ready: groupId is 'com.example', want 'com.other'; version is '1.0.0', want '2.0.0'"
                    .to_owned()
            )
        );
        let war = good.replace("<packaging>jar</packaging>", "<packaging>war</packaging>");
        assert_eq!(
            maven_pom_metadata_error(war.as_bytes(), "com.example", "demo", "1.0.0"),
            Some("pom is not Central-ready: packaging is 'war', want jar".to_owned())
        );
        let empty = maven_pom_metadata_error(b"<project/>", "g", "a", "1").expect("empty pom");
        assert!(
            empty.contains("missing groupId") && empty.contains("developers/developer"),
            "{empty}"
        );
        assert_eq!(
            maven_pom_metadata_error(b"<settings/>", "g", "a", "1"),
            Some("pom root is <settings>, want <project>".to_owned())
        );
        assert!(maven_pom_metadata_error(b"<project><name>", "g", "a", "1").is_some());
    }

    #[test]
    fn maven_version_comes_from_the_pom() {
        let pom = central_pom("com.example", "demo", "1.2.3");
        assert_eq!(
            maven_pom_version(pom.as_bytes(), "").expect("pom version"),
            "1.2.3"
        );
        assert_eq!(
            maven_pom_version(pom.as_bytes(), "1.2.3").expect("matching version"),
            "1.2.3"
        );
        let mismatch = maven_pom_version(pom.as_bytes(), "2.0.0")
            .expect_err("mismatch")
            .to_string();
        assert!(
            mismatch.contains("pom declares version 1.2.3, BUILD declares 2.0.0"),
            "{mismatch}"
        );
        let _failure = maven_pom_version(b"<project/>", "").expect_err("expected an error");
    }

    #[test]
    fn maven_gate_rejects_snapshot_version() {
        let mut vars = APPROVED.to_vec();
        vars.push(("MAVEN_GPG_PASSPHRASE", "pw"));
        for version in ["1.0.0-SNAPSHOT", "1.0-SNAPSHOT+b5"] {
            let error = gate_error(&vars, version).expect("snapshot refused");
            assert!(error.contains("refuses -SNAPSHOT versions"), "{error}");
        }
    }

    #[test]
    fn maven_gate_rejects_missing_credentials() {
        for vars in [
            &[("MAVEN_PASSWORD", "pass"), ("MAVEN_PUBLISH_APPROVED", "1")][..],
            &[("MAVEN_USERNAME", "user"), ("MAVEN_PUBLISH_APPROVED", "1")][..],
        ] {
            let error = gate_error(vars, "1.0.0").expect("refused");
            assert!(
                error.contains("MAVEN_USERNAME") && error.contains("MAVEN_PASSWORD"),
                "{error}"
            );
        }
    }

    #[test]
    fn maven_gate_rejects_missing_approval() {
        let error = gate_error(&APPROVED[..2], "1.0.0").expect("refused");
        assert!(error.contains("MAVEN_PUBLISH_APPROVED=1"), "{error}");
    }

    #[test]
    fn maven_gate_rejects_unsigned_without_allow_and_accepts_with_allow() {
        let error = gate_error(&APPROVED, "1.0.0").expect("unsigned refused");
        assert!(
            error.contains("no MAVEN_GPG_KEY") && error.contains("MAVEN_ALLOW_UNSIGNED=1"),
            "{error}"
        );
        let mut vars = APPROVED.to_vec();
        vars.push(("MAVEN_ALLOW_UNSIGNED", "1"));
        let live = maven_live_gate(&gate_env(&vars), "1.0.0").expect("unsigned allowed");
        assert!(live.unsigned);
        assert!(live.signer.is_none());
        assert_eq!(
            (live.username.as_str(), live.password.as_str()),
            ("user", "pass")
        );
        let (secret, _) = test_key(false);
        let mut vars_next = APPROVED.to_vec();
        vars_next.push(("MAVEN_GPG_KEY", &secret));
        vars_next.push(("MAVEN_GPG_PASSPHRASE", PASSPHRASE));
        let live_checked = maven_live_gate(&gate_env(&vars_next), "1.0.0").expect("signed");
        assert!(!live_checked.unsigned);
        assert!(live_checked.signer.is_some());
    }

    #[test]
    fn maven_gate_rejects_passphrase_without_key() {
        for allow in [false, true] {
            let mut vars = APPROVED.to_vec();
            vars.push(("MAVEN_GPG_PASSPHRASE", PASSPHRASE));
            if allow {
                vars.push(("MAVEN_ALLOW_UNSIGNED", "1"));
            }
            let error = gate_error(&vars, "1.0.0").expect("refused");
            assert!(error.contains("without MAVEN_GPG_KEY"));
            assert!(!error.contains(PASSPHRASE));
        }
    }

    #[test]
    fn maven_gate_rejects_bad_key_or_passphrase() {
        let (secret, public) = test_key(true);
        for (key, passphrase, want) in [
            (
                "not a key",
                PASSPHRASE,
                "maven_deploy: MAVEN_GPG_KEY is not an armored OpenPGP secret key",
            ),
            (
                public.as_str(),
                PASSPHRASE,
                "maven_deploy: MAVEN_GPG_KEY is not an armored OpenPGP secret key",
            ),
            (
                secret.as_str(),
                "wrong-passphrase",
                "maven_deploy: MAVEN_GPG_PASSPHRASE does not unlock MAVEN_GPG_KEY",
            ),
            (
                secret.as_str(),
                "",
                "maven_deploy: MAVEN_GPG_PASSPHRASE does not unlock MAVEN_GPG_KEY",
            ),
        ] {
            let mut vars = APPROVED.to_vec();
            vars.push(("MAVEN_GPG_KEY", key));
            vars.push(("MAVEN_GPG_PASSPHRASE", passphrase));
            let error = gate_error(&vars, "1.0.0").expect("refused");
            assert!(
                error.starts_with(want) && error.ends_with("; refusing"),
                "{error}"
            );
            assert!(!error.contains(PASSPHRASE) && !error.contains("wrong-passphrase"));
            assert!(!error.contains("PGP PRIVATE KEY"));
        }
    }

    fn staged_house(scratch: &Path) -> PathBuf {
        let jar = scratch.join("maven_demo-1.0.0.jar");
        fs::write(&jar, b"maven-demo-jar-bytes").expect("write jar");
        let pom = scratch.join("maven_demo-1.0.0.pom");
        fs::write(&pom, central_pom("com.example", "maven_demo", "1.0.0")).expect("pom");
        let outdir = scratch.join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        maven_build_file_repo(
            &MavenFiles {
                jar: &jar,
                pom: &pom,
                classified: &[],
            },
            &outdir,
            "com.example",
            "maven_demo",
            "1.0.0",
            None,
        )
        .expect("repo")
    }

    #[test]
    fn maven_bundle_zip_is_deterministic_and_skips_metadata() {
        let scratch = scratch_dir();
        let house = staged_house(scratch.path());
        let first = maven_bundle_zip(&house).expect("zip");
        let second = maven_bundle_zip(&house).expect("zip again");
        assert_eq!(first, second);
        let names = dx_archive::zip_names(Cursor::new(first)).expect("names");
        let dir = "com/example/maven_demo/1.0.0/";
        let mut want = Vec::new();
        for base in ["maven_demo-1.0.0.jar", "maven_demo-1.0.0.pom"] {
            want.push(format!("{dir}{base}"));
            for suffix in ["md5", "sha1", "sha256", "sha512"] {
                want.push(format!("{dir}{base}.{suffix}"));
            }
        }
        want.sort();
        assert_eq!(names, want);
    }

    fn stub_server(status: &str, body: String) -> Stub {
        use std::io::{Read as _, Write as _};
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!(
            "http://{}/api/v1/publisher/",
            listener.local_addr().expect("addr")
        );
        let (send, request) = mpsc::channel();
        let status_owned = status.to_owned();
        drop(thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut seen = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = stream.read(&mut buf).expect("read");
                if n == 0 {
                    break;
                }
                seen.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&seen).into_owned();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text
                        .get(..end)
                        .expect("string slice within bounds")
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|value| value.trim().parse::<usize>().expect("length"))
                        })
                        .unwrap_or(0);
                    if seen.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            let reply = format!(
                "HTTP/1.1 {status_owned}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).expect("reply");
            send.send(seen).expect("send");
        }));
        Stub { request, url }
    }

    fn test_client() -> dx_http::Client {
        http::test_client()
    }

    #[test]
    fn maven_upload_posts_bundle_multipart() {
        let stub = stub_server("201 Created", "deployment-1234\n".to_owned());
        let zip = b"PK\x03\x04 bundle bytes".to_vec();
        let id = maven_upload_bundle(
            &test_client(),
            &stub.url,
            &http::bearer_basic("user", "pass"),
            "com.example:demo:1.0.0",
            &zip,
        )
        .expect("upload");
        assert_eq!(id, "deployment-1234");
        let seen = stub.request.recv().expect("request");
        let text = String::from_utf8_lossy(&seen).into_owned();
        assert!(
            text.starts_with("POST /api/v1/publisher/upload?publishingType=USER_MANAGED&name=com.example%3Ademo%3A1.0.0 HTTP/1.1\r\n"),
            "{text}"
        );
        assert!(
            text.lines()
                .any(|line| line.eq_ignore_ascii_case("authorization: Bearer dXNlcjpwYXNz"))
        );
        let boundary = text
            .lines()
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("content-type: multipart/form-data; boundary=")
                    .map(str::to_owned)
            })
            .expect("multipart content type");
        assert!(text.contains(&format!("--{boundary}\r\nContent-Disposition: form-data; name=\"bundle\"; filename=\"bundle.zip\"\r\nContent-Type: application/octet-stream\r\n\r\n")));
        assert!(seen.windows(zip.len()).any(|window| window == &*zip));
        assert!(text.ends_with(&format!("\r\n--{boundary}--\r\n")));
    }

    #[test]
    fn maven_upload_maps_401_and_403_to_bad_credentials() {
        for status in ["401 Unauthorized", "403 Forbidden"] {
            let stub = stub_server(status, "denied".to_owned());
            let bearer = http::bearer_basic("user", "s3cret-pass");
            let error = maven_upload_bundle(&test_client(), &stub.url, &bearer, "g:a:1", b"zip")
                .expect_err("refused");
            assert!(matches!(error, MavenError::BadCredentials), "{error}");
            let error_owned = error.to_string();
            assert!(
                !error_owned.contains("s3cret-pass")
                    && !error_owned.contains(bearer.get(7..).expect("string slice within bounds"))
            );
        }
    }

    #[test]
    fn maven_upload_reports_unexpected_status_with_body_excerpt() {
        let body = "x".repeat(5000);
        let stub = stub_server("400 Bad Request", body);
        let error = maven_upload_bundle(&test_client(), &stub.url, "Bearer t", "g:a:1", b"zip")
            .expect_err("rejected")
            .to_string();
        let prefix = format!(
            "upload to {}upload?publishingType=USER_MANAGED&name=g%3Aa%3A1 failed with HTTP 400: ",
            stub.url
        );
        assert_eq!(error, format!("{prefix}{}", "x".repeat(2048)));
    }

    #[test]
    fn maven_upload_reports_unreachable_host() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        drop(listener);
        let url = format!("http://{addr}/api/v1/publisher/");
        let error = maven_upload_bundle(&test_client(), &url, "Bearer t", "g:a:1", b"zip")
            .expect_err("unreachable")
            .to_string();
        assert!(
            error.starts_with(&format!("upload to {url}upload?")),
            "{error}"
        );
        assert!(!error.contains("Bearer"));
    }

    #[test]
    fn maven_local_staging_needs_no_credentials() {
        if env_test_in_child("maven::tests::maven_local_staging_needs_no_credentials") {
            return;
        }
        let outdir = scratch_dir();
        let argv = vec![
            "prog".to_owned(),
            outdir.path().to_string_lossy().into_owned(),
        ];
        let jar = env::var("MAVEN_DEMO_JAR").expect("jar rloc");
        let pom = env::var("MAVEN_DEMO_POM").expect("pom rloc");
        let cleared = [
            "DX_DEPLOY_LIVE",
            "MAVEN_PUBLISH_APPROVED",
            "MAVEN_USERNAME",
            "MAVEN_PASSWORD",
            "MAVEN_GPG_KEY",
            "MAVEN_GPG_PASSPHRASE",
            "MAVEN_ALLOW_UNSIGNED",
        ];
        let mut vars: Vec<(&str, Option<&str>)> = cleared.iter().map(|key| (*key, None)).collect();
        vars.push(("DX_BUILD_MODE", Some("dx_build_dev")));
        let run = || {
            maven_main(
                &MavenLaunch {
                    jar_rloc: &jar,
                    pom_rloc: &pom,
                    sources_rloc: "",
                    javadoc_rloc: "",
                    group: "com.example",
                    artifact: "maven_demo",
                    version: "0.0.0",
                    api_compat: "off",
                    api_baseline: "registry",
                    ..Default::default()
                },
                &argv,
            )
        };
        assert_eq!(with_env(&vars, run), 0i32);
        let dir = outdir
            .path()
            .join("maven_demo-repo/com/example/maven_demo/0.0.0");
        assert!(dir.join("maven_demo-0.0.0.jar.sha1").is_file());
        assert!(dir.join("maven_demo-0.0.0.pom.md5").is_file());
        assert!(!dir.join("maven_demo-0.0.0.jar.asc").exists());
        let (secret, public) = test_key(false);
        vars.push(("MAVEN_GPG_KEY", Some(&secret)));
        vars.push(("MAVEN_GPG_PASSPHRASE", Some(PASSPHRASE)));
        assert_eq!(with_env(&vars, run), 0i32);
        let jar_bytes = fs::read(dir.join("maven_demo-0.0.0.jar")).expect("jar");
        let asc = fs::read_to_string(dir.join("maven_demo-0.0.0.jar.asc")).expect("asc");
        maven_verify_detached(&public, &jar_bytes, &asc).expect("verifies");
        let staged: Vec<String> = fs::read_dir(&dir)
            .expect("list")
            .map(|entry| fs::read_to_string(entry.expect("entry").path()).unwrap_or_default())
            .collect();
        assert!(
            staged
                .iter()
                .all(|body| !body.contains("PRIVATE KEY") && !body.contains(PASSPHRASE))
        );
        let _unused1 = vars.pop();
        vars.push(("MAVEN_GPG_PASSPHRASE", Some("wrong")));
        assert_eq!(with_env(&vars, run), 1i32);
    }

    #[cfg(unix)]
    #[test]
    fn maven_api_compare_lists_japicmp_changes() {
        let scratch = tempfile_stage_dir("maven-api-test-").expect("scratch");
        let java = scratch.join("java");
        let log = scratch.join("args");
        dx_testing::executable_script(
            &java,
            &format!(
                "#!/bin/sh\necho \"$@\" > {}\necho '---! REMOVED METHOD: PUBLIC(-) void gone()'\nexit 1\n",
                log.display()
            ),
        );
        let japicmp = scratch.join("japicmp.jar");
        let jar = scratch.join("new.jar");
        let old_jar = scratch.join("old.jar");
        fs::write(&old_jar, b"old").expect("old jar");
        let outcome = maven_api_compare((&java, &japicmp), "1.2.0", &jar, &old_jar).expect("ran");
        assert_eq!(
            outcome,
            Outcome::Compared {
                previous: "1.2.0".to_owned(),
                changes: vec!["---! REMOVED METHOD: PUBLIC(-) void gone()".to_owned()],
            }
        );
        let logged = fs::read_to_string(&log).expect("args");
        for flag in [
            "--only-incompatible",
            "--error-on-binary-incompatibility",
            "--error-on-source-incompatibility",
            "--ignore-missing-classes",
        ] {
            assert!(logged.contains(flag), "{logged}");
        }
        dx_atomic_fs::discard_dir(&scratch);
    }

    #[test]
    fn maven_api_compare_with_real_japicmp() {
        let Some(java) = env::var("MAVEN_API_JAVA")
            .ok()
            .filter(|item| !item.is_empty())
        else {
            stdout_line(format_args!(
                "skipped: run under Bazel for the managed JDK and the japicmp pin"
            ));
            return;
        };
        let resolve = |name: &str| {
            let rloc = env::var(name).expect(name);
            resolve_runfile(&rloc).expect(name)
        };
        let java_next = java
            .split_whitespace()
            .find(|path| path.ends_with("/bin/java") || path.ends_with("/bin/java.exe"))
            .expect("the runtime lists bin/java");
        let java_checked = resolve_runfile(java_next).expect("java");
        let japicmp = resolve("JAPICMP_JAR");
        let old_jar = resolve("MAVEN_API_OLD_JAR");
        let new_jar = resolve("MAVEN_API_NEW_JAR");
        let outcome =
            maven_api_compare((&java_checked, &japicmp), "1.2.0", &new_jar, &old_jar).expect("ran");
        let fail = ApiCheckMode::Fail;
        let refused = conclude("maven_deploy", fail, "1.3.0", outcome)
            .expect_err("minor refused")
            .to_string();
        assert!(refused.contains("1.2.0 -> 1.3.0"), "{refused}");
        let outcome_next =
            maven_api_compare((&java_checked, &japicmp), "1.2.0", &new_jar, &old_jar).expect("ran");
        conclude("maven_deploy", fail, "2.0.0", outcome_next)
            .expect("a major bump allows the removal");
    }

    #[test]
    fn japicmp_changes_skip_class_headers() {
        let out = "***! MODIFIED CLASS: PUBLIC a.B\n    ---! REMOVED METHOD: PUBLIC(-) void x()\n    ***! MODIFIED METHOD: PUBLIC void y()\n";
        assert_eq!(japicmp_changes(out).len(), 2);
    }

    #[test]
    fn maven_group_path_maps_dots() {
        assert_eq!(maven_group_path("com.example.demo"), "com/example/demo");
    }

    #[test]
    fn maven_repo_builds_layout() {
        let scratch = scratch_dir();
        let jar = scratch.path().join("maven_demo-0.0.0.jar");
        fs::write(&jar, b"maven-demo-jar-bytes-v1").expect("write jar");
        let pom = scratch.path().join("maven_demo-0.0.0.pom");
        fs::write(&pom, central_pom("com.example", "maven_demo", "0.0.0")).expect("write pom");
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        let house = maven_build_file_repo(
            &MavenFiles {
                jar: &jar,
                pom: &pom,
                classified: &[],
            },
            &outdir,
            "com.example",
            "maven_demo",
            "0.0.0",
            None,
        )
        .expect("repo");
        assert!(
            house
                .join("com/example/maven_demo/0.0.0/maven_demo-0.0.0.jar")
                .is_file()
        );
        assert!(
            house
                .join("com/example/maven_demo/maven-metadata.xml")
                .is_file()
        );
    }

    #[test]
    fn maven_file_repo_rejects_empty_coordinates() {
        let scratch = scratch_dir();
        let jar = scratch.path().join("demo.jar");
        fs::write(&jar, b"jar").expect("write jar");
        let pom = scratch.path().join("demo.pom");
        fs::write(&pom, b"pom").expect("write pom");
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        for (group, artifact, version) in [("", "a", "1"), ("g", "", "1"), ("g", "a", "")] {
            let error = maven_build_file_repo(
                &MavenFiles {
                    jar: &jar,
                    pom: &pom,
                    classified: &[],
                },
                &outdir,
                group,
                artifact,
                version,
                None,
            )
            .expect_err("empty coordinate");
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn maven_file_repo_rejects_escaping_coordinates() {
        let scratch = scratch_dir();
        let jar = scratch.path().join("demo.jar");
        fs::write(&jar, b"jar").expect("write jar");
        let pom = scratch.path().join("demo.pom");
        fs::write(&pom, b"pom").expect("write pom");
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        let before = fs::read_dir(scratch.path()).expect("list").count();
        for (group, artifact, version) in [
            (".example", "a", "1"),
            ("com.", "a", "1"),
            ("com..x", "a", "1"),
            ("com/x", "a", "1"),
            ("com\\x", "a", "1"),
            ("g", ".", "1"),
            ("g", "..", "1"),
            ("g", "a/b", "1"),
            ("g", "a", "."),
            ("g", "a", ".."),
            ("g", "a", "../x"),
        ] {
            let error = maven_build_file_repo(
                &MavenFiles {
                    jar: &jar,
                    pom: &pom,
                    classified: &[],
                },
                &outdir,
                group,
                artifact,
                version,
                None,
            )
            .expect_err("escaping coordinate");
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
        assert_eq!(fs::read_dir(scratch.path()).expect("list").count(), before);
        assert_eq!(fs::read_dir(&outdir).expect("list").count(), 0);
    }

    #[test]
    fn maven_file_repo_keeps_qualified_versions() {
        let scratch = scratch_dir();
        let jar = scratch.path().join("demo.jar");
        fs::write(&jar, b"jar").expect("write jar");
        let pom = scratch.path().join("demo.pom");
        fs::write(&pom, central_pom("com.example", "demo", "1.0-SNAPSHOT+b5")).expect("write pom");
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        let house = maven_build_file_repo(
            &MavenFiles {
                jar: &jar,
                pom: &pom,
                classified: &[],
            },
            &outdir,
            "com.example",
            "demo",
            "1.0-SNAPSHOT+b5",
            None,
        )
        .expect("repo");
        let dir = house.join("com/example/demo/1.0-SNAPSHOT+b5");
        assert!(dir.join("demo-1.0-SNAPSHOT+b5.jar").is_file());
        assert!(dir.join("demo-1.0-SNAPSHOT+b5.pom.sha256").is_file());
        assert!(house.join("com/example/demo/maven-metadata.xml").is_file());
    }

    fn classified_inputs(scratch: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let jar = scratch.join("in.jar");
        fs::write(&jar, b"jar").expect("jar");
        let pom = scratch.join("in.pom");
        fs::write(&pom, central_pom("com.example", "demo", "1")).expect("pom");
        let src = scratch.join("s.jar");
        fs::write(&src, b"sources").expect("src");
        let doc = scratch.join("d.jar");
        fs::write(&doc, b"javadoc").expect("doc");
        (jar, pom, src, doc)
    }

    #[test]
    fn maven_signer_verify_rejects_a_bad_signature() {
        let scratch = scratch_dir();
        let (secret, _) = test_key(true);
        let signer = MavenSigner::from_armored(&secret, PASSPHRASE).expect("signer");
        let (other, _) = test_key(false);
        let other_checked = MavenSigner::from_armored(&other, PASSPHRASE).expect("other signer");
        let file = scratch.path().join("a.jar");
        fs::write(&file, b"payload").expect("write");
        let asc =
            fs::read_to_string(maven_sign_detached(&signer, &file).expect("sign")).expect("asc");
        signer.verify(b"payload", &asc).expect("good signature");
        assert!(signer.verify(b"tampered", &asc).is_err());
        assert!(other_checked.verify(b"payload", &asc).is_err());
        assert!(signer.verify(b"payload", "not armor").is_err());
    }

    #[test]
    fn maven_classified_jars_are_staged_checksummed_and_bundled() {
        let scratch = scratch_dir();
        let (jar, pom, src, doc) = classified_inputs(scratch.path());
        let out = scratch.path().join("out");
        fs::create_dir_all(&out).expect("out");
        let (secret, public) = test_key(true);
        let signer = MavenSigner::from_armored(&secret, PASSPHRASE).expect("signer");
        let classified = [("sources", src.as_path()), ("javadoc", doc.as_path())];
        let files = MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &classified,
        };
        let house = maven_build_file_repo(&files, &out, "com.example", "demo", "1", Some(&signer))
            .expect("repo");
        let dir = house.join("com/example/demo/1");
        for base in ["demo-1-sources.jar", "demo-1-javadoc.jar"] {
            for suffix in MAVEN_CHECKSUMS {
                assert!(
                    dir.join(format!("{base}.{suffix}")).is_file(),
                    "{base}.{suffix}"
                );
            }
            let bytes = fs::read(dir.join(base)).expect("bytes");
            let asc = fs::read_to_string(dir.join(format!("{base}.asc"))).expect("asc");
            maven_verify_detached(&public, &bytes, &asc).expect("verifies");
        }
        let first = maven_bundle_zip(&house).expect("zip");
        assert_eq!(first, maven_bundle_zip(&house).expect("zip again"));
        let names = dx_archive::zip_names(Cursor::new(first)).expect("names");
        for want in [
            "demo-1-sources.jar",
            "demo-1-javadoc.jar.asc",
            "demo-1-sources.jar.sha512",
        ] {
            assert!(
                names.iter().any(|n| n.ends_with(want)),
                "{want} in {names:?}"
            );
        }
        let classified_ref = [("javadoc", doc.as_path())];
        let files_inner = MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &classified_ref,
        };
        drop(
            maven_build_file_repo(&files_inner, &out, "com.example", "demo", "1", None)
                .expect("restage"),
        );
        assert!(!dir.join("demo-1-sources.jar").exists());
        assert!(!dir.join("demo-1-sources.jar.sha1").exists());
        assert!(!dir.join("demo-1-sources.jar.asc").exists());
        assert!(!dir.join("demo-1-javadoc.jar.asc").exists());
        assert!(dir.join("demo-1-javadoc.jar").is_file());
    }

    #[test]
    fn maven_bad_classifiers_are_rejected() {
        let scratch = scratch_dir();
        let (jar, pom, src, _) = classified_inputs(scratch.path());
        let out = scratch.path().join("out");
        fs::create_dir_all(&out).expect("out");
        for classified in [
            vec![("", src.as_path())],
            vec![("..", src.as_path())],
            vec![("a/b", src.as_path())],
            vec![("sources", src.as_path()), ("sources", src.as_path())],
        ] {
            let files = MavenFiles {
                jar: &jar,
                pom: &pom,
                classified: &classified,
            };
            let error = maven_build_file_repo(&files, &out, "com.example", "demo", "1", None)
                .expect_err("rejected");
            assert!(error.to_string().contains("classifier"), "{error}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn maven_symlinked_classified_jar_is_refused() {
        let scratch = scratch_dir();
        let (jar, pom, src, _) = classified_inputs(scratch.path());
        let out = scratch.path().join("out");
        let dir = out.join("demo-repo/com/example/demo/1");
        fs::create_dir_all(&dir).expect("dir");
        let victim = scratch.path().join("victim");
        fs::write(&victim, b"keep").expect("victim");
        symlink(&victim, dir.join("demo-1-sources.jar")).expect("link");
        let classified = [("sources", src.as_path())];
        let files = MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &classified,
        };
        let error = maven_build_file_repo(&files, &out, "com.example", "demo", "1", None)
            .expect_err("symlink");
        assert!(error.to_string().contains("refusing symlink"), "{error}");
        assert_eq!(fs::read(&victim).expect("read"), b"keep");
        let files_next = MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &[],
        };
        let _failure = maven_build_file_repo(&files_next, &out, "com.example", "demo", "1", None)
            .expect_err("expected an error");
    }

    #[test]
    fn maven_central_completeness_cases() {
        assert_eq!(
            maven_central_completeness_error(&["javadoc", "sources"]),
            None
        );
        let one = maven_central_completeness_error(&["sources"]).expect("error");
        assert!(one.contains("missing: javadoc"), "{one}");
        let both = maven_central_completeness_error(&[]).expect("error");
        assert!(both.contains("missing: sources, javadoc"), "{both}");
    }

    #[cfg(unix)]
    #[test]
    fn maven_file_repo_rejects_symlinked_parents() {
        let scratch = scratch_dir();
        let jar = scratch.path().join("demo.jar");
        fs::write(&jar, b"jar").expect("write jar");
        let pom = scratch.path().join("demo.pom");
        fs::write(&pom, b"pom").expect("write pom");
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        let outside = scratch.path().join("outside");
        fs::create_dir_all(&outside).expect("outside");
        fs::write(outside.join("sentinel"), b"keep").expect("sentinel");
        symlink(&outside, outdir.join("demo-repo")).expect("link");
        let error = maven_build_file_repo(
            &MavenFiles {
                jar: &jar,
                pom: &pom,
                classified: &[],
            },
            &outdir,
            "com.example",
            "demo",
            "1",
            None,
        )
        .expect_err("symlinked repo");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(fs::read_dir(&outside).expect("list").count(), 1);
        assert_eq!(fs::read(outside.join("sentinel")).expect("read"), b"keep");
    }
}
