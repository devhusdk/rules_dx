mod apply;
mod editor;
mod merge;
mod plan;
mod workflow;

#[cfg(test)]
mod tests;

pub(crate) use apply::scaffold_dest_within_root;
pub use apply::{apply_scaffold, owned_file_drift, preflight_destinations, refresh_scaffold};
pub use merge::is_dx_bazel_pin;
pub(crate) use merge::is_older_dx_bazel_pin;
pub use plan::{
    GITHUB_SETTINGS_STEPS, bazelignore_covers_dx, plan_init_files, plan_init_files_at,
    render_consumer_module_setup,
};
pub use workflow::{
    CONSUMER_WORKFLOW_PIN, CiProvider, render_consumer_caller, render_gitlab_caller,
};

#[cfg(test)]
use crate::AdoptError;
use crate::Ownership;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileKind {
    BazelPin,
    Bazelignore,
    CiPin(&'static str),
    DevcontainerPins,
    Generated,
    GitlabPin,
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
    ownership
        .header(path, None)
        .map_or_else(|| body.to_owned(), |header| format!("{header}\n{body}"))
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
