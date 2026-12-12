use crate::api_compat::ApiCheckError;
use alloc::fmt;
use alloc::string::FromUtf8Error;
use core::error::Error;
use dx_atomic_fs::path_io::PathIoError;
use dx_process_core::capture::RunError;
use std::io;
use std::path::PathBuf;

#[derive(Debug)]
pub(crate) struct PairMismatch {
    pub(super) project: String,
    pub(super) sdist: String,
    pub(super) sdist_project: String,
    pub(super) sdist_version: String,
    pub(super) version: String,
    pub(super) wheel: String,
}

#[derive(Debug)]
pub(crate) enum PypiError {
    ApiCheck(ApiCheckError),
    Basename(io::Error),
    BuildOnlyFile {
        name: String,
        path: String,
    },
    Copy {
        path: PathBuf,
        source: io::Error,
    },
    CrossRepo {
        workflow_ref: String,
        repository: String,
    },
    Exchange(dx_http::Error),
    ExchangeRefused {
        status: u16,
        detail: String,
    },
    Griffe(RunError),
    HttpClient(dx_http::Error),
    IdentityNoValue,
    IdentityRequest(dx_http::Error),
    InvalidBaseline(String),
    InvalidIdentity(String),
    InvalidSdistName(String),
    InvalidWheelName(String),
    MemberUtf8 {
        member: String,
        name: String,
        source: FromUtf8Error,
    },
    MissingCredentials,
    MissingMember {
        member: String,
        name: String,
    },
    NativeInNoneAny {
        name: String,
        path: String,
    },
    NoAttestation(PathBuf),
    NoRecord(String),
    NoTrustedPublishing(String),
    NotZip {
        name: String,
        source: io::Error,
    },
    OpenWheel {
        name: String,
        source: io::Error,
    },
    PairMismatch(Box<PairMismatch>),
    PurelibWithPlatform(String),
    ReadMember {
        member: String,
        name: String,
        source: io::Error,
    },
    SignFailed(String),
    SignRun(RunError),
    TagNotListed {
        name: String,
        tag: String,
    },
    TempDir(io::Error),
    UnsupportedArtifact(String),
    Wheelhouse(PathIoError),
    WrongAbi {
        name: String,
        abi: String,
        path: String,
        built: String,
    },
    WrongPlatform {
        name: String,
        platforms: String,
        path: String,
    },
}

impl fmt::Display for PypiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidWheelName(ref base) => write!(
                f,
                "invalid wheel filename {base:?}: want name-version-python-abi-platform.whl"
            ),
            Self::InvalidSdistName(ref base) => {
                write!(
                    f,
                    "invalid sdist filename {base:?}: want name-version.tar.gz"
                )
            }
            Self::UnsupportedArtifact(ref base) => {
                write!(f, "unsupported artifact {base:?}: want a .whl or .tar.gz")
            }
            Self::InvalidIdentity(ref base) => {
                write!(f, "invalid distribution name or version in {base:?}")
            }
            Self::Basename(ref source) | Self::TempDir(ref source) => write!(f, "{source}"),
            Self::OpenWheel {
                ref name,
                ref source,
            } => write!(f, "cannot open wheel {name}: {source}"),
            Self::NotZip {
                ref name,
                ref source,
            } => {
                write!(f, "wheel {name} is not a zip file: {source}")
            }
            Self::NoRecord(ref name) => write!(f, "wheel {name} has no .dist-info/RECORD"),
            Self::ReadMember {
                ref member,
                ref name,
                ref source,
            } => write!(f, "cannot read {member} in wheel {name}: {source}"),
            Self::MissingMember {
                ref member,
                ref name,
            } => {
                write!(f, "cannot read {member} in wheel {name}: no such member")
            }
            Self::MemberUtf8 {
                ref member,
                ref name,
                ref source,
            } => write!(f, "cannot read {member} in wheel {name}: {source}"),
            Self::NativeInNoneAny { ref name, ref path } => {
                write!(f, "wheel {name} is tagged none-any but contains {path}")
            }
            Self::BuildOnlyFile { ref name, ref path } => {
                write!(f, "wheel {name} ships build-only file {path}")
            }
            Self::TagNotListed { ref name, ref tag } => write!(
                f,
                "wheel {name} is named {tag} but its WHEEL file does not list that tag"
            ),
            Self::PurelibWithPlatform(ref name) => write!(
                f,
                "wheel {name} has a platform tag but its WHEEL file says Root-Is-Purelib: true"
            ),
            Self::WrongPlatform {
                ref name,
                ref platforms,
                ref path,
            } => write!(f, "wheel {name} is tagged {platforms} but contains {path}"),
            Self::WrongAbi {
                ref name,
                ref abi,
                ref path,
                ref built,
            } => write!(
                f,
                "wheel {name} is tagged {abi} but contains {path} built for {built}"
            ),
            Self::PairMismatch(ref pair) => write!(
                f,
                "wheel {} is {} {} but sdist {} is {} {}",
                pair.wheel,
                pair.project,
                pair.version,
                pair.sdist,
                pair.sdist_project,
                pair.sdist_version
            ),
            Self::Wheelhouse(ref source) => write!(f, "{source}"),
            Self::Copy {
                ref path,
                ref source,
            } => {
                write!(f, "cannot stage {}: {source}", path.display())
            }
            Self::NoTrustedPublishing(ref url) => write!(
                f,
                "trusted publishing is not available for {url}; set PYPI_API_TOKEN"
            ),
            Self::HttpClient(ref source) => write!(f, "{source}"),
            Self::IdentityRequest(ref source) => {
                write!(f, "CI identity token request failed: {source}")
            }
            Self::IdentityNoValue => f.write_str("CI identity token response has no value"),
            Self::CrossRepo {
                ref workflow_ref,
                ref repository,
            } => write!(
                f,
                "PyPI trusted publishing does not accept a reusable workflow from another \
                 repository ({workflow_ref}); set PYPI_API_TOKEN or publish from a workflow in {repository}"
            ),
            Self::Exchange(ref source) => write!(f, "token exchange failed: {source}"),
            Self::ExchangeRefused {
                ref status,
                ref detail,
            } => {
                write!(f, "token exchange failed with HTTP {status}: {detail}")
            }
            Self::MissingCredentials => f.write_str(
                "live upload needs PYPI_API_TOKEN or a trusted-publisher identity \
                 (ACTIONS_ID_TOKEN_REQUEST_URL and ACTIONS_ID_TOKEN_REQUEST_TOKEN); refusing",
            ),
            Self::SignRun(ref source) => write!(f, "{source}"),
            Self::SignFailed(ref exit) => write!(f, "pypi-attestations sign failed with {exit}"),
            Self::NoAttestation(ref path) => {
                write!(f, "pypi-attestations wrote no {}", path.display())
            }
            Self::InvalidBaseline(ref baseline) => write!(f, "invalid api_baseline '{baseline}'"),
            Self::Griffe(ref source) => write!(f, "griffe: {source}"),
            Self::ApiCheck(ref source) => write!(f, "{source}"),
        }
    }
}

impl Error for PypiError {
    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Basename(ref source)
            | Self::OpenWheel { ref source, .. }
            | Self::NotZip { ref source, .. }
            | Self::ReadMember { ref source, .. }
            | Self::Copy { ref source, .. }
            | Self::TempDir(ref source) => Some(source),
            Self::MemberUtf8 { ref source, .. } => Some(source),
            Self::Wheelhouse(ref source) => Some(source),
            Self::HttpClient(ref source)
            | Self::IdentityRequest(ref source)
            | Self::Exchange(ref source) => Some(source),
            Self::SignRun(ref source) | Self::Griffe(ref source) => Some(source),
            Self::ApiCheck(ref source) => Some(source),
            Self::InvalidWheelName(_)
            | Self::InvalidSdistName(_)
            | Self::UnsupportedArtifact(_)
            | Self::InvalidIdentity(_)
            | Self::NoRecord(_)
            | Self::MissingMember { .. }
            | Self::NativeInNoneAny { .. }
            | Self::BuildOnlyFile { .. }
            | Self::TagNotListed { .. }
            | Self::PurelibWithPlatform(_)
            | Self::WrongPlatform { .. }
            | Self::WrongAbi { .. }
            | Self::PairMismatch(_)
            | Self::NoTrustedPublishing(_)
            | Self::IdentityNoValue
            | Self::CrossRepo { .. }
            | Self::ExchangeRefused { .. }
            | Self::MissingCredentials
            | Self::SignFailed(_)
            | Self::NoAttestation(_)
            | Self::InvalidBaseline(_) => None,
        }
    }
}
