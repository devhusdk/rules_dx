mod bazelrc;
mod build_files;
mod labels;
mod module_roots;
mod scripts;
mod source;

pub(crate) use bazelrc::bazelrc_flag_names;
pub use bazelrc::{bazelrc_flag_labels, bazelrc_flag_targets};
pub use build_files::{ForeignLabels, build_file_labels};
pub use scripts::script_labels;
pub use source::{is_racy, walk_workspace};

#[cfg(test)]
mod tests;
