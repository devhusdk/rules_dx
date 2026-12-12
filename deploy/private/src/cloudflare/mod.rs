mod deploy;
mod error;
mod identity;
mod invoke;
mod scan;
#[cfg(test)]
mod tests;
mod verify;
mod wrangler;

pub(crate) use invoke::cloudflare_pages_main;
pub use verify::cloudflare_pages_verify_main;

use std::path::PathBuf;

pub(crate) struct PagesLaunch<'src> {
    pub(crate) account_id: &'src str,
    pub(crate) branch: &'src str,
    pub(crate) deploy_name: &'src str,
    pub(crate) production_branch: &'src str,
    pub(crate) project: &'src str,
    pub(crate) site_rloc: &'src str,
    pub(crate) wrangler_rloc: &'src str,
}

pub(crate) struct PagesEnv {
    pub(crate) account_id: Option<String>,
    pub(crate) build_mode: String,
    pub(crate) passthrough: Vec<(String, String)>,
    pub(crate) token: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PagesFile {
    pub(crate) path: String,
    pub(crate) size: u64,
    pub(crate) source: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PagesDeployment {
    pub(crate) environment: String,
    pub(crate) id: String,
    pub(crate) url: String,
}
