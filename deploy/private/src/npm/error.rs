use super::manifest_name;
use crate::api_compat::{ApiCheckError, Baseline};
use core::error::Error;
use core::fmt;
use dx_process_core::capture::RunError;
use std::io;
use std::path::Path;

#[derive(Debug)]
pub(crate) enum NpmError {
    ApiCheck(ApiCheckError),
    ApiExtractorFailed { exit: String, stdout: String },
    ApiExtractorRun(RunError),
    Extract(io::Error),
    ManifestJson(serde_json::Error),
    ManifestRead(io::Error),
    NoReport,
    ReadReport(io::Error),
    ReportDir(io::Error),
    TempDir(io::Error),
    WriteConfig(io::Error),
}

pub(crate) struct NpmApiCheck<'input> {
    pub(crate) api_extractor: &'input Path,
    pub(crate) baseline: Baseline,
    pub(crate) registry: &'input str,
}

pub(crate) struct NpmApiSettings<'input> {
    pub(crate) api_baseline: &'input str,
    pub(crate) api_compat: &'input str,
    pub(crate) api_extractor_rloc: &'input str,
    pub(crate) node_rloc: &'input str,
    pub(crate) npm_cli_rloc: &'input str,
}

impl fmt::Display for NpmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::TempDir(ref source) | Self::Extract(ref source) => {
                write!(f, "npm_deploy: {source}")
            }
            Self::ManifestRead(ref source) => {
                write!(f, "npm_deploy: {}: {source}", manifest_name())
            }
            Self::ManifestJson(ref source) => {
                write!(f, "npm_deploy: {}: {source}", manifest_name())
            }
            Self::WriteConfig(ref source) | Self::ReadReport(ref source) => {
                write!(f, "npm_deploy: api compat: {source}")
            }
            Self::ApiExtractorRun(ref source) => {
                write!(f, "npm_deploy: api compat: api-extractor: {source}")
            }
            Self::ApiExtractorFailed {
                ref exit,
                ref stdout,
            } => write!(
                f,
                "npm_deploy: api compat: api-extractor failed with {exit}: {stdout}"
            ),
            Self::ReportDir(ref source) => write!(
                f,
                "npm_deploy: api compat: api-extractor wrote no report: {source}"
            ),
            Self::NoReport => f.write_str("npm_deploy: api compat: api-extractor wrote no report"),
            Self::ApiCheck(ref source) => write!(f, "{source}"),
        }
    }
}

impl Error for NpmError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::TempDir(ref source)
            | Self::Extract(ref source)
            | Self::ManifestRead(ref source)
            | Self::WriteConfig(ref source)
            | Self::ReportDir(ref source)
            | Self::ReadReport(ref source) => Some(source),
            Self::ManifestJson(ref source) => Some(source),
            Self::ApiExtractorRun(ref source) => Some(source),
            Self::ApiCheck(ref source) => Some(source),
            Self::ApiExtractorFailed {
                exit: ref _exit,
                stdout: ref _stdout,
            } => None,
            Self::NoReport => None,
        }
    }
}
