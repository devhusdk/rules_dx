use super::{BIN, FILE, assert_argv};
use crate::commands::{
    GOOGLE_JAVA_FORMAT_CHECK_ARGS, Invocation, KEEP_SORTED_CHECK_ARGS, KEEP_SORTED_FIX_ARGS,
    NOTEBOOK_OUTPUTS_CHECK_ARGS, NOTEBOOK_OUTPUTS_FIX_ARGS, RUBOCOP_ARGS, google_java_format_check,
    keep_sorted_check, keep_sorted_fix, notebook_outputs_check, notebook_outputs_fix,
    rubocop_check,
};
use std::path::Path;

#[test]
fn fixed_args_match_recorded_invocations() {
    let file = Path::new(FILE);
    let cases: &[(&[&str], Invocation)] = &[
        (
            GOOGLE_JAVA_FORMAT_CHECK_ARGS,
            google_java_format_check(Path::new(BIN), &[file]),
        ),
        (RUBOCOP_ARGS, rubocop_check(Path::new(BIN), &[file], None)),
        (
            KEEP_SORTED_CHECK_ARGS,
            keep_sorted_check(Path::new(BIN), &[file]),
        ),
        (
            KEEP_SORTED_FIX_ARGS,
            keep_sorted_fix(Path::new(BIN), &[file]),
        ),
        (
            NOTEBOOK_OUTPUTS_CHECK_ARGS,
            notebook_outputs_check(Path::new(BIN), &[file]),
        ),
        (
            NOTEBOOK_OUTPUTS_FIX_ARGS,
            notebook_outputs_fix(Path::new(BIN), &[file]),
        ),
    ];
    for entry in cases {
        let args = &entry.0;
        let invocation = &entry.1;
        assert_argv(invocation, args, &[]);
        assert_eq!(invocation.cwd_rel, "");
    }
}
