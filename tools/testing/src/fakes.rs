use crate::env_inputs::env_file;
#[cfg(windows)]
use crate::env_inputs::env_rlocation;
use crate::files::{copy_executable, write};
use dx_path::host::{Os, host_filename};
use dx_path_resolve::lookup;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::net::TcpListener;
#[cfg(unix)]
use std::os::unix::fs::symlink as unix_symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

#[must_use]
#[inline]
pub fn closed_port_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

#[must_use]
pub fn hermetic_tool(name: &str, exe_suffix: bool) -> String {
    let root = if Os::host() == Os::Windows {
        r"C:\hermetic\"
    } else {
        "/hermetic/"
    };
    if exe_suffix {
        format!("{root}{}", host_filename(name))
    } else {
        format!("{root}{name}")
    }
}

pub fn path_value<I, P>(dirs: I) -> OsString
where
    I: IntoIterator<Item = P>,
    P: AsRef<OsStr>,
{
    env::join_paths(dirs).expect("join PATH")
}

pub fn path_prepended<I, P>(dirs: I) -> OsString
where
    I: IntoIterator<Item = P>,
    P: AsRef<Path>,
{
    let ambient = env::var_os("PATH").unwrap_or_default();
    let front = dirs.into_iter().map(|dir| dir.as_ref().to_path_buf());
    lookup::join_around(front, &ambient, []).expect("join PATH")
}

#[must_use]
#[inline]
pub fn path_with_system_tools(fakes: &Path) -> OsString {
    #[cfg(not(windows))]
    let system = [PathBuf::from("/usr/bin"), PathBuf::from("/bin")];
    #[cfg(windows)]
    let system = [script_shell().with_file_name("")];
    path_value(std::iter::once(fakes.to_path_buf()).chain(system))
}

#[must_use]
#[track_caller]
#[inline]
pub fn script_shell() -> PathBuf {
    #[cfg(not(windows))]
    let shell = PathBuf::from("bash");
    // Why: Windows finds System32's WSL launcher first when asked for bash by name.
    #[cfg(windows)]
    let shell = env_rlocation("DX_MSYS2_BASH");
    shell
}

#[must_use]
#[track_caller]
#[inline]
pub fn script_command(fakes: &Path) -> Command {
    let mut command = Command::new(script_shell());
    let _cleared = command
        .env_clear()
        .env("PATH", path_with_system_tools(fakes));
    #[cfg(windows)]
    {
        let _noglob = command.env("MSYS", "noglob");
        for name in ["TMP", "TEMP"] {
            let _temp = command.env(name, crate::env_inputs::env_text("TEST_TMPDIR"));
        }
    }
    command
}

#[must_use]
#[inline]
pub fn script_path(path: &Path) -> String {
    let text = path.display().to_string();
    #[cfg(windows)]
    let text = match text.replace('\\', "/").split_once(":/") {
        Some((drive, rest)) => format!("/{}/{rest}", drive.to_ascii_lowercase()),
        None => text.replace('\\', "/"),
    };
    text
}

#[track_caller]
#[inline]
pub fn shim_script(path: &Path, program: &Path, windows_flags: &str) {
    let program = program.display().to_string().replace('\\', "/");
    let flags = if cfg!(windows) { windows_flags } else { "" };
    crate::files::shell_script(path, &format!("exec '{program}' {flags} \"$@\""));
}

#[must_use]
#[track_caller]
#[inline]
pub fn fake_generate_bazel_path(dir: &Path, tool: &Path) -> String {
    fs::create_dir_all(dir).expect("fake bazel dir");
    for name in ["bazel", "uv", "python"] {
        let target = dir.join(host_filename(name));
        dx_atomic_fs::discard_file(&target);
        #[cfg(unix)]
        unix_symlink(tool, &target).expect("link fake generate tool");
        #[cfg(not(unix))]
        let _unused = fs::copy(tool, &target).expect("copy fake generate tool");
    }
    dir.display().to_string()
}

#[must_use]
#[inline]
pub fn hermetic_env<'a>(command: &'a mut Command, scratch: &Path) -> &'a mut Command {
    command.envs(hermetic_vars(scratch))
}

#[cfg(target_os = "macos")]
const HOST_LOCALE: &str = "en_US.UTF-8";

#[cfg(not(target_os = "macos"))]
const HOST_LOCALE: &str = "C.UTF-8";

#[must_use]
#[inline]
pub const fn pinned_vars() -> [(&'static str, &'static str); 3] {
    [
        ("LC_ALL", HOST_LOCALE),
        ("TZ", "UTC"),
        ("DX_DISK_WARN_BELOW_BYTES", "0"),
    ]
}

#[must_use]
#[inline]
pub fn hermetic_vars(scratch: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut vars = vec![
        ("HOME", scratch.to_path_buf()),
        ("USERPROFILE", scratch.to_path_buf()),
        ("LOCALAPPDATA", scratch.join("AppData").join("Local")),
        ("XDG_CACHE_HOME", scratch.join(".cache")),
        ("DX_CACHE_DIR", scratch.to_path_buf()),
        ("GIT_CEILING_DIRECTORIES", scratch.to_path_buf()),
        ("GIT_CONFIG_NOSYSTEM", PathBuf::from("1")),
        ("GIT_CONFIG_GLOBAL", scratch.join(".gitconfig-none")),
        // Why: without it dx on Windows downloads and unpacks PortableGit into the empty cache.
        ("BAZEL_SH", PathBuf::from("bash")),
    ];
    vars.extend(
        pinned_vars()
            .into_iter()
            .map(|(key, value)| (key, PathBuf::from(value))),
    );
    // Why: without it an instrumented program writes its profile into its working directory.
    if let Some(profile) = env::var_os("LLVM_PROFILE_FILE") {
        vars.push(("LLVM_PROFILE_FILE", PathBuf::from(profile)));
    }
    vars
}

#[must_use]
#[track_caller]
#[inline]
pub fn stub_tool(dir: &Path, name: &str) -> PathBuf {
    let tool = dir.join(host_filename(name));
    copy_executable(&env_file("DX_STUB_TOOL"), &tool);
    tool
}

#[must_use]
#[track_caller]
#[inline]
pub fn sidecar_tool(dir: &Path, stdout: &str, stderr: &str, exit: i32) -> PathBuf {
    sidecar_named(dir, "sidecar", stdout, stderr, exit)
}

#[must_use]
#[track_caller]
#[inline]
pub fn sidecar_named(dir: &Path, name: &str, stdout: &str, stderr: &str, exit: i32) -> PathBuf {
    fs::create_dir_all(dir).unwrap_or_else(|error| panic!("mkdir {}: {error}", dir.display()));
    let tool = stub_tool(dir, name);
    write(&tool.with_extension("stdout"), stdout);
    write(&tool.with_extension("stderr"), stderr);
    write(&tool.with_extension("exit"), exit.to_string());
    tool
}

#[track_caller]
#[inline]
pub fn sidecar_reply(tool: &Path, key: &str, stdout: &str, stderr: &str, exit: i32) {
    write(&tool.with_extension(format!("{key}.stdout")), stdout);
    write(&tool.with_extension(format!("{key}.stderr")), stderr);
    write(
        &tool.with_extension(format!("{key}.exit")),
        exit.to_string(),
    );
}
