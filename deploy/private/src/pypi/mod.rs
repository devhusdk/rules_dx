use crate::run::OwnerGate;

mod api_check;
mod auth;
mod deploy;
mod error;
#[cfg(test)]
mod tests;
mod upload;
mod wheel;

pub use api_check::PypiApiCheck;
#[cfg(test)]
pub(crate) use deploy::pypi_main;
pub(crate) use deploy::pypi_main_checked;

pub(crate) const PYPI_GATE: OwnerGate = OwnerGate {
    tool: "pypi_deploy",
    action: "upload",
    credentials: &[],
    approved: "PYPI_PUBLISH_APPROVED",
};
