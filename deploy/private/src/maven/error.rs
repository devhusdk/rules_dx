use crate::api_compat::ApiCheckError;
use crate::run::Refusal;
use core::error::Error;
use core::fmt;
use core::str::Utf8Error;
use dx_atomic_fs::path_io::PathIoError;
use dx_process_core::capture::RunError;
use pgp::errors::Error as PgpError;
use std::io;

#[derive(Debug)]
#[non_exhaustive]
pub(crate) enum MavenError {
    ApiCheck(ApiCheckError),
    BadCredentials,
    HttpClient(dx_http::Error),
    Japicmp(RunError),
    NoDeploymentId(String),
    NoUsableSubkey,
    Passphrase(PgpError),
    PassphraseWithoutKey,
    PomEntity(String),
    PomNoProject,
    PomRoot(String),
    PomText(quick_xml::Error),
    PomUtf8(Utf8Error),
    PomXml(quick_xml::Error),
    ReadPom(PathIoError),
    Refused(Refusal),
    Signature(PgpError),
    SignatureMismatch,
    SigningKey(PgpError),
    Snapshot,
    TempDir(io::Error),
    Unsigned,
    Upload {
        url: String,
        source: dx_http::Error,
    },
    UploadFailed {
        url: String,
        status: u16,
        text: String,
    },
}

impl MavenError {
    pub(super) fn tool_message(&self) -> String {
        match *self {
            Self::Refused(_) | Self::ApiCheck(_) => self.to_string(),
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
            | Self::NoUsableSubkey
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
            Self::Refused(ref source) => write!(f, "{source}"),
            Self::SigningKey(ref source) => write!(
                f,
                "MAVEN_GPG_KEY is not an armored OpenPGP secret key ({source}); refusing"
            ),
            Self::Passphrase(ref source) => write!(
                f,
                "MAVEN_GPG_PASSPHRASE does not unlock MAVEN_GPG_KEY ({source}); refusing"
            ),
            Self::NoUsableSubkey => f.write_str(
                "every signing subkey of MAVEN_GPG_KEY is expired or revoked; refusing",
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
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::PomUtf8(ref source) => Some(source),
            Self::PomXml(ref source) | Self::PomText(ref source) => Some(source),
            Self::ReadPom(ref source) => Some(source),
            Self::Refused(ref source) => Some(source),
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
            | Self::SignatureMismatch
            | Self::Snapshot
            | Self::PassphraseWithoutKey
            | Self::Unsigned
            | Self::NoDeploymentId(_)
            | Self::NoUsableSubkey
            | Self::BadCredentials => None,
            Self::UploadFailed {
                url: ref _url,
                status: ref _status,
                text: ref _text,
            } => None,
        }
    }
}
