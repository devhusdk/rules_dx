use std::path::Path;

use crate::commands::Invocation;

mod batching;
mod file_family_formats;
mod file_family_lints;
mod fixed_args;
mod language_tools;
mod schema_and_infra_tools;

const BIN: &str = "/scratch/bin/tool";
const FILE: &str = "/scratch/src/main.rs";

fn argv_strings(invocation: &Invocation) -> Vec<String> {
    invocation
        .argv
        .iter()
        .map(|arg| dx_path_core::posix(Path::new(arg)))
        .collect()
}

fn assert_argv(invocation: &Invocation, flags: &[&str], pairs: &[(&str, &str)]) {
    let argv = argv_strings(invocation);
    for flag in flags {
        assert!(argv.iter().any(|arg| arg == flag), "{flag} in {argv:?}");
    }
    for entry in pairs {
        let flag = &entry.0;
        let value = &entry.1;
        assert!(
            argv.windows(2).any(|pair| {
                assert!(pair.len() > 1);
                pair[0] == *flag && pair[1] == *value
            }),
            "{flag} {value} in {argv:?}"
        );
    }
}

fn assert_order(invocation: &Invocation, items: &[&str]) {
    let argv = argv_strings(invocation);
    let mut previous = None;
    for item in items {
        let at = argv
            .iter()
            .position(|arg| arg == item)
            .unwrap_or_else(|| panic!("{item} in {argv:?}"));
        assert!(previous < Some(at), "{item} out of order in {argv:?}");
        previous = Some(at);
    }
}
