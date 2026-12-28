use super::manifest_name;
use std::io;

#[derive(Debug, thiserror::Error)]
pub(crate) enum NpmError {
    #[error("npm_deploy: {}: {}", manifest_name(), .0)]
    ManifestJson(#[source] serde_json::Error),
    #[error("npm_deploy: {}: {}", manifest_name(), .0)]
    ManifestRead(#[source] io::Error),
}

#[derive(Default)]
pub(crate) struct NpmToolchain<'input> {
    pub(crate) node_rloc: &'input str,
    pub(crate) npm_cli_rloc: &'input str,
}
