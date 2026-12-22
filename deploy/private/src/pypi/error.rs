use crate::api_compat::ApiCheckError;
use alloc::string::FromUtf8Error;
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

#[derive(Debug, thiserror::Error)]
pub(crate) enum PypiError {
    #[error("{0}")]
    ApiCheck(#[source] ApiCheckError),
    #[error("{0}")]
    Basename(#[source] io::Error),
    #[error("wheel {name} ships build-only file {path}")]
    BuildOnlyFile { name: String, path: String },
    #[error("cannot stage {}: {source}", .path.display())]
    Copy { path: PathBuf, source: io::Error },
    #[error(
        "PyPI trusted publishing does not accept a reusable workflow from another repository ({workflow_ref}); set PYPI_API_TOKEN or publish from a workflow in {repository}"
    )]
    CrossRepo {
        workflow_ref: String,
        repository: String,
    },
    #[error("token exchange failed: {0}")]
    Exchange(#[source] dx_http::Error),
    #[error("token exchange failed with HTTP {status}: {detail}")]
    ExchangeRefused { status: u16, detail: String },
    #[error("griffe: {0}")]
    Griffe(#[source] RunError),
    #[error("{0}")]
    HttpClient(#[source] dx_http::Error),
    #[error("CI identity token response has no value")]
    IdentityNoValue,
    #[error("CI identity token request failed: {0}")]
    IdentityRequest(#[source] dx_http::Error),
    #[error("invalid api_baseline '{0}'")]
    InvalidBaseline(String),
    #[error("invalid distribution name or version in {0:?}")]
    InvalidIdentity(String),
    #[error("invalid sdist filename {0:?}: want name-version.tar.gz")]
    InvalidSdistName(String),
    #[error("invalid wheel filename {0:?}: want name-version-python-abi-platform.whl")]
    InvalidWheelName(String),
    #[error("cannot read {member} in wheel {name}: {source}")]
    MemberUtf8 {
        member: String,
        name: String,
        source: FromUtf8Error,
    },
    #[error(
        "live upload needs PYPI_API_TOKEN or a trusted-publisher identity (ACTIONS_ID_TOKEN_REQUEST_URL and ACTIONS_ID_TOKEN_REQUEST_TOKEN); refusing"
    )]
    MissingCredentials,
    #[error("cannot read {member} in wheel {name}: no such member")]
    MissingMember { member: String, name: String },
    #[error("wheel {name} is tagged none-any but contains {path}")]
    NativeInNoneAny { name: String, path: String },
    #[error("pypi-attestations wrote no {}", .0.display())]
    NoAttestation(PathBuf),
    #[error("wheel {0} has no .dist-info/RECORD")]
    NoRecord(String),
    #[error("trusted publishing is not available for {0}; set PYPI_API_TOKEN")]
    NoTrustedPublishing(String),
    #[error("wheel {name} is not a zip file: {source}")]
    NotZip { name: String, source: io::Error },
    #[error("cannot open wheel {name}: {source}")]
    OpenWheel { name: String, source: io::Error },
    #[error("wheel {} is {} {} but sdist {} is {} {}", .0.wheel, .0.project, .0.version, .0.sdist, .0.sdist_project, .0.sdist_version)]
    PairMismatch(Box<PairMismatch>),
    #[error("wheel {0} has a platform tag but its WHEEL file says Root-Is-Purelib: true")]
    PurelibWithPlatform(String),
    #[error("cannot read {member} in wheel {name}: {source}")]
    ReadMember {
        member: String,
        name: String,
        source: io::Error,
    },
    #[error("pypi-attestations sign failed with {0}")]
    SignFailed(String),
    #[error("{0}")]
    SignRun(#[source] RunError),
    #[error("wheel {name} is named {tag} but its WHEEL file does not list that tag")]
    TagNotListed { name: String, tag: String },
    #[error("{0}")]
    TempDir(#[source] io::Error),
    #[error("unsupported artifact {0:?}: want a .whl or .tar.gz")]
    UnsupportedArtifact(String),
    #[error("{0}")]
    Wheelhouse(#[source] PathIoError),
    #[error("wheel {name} is tagged {abi} but contains {path} built for {built}")]
    WrongAbi {
        name: String,
        abi: String,
        path: String,
        built: String,
    },
    #[error("wheel {name} is tagged {platforms} but contains {path}")]
    WrongPlatform {
        name: String,
        platforms: String,
        path: String,
    },
}
