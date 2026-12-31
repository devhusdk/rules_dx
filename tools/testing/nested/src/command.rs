use crate::layout::{HOME_DIR, wrapper_at};
use core::iter;
use dx_path::host::Os;
use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

pub const NO_PATH: &str = "/dx_no_path";

const PROFILE: &str = "LLVM_PROFILE_FILE";

const HEAD_ARGS: usize = 6;

pub(crate) const SH_TOOLCHAIN_PATH: &str = env!("DX_NESTED_SH_TOOLCHAIN_PATH");

const SH_TOOLCHAIN_SHELL: &str = env!("DX_NESTED_SH_TOOLCHAIN_SHELL");

pub const STARTUP: &[&str] = &["--nohome_rc", "--nosystem_rc"];

const STRIPPED_PREFIXES: &[&str] = &["TEST_", "RUNFILES_"];

const STRIPPED: &[&str] = &[
    "BUILD_WORKING_DIRECTORY",
    "BUILD_WORKSPACE_DIRECTORY",
    "JAVA_RUNFILES",
    "PYTHON_RUNFILES",
    "XML_OUTPUT_FILE",
];

#[cfg(target_os = "macos")]
pub(crate) const HOST_SYSTEM_DIRS: &[&str] = &["/usr/bin", "/bin"];

#[cfg(not(target_os = "macos"))]
pub(crate) const HOST_SYSTEM_DIRS: &[&str] = &[];

fn stripped(key: &str) -> bool {
    STRIPPED.contains(&key)
        || STRIPPED_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix))
}

pub(crate) const fn sh_toolchain_applies(os: Os, path: &str) -> bool {
    !matches!(os, Os::Linux) && !path.is_empty()
}

#[track_caller]
pub(crate) fn toolchain_bash() -> Option<PathBuf> {
    if SH_TOOLCHAIN_SHELL.is_empty() {
        return sh_toolchain_applies(Os::host(), SH_TOOLCHAIN_PATH)
            .then(|| PathBuf::from(SH_TOOLCHAIN_PATH));
    }
    let bash = dx_testing::rlocation(SH_TOOLCHAIN_SHELL)
        .unwrap_or_else(|error| panic!("nested bazel: {SH_TOOLCHAIN_SHELL}: {error}"));
    Some(bash)
}

pub(crate) fn apply_env_at(
    home: &Path,
    command: &mut Command,
    envs: &[(&str, &str)],
    front: &[&Path],
) {
    let explicit: Vec<OsString> = command
        .get_envs()
        .filter(|&(_, value)| value.is_some())
        .map(|(key, _)| key.to_owned())
        .collect();
    for (key, _) in env::vars_os() {
        if stripped(&key.to_string_lossy()) && !explicit.contains(&key) {
            let _removed = command.env_remove(&key);
        }
    }
    for (key, value) in dx_testing::pinned_vars() {
        if !explicit.iter().any(|name| name == key) {
            let _pinned = command.env(key, value);
        }
    }
    // Why: without it an instrumented program writes its profile into its working directory.
    if env::var_os(PROFILE).is_none() && !explicit.iter().any(|name| name == PROFILE) {
        let _profile = command.env(PROFILE, home.join("%m.profraw"));
    }
    let user_home = home.join(HOME_DIR);
    let _home = command.env("HOME", &user_home);
    let _profile = command.env("USERPROFILE", &user_home);
    if let Some(bash) = toolchain_bash() {
        let _sh = command.env("BAZEL_SH", bash);
    }
    let mut path = None;
    for &(key, value) in envs {
        if key == "PATH" {
            path = Some(OsString::from(value));
        } else {
            let _set = command.env(key, value);
        }
    }
    let search = path.unwrap_or_else(|| OsString::from(NO_PATH));
    let mut dirs: Vec<PathBuf> = front.iter().map(|dir| dir.to_path_buf()).collect();
    dirs.push(home.join("bin"));
    dirs.extend(env::split_paths(&search));
    #[cfg(windows)]
    if let Ok([system, windows]) = dx_os_sys::win32::system_dirs() {
        // Why: tests have no WINDIR, and Bazel then takes WSL's bash.exe in System32 as shell.
        let _windir = command.env("WINDIR", &windows);
        // Why: Bazel runs `patch_cmds_win` with the powershell.exe on PATH.
        let powershell = system.join("WindowsPowerShell").join("v1.0");
        dirs.extend([system, windows, powershell]);
    }
    dirs.extend(HOST_SYSTEM_DIRS.iter().map(PathBuf::from));
    if let Ok(joined) = env::join_paths(dirs) {
        let _path = command.env("PATH", joined);
    }
}

pub(crate) fn bazel_command_at(
    home: &Path,
    root: &Path,
    args: &[&str],
    envs: &[(&str, &str)],
) -> Command {
    let mut command = Command::new(wrapper_at(home));
    let _args = command.current_dir(root).args(STARTUP).args(args);
    apply_env_at(home, &mut command, envs, &[]);
    command
}

#[must_use]
pub(crate) fn command_head(command: &Command) -> String {
    let name = Path::new(command.get_program())
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let args = command
        .get_args()
        .take(HEAD_ARGS)
        .map(|arg| arg.to_string_lossy().into_owned());
    iter::once(name).chain(args).collect::<Vec<_>>().join(" ")
}
