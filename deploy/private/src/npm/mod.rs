use dx_ecosystems::Ecosystem;

mod deploy;
mod error;
mod pack;
mod policy;
mod publish;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use deploy::npm_deploy_main;
pub(crate) use deploy::npm_deploy_main_checked;
pub(crate) use error::NpmToolchain;
pub use pack::npm_pack_main;
#[cfg(test)]
pub(crate) use publish::NPM_GATE;

fn manifest_name() -> &'static str {
    Ecosystem::Npm.manifest_name()
}
