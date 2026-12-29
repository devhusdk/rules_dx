mod apply;
mod editor;
mod merge;
mod plan;
mod workflow;

#[cfg(test)]
mod tests;

pub use apply::{apply_scaffold, owned_file_drift, preflight_destinations, refresh_scaffold};
pub(crate) use apply::{scaffold_dest_within_root, write_target};
pub use merge::is_dx_bazel_pin;
pub(crate) use merge::is_older_dx_bazel_pin;
pub use plan::{
    Deployments, GITHUB_SETTINGS_STEPS, RELEASE_CALLER, plan_init_files, plan_init_files_at,
};
pub use workflow::{CONSUMER_WORKFLOW_PIN, CiProvider, guessed_branch, render_consumer_caller};

#[cfg(test)]
use crate::AdoptError;
use crate::Ownership;
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileKind {
    BazelPin,
    CiPin(&'static str),
    DevcontainerPins,
    Generated,
    GitlabPin,
    RepoBazel,
    WriteOnce,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScaffoldFile {
    pub content: String,
    pub kind: FileKind,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    pub refused: Vec<String>,
    pub wrote: Vec<String>,
}

#[inline]
pub(crate) fn with_header(ownership: Ownership, path: &str, body: &str) -> String {
    let start = if is_yaml(path) { "---\n" } else { "" };
    let body = body.strip_prefix(start).unwrap_or(body);
    ownership.header(path, None).map_or_else(
        || format!("{start}{body}"),
        |header| format!("{start}{header}\n{body}"),
    )
}

fn is_yaml(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "yml" || extension == "yaml")
}

#[cfg(test)]
#[inline]
pub(crate) fn entries(
    run: impl FnOnce(&mut Applied) -> Result<(), AdoptError>,
) -> Result<Vec<String>, AdoptError> {
    let mut applied = Applied::default();
    run(&mut applied)?;
    let mut lines = applied.wrote;
    lines.extend(
        applied
            .refused
            .into_iter()
            .map(|path| format!("refused:{path}")),
    );
    Ok(lines)
}
