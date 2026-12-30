extern crate alloc;

mod checks;
mod env_inputs;
mod fakes;
mod files;
mod fork;
mod jvm;
mod probe;
mod process;
mod rootpath;
mod runfiles;
mod seeded;
mod snapshot;
#[cfg(test)]
mod tests;
mod web_serve;

pub mod cli;
pub mod exit_codes;
pub mod http;
pub mod js;
pub mod serve;

pub use checks::{
    assert_no_host_compiler, assert_valid_json, expect_absent, expect_contains, must, sha256_file,
    starlark_const,
};
pub use dx_testing_base::{
    contains_bytes, copy_tree, make_writable, rlocation, rlocation_key, runfile_is_link,
    runfile_link_target, symlink,
};
pub use env_inputs::{
    env_file, env_file_ending, env_files, env_rlocation, env_text, fake_tool, process_probe,
    scratch_dir, source_paths, workflow_files, workflow_paths,
};
pub use fakes::{
    closed_port_url, fake_generate_bazel_path, hermetic_env, hermetic_tool, hermetic_vars,
    path_prepended, path_value, path_with_system_tools, pinned_vars, script_command, script_path,
    script_shell, shim_script, sidecar_named, sidecar_reply, sidecar_tool, stub_tool,
};
pub use files::{
    Staged, cached_tree, canonical_tempdir, copy_executable, copy_test_logs, empty_git_repo,
    executable_script, path_text, pinned_dir, read, read_bytes, read_if_present, read_json,
    shadow_tree, shell_script, write, write_at, write_json,
};
pub use fork::{ForkGuard, for_each_parallel, forking, holding, serial, spawning};
pub use jvm::{JvmBatch, JvmRun, JvmTool};
pub use probe::{alive_lock_held, assert_alive_lock_released, assert_still_held, wait_armed};
pub use process::{
    CommandExt, Drain, Finished, Run, assert_exit_code, assert_success, command_for, outside_git,
    run, run_command,
};
pub use rootpath::{RootPath, env_rootpath_ending, env_rootpaths, parse_rootpaths};
pub use runfiles::{
    dx_binary, read_runfile, read_runfiles, resolve_runfiles, rules_dx_runfiles, rules_dx_source,
    rules_dx_version, runfiles_manifest, runfiles_root,
};
pub use seeded::Seeded;
pub use snapshot::{snapshot_diff, update_expect};
pub use web_serve::WebServer;
