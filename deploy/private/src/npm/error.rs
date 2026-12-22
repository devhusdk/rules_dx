use super::manifest_name;
use crate::api_compat::{ApiCheckError, Baseline};
use dx_process_core::capture::RunError;
use std::io;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub(crate) enum NpmError {
    #[error("{0}")]
    ApiCheck(#[source] ApiCheckError),
    #[error("npm_deploy: api compat: api-extractor failed with {exit}: {stdout}")]
    ApiExtractorFailed { exit: String, stdout: String },
    #[error("npm_deploy: api compat: api-extractor: {0}")]
    ApiExtractorRun(#[source] RunError),
    #[error("npm_deploy: {0}")]
    Extract(#[source] io::Error),
    #[error("npm_deploy: {}: {}", manifest_name(), .0)]
    ManifestJson(#[source] serde_json::Error),
    #[error("npm_deploy: {}: {}", manifest_name(), .0)]
    ManifestRead(#[source] io::Error),
    #[error("npm_deploy: api compat: api-extractor wrote no report")]
    NoReport,
    #[error("npm_deploy: api compat: {0}")]
    ReadReport(#[source] io::Error),
    #[error("npm_deploy: api compat: api-extractor wrote no report: {0}")]
    ReportDir(#[source] io::Error),
    #[error("npm_deploy: {0}")]
    TempDir(#[source] io::Error),
    #[error("npm_deploy: api compat: {0}")]
    WriteConfig(#[source] io::Error),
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
