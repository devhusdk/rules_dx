use super::{Invocation, Path, assemble, fixed, optional_flag};

pub(super) const KEEP_SORTED_CHECK_ARGS: &[&str] = &["--mode", "lint"];

pub(super) const KEEP_SORTED_FIX_ARGS: &[&str] = &["--mode", "fix"];

const TYPOS_CHECK_ARGS: &[&str] = &["--isolated", "--force-exclude", "--format", "json", "--"];

const TYPOS_FIX_ARGS: &[&str] = &[
    "--isolated",
    "--force-exclude",
    "--write-changes",
    "--no-check-filenames",
    "--format",
    "silent",
    "--",
];

const AST_GREP_CHECK_ARGS: &[&str] = &["--format", "sarif", "--"];

pub const AST_GREP_GLOBS: &str = r#"{"ruleDirs": [], "languageGlobs": {"python": ["BUILD", "**/BUILD", "WORKSPACE", "**/WORKSPACE"]}}"#;

pub(super) const NOTEBOOK_OUTPUTS_CHECK_ARGS: &[&str] = &["outputs"];

pub(super) const NOTEBOOK_OUTPUTS_FIX_ARGS: &[&str] = &["outputs", "--fix"];

#[must_use]
pub fn ast_grep_check(binary: &Path, files: &[&Path], rules: &Path, globs: &Path) -> Invocation {
    let mut head = vec![binary.as_os_str().to_owned(), "scan".into()];
    head.extend(["--config".into(), globs.as_os_str().to_owned()]);
    head.extend(["--rule".into(), rules.as_os_str().to_owned()]);
    head.extend(AST_GREP_CHECK_ARGS.iter().map(Into::into));
    assemble(binary, head, files, "")
}

#[must_use]
pub fn keep_sorted_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, KEEP_SORTED_CHECK_ARGS, files, "")
}

#[must_use]
pub fn typos_check(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(binary, &[], "--config", config, TYPOS_CHECK_ARGS, files, "")
}

#[must_use]
pub fn typos_fix(binary: &Path, files: &[&Path], config: Option<&Path>) -> Invocation {
    optional_flag(binary, &[], "--config", config, TYPOS_FIX_ARGS, files, "")
}

#[must_use]
pub fn notebook_outputs_check(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, NOTEBOOK_OUTPUTS_CHECK_ARGS, files, "")
}

#[must_use]
pub fn notebook_outputs_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, NOTEBOOK_OUTPUTS_FIX_ARGS, files, "")
}

#[must_use]
pub fn keep_sorted_fix(binary: &Path, files: &[&Path]) -> Invocation {
    fixed(binary, KEEP_SORTED_FIX_ARGS, files, "")
}
