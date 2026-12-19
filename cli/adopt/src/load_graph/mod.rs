mod bazelrc;
mod build_files;
mod labels;
mod module_roots;
mod source;

pub use bazelrc::bazelrc_flag_targets;
pub use build_files::build_file_labels;
pub use source::{is_ignored, is_racy, read_bazelignore, walk_workspace};

#[cfg(test)]
mod tests;
