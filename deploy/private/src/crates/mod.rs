use crate::run::OwnerGate;
use dx_ecosystems::Ecosystem;

mod api_check;
mod cargo;
mod deploy;
mod error;
mod manifest;
mod registry;
#[cfg(test)]
mod tests;
mod vendor;

#[cfg(test)]
pub(crate) use deploy::crates_main;
pub(crate) use deploy::{CratesApiCheck, crates_main_checked};
pub(crate) use error::CratesError;
pub(crate) use manifest::crates_version;
pub(crate) use registry::{CRATES_DL, CRATES_INDEX, fetch_published_crate};

pub(crate) const CRATES_GATE: OwnerGate = OwnerGate {
    tool: "crates_deploy",
    action: "publish",
    credentials: &["CRATES_API_TOKEN"],
    approved: "CRATES_PUBLISH_APPROVED",
};

fn manifest_name() -> &'static str {
    Ecosystem::Cargo.manifest_name()
}
