extern crate alloc;

mod checks;
mod env_inputs;
mod fakes;
mod files;
mod fork;
mod jvm;
mod probe;
mod process;
mod runfiles;
mod snapshot;
#[cfg(test)]
mod tests;

pub mod cli;
pub mod exit_codes;
pub mod http;
pub mod package;

pub use dx_path::{posix, posix_str, without_verbatim};
pub use serde_json;

pub use checks::{
    assert_no_host_compiler, assert_valid_json, contains_bytes, expect_absent, expect_contains,
    must, sha256_file, starlark_const,
};
pub use env_inputs::{
    env_file, env_file_ending, env_files, env_rlocation, env_text, fake_tool, process_probe,
    scratch_dir, source_paths, workflow_files, workflow_paths,
};
pub use fakes::{
    closed_port_url, fake_generate_bazel_path, hermetic_env, hermetic_tool, hermetic_vars,
    path_prepended, path_value, preset_rc, sidecar_reply, sidecar_tool, stub_tool,
};
#[cfg(windows)]
pub use files::junction;
#[cfg(unix)]
pub use files::shell_script;
pub use files::{
    cached_tree, canonical_tempdir, copy_executable, copy_test_logs, copy_tree, empty_git_repo,
    executable_script, link_dir, path_text, pinned_dir, read, read_bytes, read_json, write,
    write_at, write_json,
};
pub use fork::{ForkGuard, for_each_parallel, forking, holding, serial, spawning};
pub use jvm::{classpath, compile_jvm};
pub use probe::{alive_lock_held, assert_alive_lock_released, assert_still_held, wait_armed};
pub use process::{
    CommandExt, Finished, Run, assert_exit_code, assert_success, command_for, run, run_command,
    run_within,
};
pub use runfiles::{
    dx_binary, read_runfile, read_runfiles, resolve_runfiles, rlocation, rlocation_key,
    rules_dx_runfiles, rules_dx_source, rules_dx_version, runfiles_root,
};
pub use snapshot::{snapshot_diff, update_expect};
