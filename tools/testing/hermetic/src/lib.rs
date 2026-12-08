//! The hermetic crate.
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use core::mem;
// LCOV_EXCL_STOP - reason: end isolated qualification, issue: 1758

#[cfg(test)]
mod tests;
use core::sync::atomic::AtomicU32;
use core::sync::atomic::Ordering;
use dx_nested::compose;
use dx_nested::record;
use std::collections::BTreeMap;
use std::env;
use std::env::consts::ARCH;
use std::env::consts::EXE_SUFFIX;
use std::env::consts::OS;
use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
#[cfg(unix)]
use std::fs::Permissions;
use std::path;
use std::path::{Path, PathBuf};
use std::process;
use std::process::Command;

use dx_nested::compose::{compose_module, write_user_patches};
use std::time::Instant;

use dx_digest::sha256_hex;
use serde_json::{Value, json};

use dx_process_core::shell::quote as shell_quote;

/// The schema.
pub const SCHEMA: &str = "dx.hermetic.v1";

/// The ambient tools.
pub const AMBIENT_TOOLS: &[&str] = &[
    "cc",
    "gcc",
    "c++",
    "g++",
    "cpp",
    "clang",
    "clang++",
    "ld",
    "ld.lld",
    "ld.gold",
    "as",
    "ar",
    "ranlib",
    "nm",
    "strip",
    "objcopy",
    "objdump",
    "python",
    "python3",
    "perl",
    "ruby",
    "gem",
    "node",
    "npm",
    "npx",
    "yarn",
    "pnpm",
    "java",
    "javac",
    "go",
    "rustc",
    "cargo",
    "rustup",
    "dotnet",
    "mono",
    "swift",
    "swiftc",
    "kotlinc",
    "scalac",
    "pip",
    "pip3",
    "make",
    "cmake",
    "ninja",
    "curl",
    "wget",
    "git",
    "tar",
    "unzip",
    "xz",
    "bzip2",
    "zstd",
    "7z",
    "7za",
    "nvcc",
    "vale",
    "rst2html",
    "rst2html.py",
    "rst2html5",
    "asciidoctor",
    "typst",
    "typstyle",
    "latexindent",
    "latexindent.pl",
    "chktex",
    "pandoc",
];

/// The tool dirs.
pub const TOOL_DIRS: &[&str] = &["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"];

/// The ip candidates.
pub const IP_CANDIDATES: &[&str] = &["/usr/sbin/ip", "/sbin/ip", "/usr/bin/ip", "/bin/ip"];

/// The sdk dirs.
pub const SDK_DIRS: &[&str] = &[
    "/usr/local",
    "/opt",
    "/usr/include",
    "/usr/lib/gcc",
    "/usr/libexec/gcc",
];

/// The sdk dir prefixes.
pub const SDK_DIR_PREFIXES: &[(&str, &str)] = &[
    ("/usr/lib", "llvm-"),
    ("/usr/lib", "clang"),
    ("/usr/lib", "cuda"),
    ("/usr/lib", "nvidia-cuda-toolkit"),
];

/// The home config.
pub const HOME_CONFIG: &[&str] = &[
    ".bazelrc",
    ".cargo",
    ".config",
    ".gitconfig",
    ".gradle",
    ".local",
    ".m2",
    ".netrc",
    ".npmrc",
    ".rustup",
];

#[cfg(unix)]
/// The shim.
pub const SHIM: &str = "#!/bin/sh\necho \"dx-hermetic: undeclared ambient tool $0\" >&2\nexit 97\n";

#[cfg(windows)]
/// The shim.
pub const SHIM: &str =
    "@echo off\r\necho dx-hermetic: undeclared ambient tool %0 1>&2\r\nexit /b 97\r\n";

/// The file name of the ambient-tool shim.
pub const SHIM_NAME: &str = if cfg!(windows) {
    "ambient-tool.cmd"
} else {
    "ambient-tool"
};

/// The ambient marker.
pub const AMBIENT_MARKER: &str = "dx-hermetic: undeclared ambient tool";

/// The network marker.
pub const NETWORK_MARKER: &str = "Network is unreachable";

/// The home marker.
pub const HOME_MARKER: &str = "dx-hermetic: home config absent";

static WINDOWS_RUNS: AtomicU32 = AtomicU32::new(0);

/// Host variables a Windows action still needs: the system root and the Visual Studio locations Bazel reads.
pub const WINDOWS_PASSTHROUGH: &[&str] = &[
    "SystemRoot",
    "windir",
    "ComSpec",
    "PATHEXT",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramData",
    "BAZEL_VC",
    "BAZEL_VC_FULL_VERSION",
    "BAZEL_LLVM",
];

/// The appcontainer env.
pub const APPCONTAINER_ENV: &str = "DX_HERMETIC_APPCONTAINER";

/// The macos denied marker.
pub const MACOS_DENIED_MARKER: &str = "Operation not permitted";

/// WSAEACCES, which an `AppContainer` without network capabilities gets from connect.
pub const WINDOWS_DENIED_MARKER: &str = "os error 10013";

/// The miss marker.
pub const MISS_MARKER: &str = "Unknown host";

/// The bash Bazel's repository rules run `patch_cmds` with.
pub const UNIX_BAZEL_SH: &str = "BAZEL_SH=/bin/bash";

/// The arguments before the command a Unix probe records: `env -i`, its variables, `sh -c SCRIPT` and the workspace.
const UNIX_ENV_PREFIX: usize = 11;

/// The home rc.
pub const HOME_RC: &str = "build --action_env=DX_HOME_CONFIG=present\n";

/// The leaks package.
pub const LEAKS_PACKAGE: &str = "dx_hermetic_leaks";

/// The required probes.
pub const REQUIRED_PROBES: &[&str] = &[
    "fetch",
    "hermetic_test",
    "artifacts",
    "ambient_tool",
    "network",
    "home_config",
    "home_config_control",
    "cache_miss",
];

/// Probes that run dx itself inside the isolation, once the manifest names coverage patterns.
pub const DX_PROBES: &[&str] = &["dx_generate_check", "dx_coverage"];

const COMMON_FLAGS: &[&str] = &["--noshow_progress", "--color=no", "--curses=no"];

const ACTION_FLAGS: &[&str] = &[
    "--incompatible_strict_action_env",
    "--sandbox_default_allow_network=false",
];

static NULL: Value = Value::Null;

const NATIVE_LANGUAGES: [&str; 6] = ["appimage", "c", "cpp", "cuda", "rust", "zig"];

const APPLE_SUPPORT_SKIP: [(&str, &str); 1] = [("apple_support", "toolchains_gate.patch")];

/// The longest command line a Windows run account accepts.
pub const COMMAND_LINE_LIMIT: usize = 1024;

/// The host locations `Isolation::plan_with` probes, so tests can supply fakes.
#[derive(Debug, Clone)]
pub struct HostPaths {
    /// The ip candidates.
    pub ip_candidates: Vec<PathBuf>,
    /// The sdk candidates.
    pub sdk_candidates: Vec<PathBuf>,
    /// The tool dirs.
    pub tool_dirs: Vec<PathBuf>,
}

impl HostPaths {
    /// Reads the live host: the real iproute2, SDK and tool locations.
    #[inline]
    pub fn detect() -> Self {
        Self {
            ip_candidates: IP_CANDIDATES.iter().map(PathBuf::from).collect(),
            sdk_candidates: sdk_candidates(),
            tool_dirs: if cfg!(windows) {
                windows_host_dirs()
            } else {
                TOOL_DIRS.iter().map(PathBuf::from).collect()
            },
        }
    }
}

#[derive(Debug)]
/// How a probe starts on Windows, where the environment and directory are set on the process instead of by `env` and `sh`.
pub struct WindowsRun {
    /// The env.
    pub env: Vec<(String, String)>,
    /// Where Bazel writes its `command-*.profile.gz` traces.
    pub output_base: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The manifest.
pub struct Manifest {
    /// The bazelversion.
    pub bazelversion: PathBuf,
    /// The compiler.
    pub compiler: Option<(String, String)>,
    /// The coverage.
    pub coverage: Vec<String>,
    /// The covered.
    pub covered: Vec<String>,
    /// The dx.
    pub dx: PathBuf,
    /// The failures.
    pub failures: Vec<(String, String)>,
    /// The fetch fails.
    pub fetch_fails: bool,
    /// The files.
    pub files: Vec<(PathBuf, String)>,
    /// The generate.
    pub generate: bool,
    /// The label.
    pub label: String,
    /// The languages.
    pub languages: Vec<String>,
    /// The lint findings.
    pub lint_findings: Vec<(String, u64)>,
    /// The module.
    pub module: String,
    /// The module file.
    pub module_file: PathBuf,
    /// The module fragment.
    pub module_fragment: Option<PathBuf>,
    /// The patterns.
    pub patterns: Vec<String>,
    /// The platform.
    pub platform: String,
    /// The repo name.
    pub repo_name: String,
    /// The workspace dir.
    pub workspace_dir: String,
}

impl Manifest {
    /// Whether the qualification builds with the host's Visual Studio toolchain rules.
    #[must_use]
    #[inline]
    pub fn is_msvc(&self) -> bool {
        self.compiler.as_ref().is_some_and(|entry| {
            let name = &entry.0;
            name == "msvc"
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The expect.
pub enum Expect {
    /// The fail case.
    Fail(String),
    /// Exit 0, or exit 1 when the linter reported findings.
    Findings,
    /// The pass case.
    Pass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The net.
pub enum Net {
    /// The allowed case.
    Allowed,
    /// The denied case.
    Denied,
}

#[derive(Debug, Clone, Default)]
/// The isolation.
pub struct Isolation {
    /// Paths the Windows user backend must not read, even where the account could.
    pub denies: Vec<PathBuf>,
    /// The gid.
    pub gid: u32,
    /// The paths the Windows run may use: everything the run itself needs.
    pub grants: Vec<PathBuf>,
    /// The local group that holds the grants and denies on Windows, set up once by `AclGroup`.
    pub group: Option<String>,
    /// The home dirs.
    pub home_dirs: Vec<PathBuf>,
    /// The home files.
    pub home_files: Vec<PathBuf>,
    /// The ip.
    pub ip: PathBuf,
    /// The Windows launcher, from `DX_HERMETIC_APPCONTAINER`.
    pub launcher: PathBuf,
    /// The sdk dirs.
    pub sdk_dirs: Vec<PathBuf>,
    /// The shim.
    pub shim: PathBuf,
    /// The tools.
    pub tools: Vec<PathBuf>,
    /// The uid.
    pub uid: u32,
}

impl Isolation {
    /// Wraps one command in fresh user, mount and, when denied, network namespaces.
    #[must_use]
    #[inline]
    pub fn command(&self, net: Net, inner: &[String]) -> Command {
        if cfg!(target_os = "macos") {
            return self.macos_command(net, inner);
        }
        if cfg!(windows) {
            return self.windows_command(net, inner);
        }
        let mut command = Command::new("/usr/bin/unshare");
        let _unused3 = command.env_clear();
        let _unused4 = command.env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
        let _unused5 = command.args(["--user", "--map-root-user", "--mount"]);
        if net == Net::Denied {
            let _unused6 = command.arg("--net");
        }
        let _unused7 = command.args(["--", "/bin/sh", "-c", &self.script(net), "dx-hermetic"]);
        let _unused8 = command.args(inner);
        command
    }

    /// Plans the masks for the live host; see `plan_with` for the injectable form.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    #[inline]
    pub fn plan(shim: &Path, keep: &[PathBuf], home: Option<&Path>) -> Result<Self, String> {
        Self::plan_with(&HostPaths::detect(), shim, keep, home)
    }

    /// Plans the masks against the given host locations, keeping every path the run needs.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    #[inline]
    pub fn plan_with(
        host: &HostPaths,
        shim: &Path,
        keep: &[PathBuf],
        home: Option<&Path>,
    ) -> Result<Self, String> {
        let (uid, gid) = real_ids()?;
        let ip = if cfg!(any(target_os = "macos", windows)) {
            PathBuf::new()
        } else {
            host.ip_candidates
                .iter()
                .find(|path| path.is_file())
                .cloned()
                .ok_or("namespace isolation needs ip from iproute2 to raise loopback")?
        };
        let kept = |path: &Path| keep.iter().any(|needed| covers(path, needed));
        let sdk_dirs: Vec<PathBuf> = host
            .sdk_candidates
            .iter()
            .filter(|dir| dir.is_dir() && !kept(dir))
            .cloned()
            .collect();
        let tools = ambient_tools(&host.tool_dirs, AMBIENT_TOOLS)
            .into_iter()
            .map(|(_, path)| path)
            .filter(|path| !sdk_dirs.iter().any(|dir| covers(dir, path)) && !kept(path))
            .collect();
        let mut home_dirs = Vec::new();
        let mut home_files = Vec::new();
        if let Some(home) = home {
            for entry in HOME_CONFIG {
                let path = home.join(entry);
                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                if kept(&path) {
                    continue;
                }
                if meta.is_dir() {
                    home_dirs.push(path);
                } else {
                    home_files.push(path);
                }
            }
        }
        let mut isolation = Self {
            denies: Vec::new(),
            gid,
            grants: keep.to_vec(),
            group: None,
            home_dirs,
            home_files,
            ip,
            launcher: env::var_os(APPCONTAINER_ENV)
                .map(PathBuf::from)
                .unwrap_or_default(),
            sdk_dirs,
            shim: shim.to_path_buf(),
            tools,
            uid,
        };
        if cfg!(windows) {
            isolation.denies = isolation.windows_denies();
        }
        Ok(isolation)
    }

    /// Returns the namespace setup script; "$@" is the command run as the real user.
    #[must_use]
    #[inline]
    pub fn script(&self, net: Net) -> String {
        let mut lines = vec!["set -eu".to_owned()];
        if net == Net::Denied {
            lines.push(format!(
                "{} link set lo up",
                shell_quote(&self.ip.to_string_lossy())
            ));
        }
        for dir in self.sdk_dirs.iter().chain(&self.home_dirs) {
            lines.push(format!(
                "mount -t tmpfs dx-hermetic {}",
                shell_quote(&dir.to_string_lossy())
            ));
        }
        for file in &self.home_files {
            lines.push(format!(
                "mount --bind /dev/null {}",
                shell_quote(&file.to_string_lossy())
            ));
        }
        for tool in &self.tools {
            lines.push(format!(
                "mount --bind {} {}",
                shell_quote(&self.shim.to_string_lossy()),
                shell_quote(&tool.to_string_lossy())
            ));
        }
        lines.push(format!(
            "exec unshare --user --map-user={} --map-group={} -- \"$@\"",
            self.uid, self.gid
        ));
        format!("{}\n", lines.join("\n"))
    }

    /// The planned SDK, home and tool paths the Windows run must not read, minus anything
    /// that holds or sits inside a grant, since a deny beats any grant.
    #[must_use]
    #[inline]
    pub fn windows_denies(&self) -> Vec<PathBuf> {
        let mut denies: Vec<PathBuf> = Vec::new();
        for path in self
            .sdk_dirs
            .iter()
            .chain(&self.home_dirs)
            .chain(&self.home_files)
            .chain(&self.tools)
        {
            let touches_grant = self
                .grants
                .iter()
                .any(|grant| covers(path, grant) || covers(grant, path));
            if !touches_grant && !denies.iter().any(|deny| covers(deny, path)) {
                denies.push(path.clone());
            }
        }
        denies
    }
}

impl Isolation {
    fn deny_args(&self, command: &mut Command) {
        for deny in &self.denies {
            let _unused18 = command.arg("--deny");
            let _unused19 = command.arg(dx_path::without_verbatim(deny));
        }
    }

    fn grant_args(&self, command: &mut Command) {
        for grant in &self.grants {
            let _unused16 = command.arg("--grant");
            let _unused17 = command.arg(dx_path::without_verbatim(grant));
        }
    }

    /// Wraps one command in a macOS `sandbox-exec` profile.
    #[must_use]
    #[inline]
    pub fn macos_command(&self, net: Net, inner: &[String]) -> Command {
        let mut command = Command::new("/usr/bin/sandbox-exec");
        let _unused20 = command.env_clear();
        let _unused21 = command.env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
        let _unused22 = command.args(["-p", &self.macos_profile(net), "--"]);
        let _unused23 = command.args(inner);
        command
    }

    /// The macOS sandbox profile: network denied except loopback when asked, planned paths hidden.
    #[must_use]
    #[inline]
    pub fn macos_profile(&self, net: Net) -> String {
        let mut profile = "(version 1)(allow default)".to_owned();
        if net == Net::Denied {
            profile.push_str("(deny network*)(allow network-outbound (remote ip \"localhost:*\"))(allow network-bind network-inbound (local ip \"localhost:*\"))(allow network* (remote unix-socket))(allow network* (local unix-socket))");
        }
        for dir in self.sdk_dirs.iter().chain(&self.home_dirs) {
            profile.push_str(&format!(
                "(deny file-read* (subpath \"{}\"))",
                profile_path(dir)
            ));
        }
        for file in &self.home_files {
            profile.push_str(&format!(
                "(deny file-read* (literal \"{}\"))",
                profile_path(file)
            ));
        }
        for tool in &self.tools {
            profile.push_str(&format!(
                "(deny process-exec (literal \"{}\"))",
                profile_path(tool)
            ));
        }
        profile
    }

    /// Wraps one command in a per-run throwaway Windows account made by the launcher.
    #[inline]
    pub fn windows_command(&self, net: Net, inner: &[String]) -> Command {
        let run = WINDOWS_RUNS.fetch_add(1, Ordering::Relaxed);
        let mut command = Command::new(&self.launcher);
        let _unused9 = command.args(["--name", &windows_run_name(run), "--backend", "user"]);
        if net == Net::Allowed {
            let _unused10 = command.arg("--net");
        }
        if let Some(group) = self.group.as_ref() {
            let _unused11 = command.args(["--group", group]);
        } else {
            self.grant_args(&mut command);
            self.deny_args(&mut command);
        }
        let _unused12 = command.arg("--");
        let _unused13 = command.args(inner);
        command
    }

    /// The launcher command that gives the group its grants (`--setup-group`) or takes them away
    /// and deletes it (`--teardown-group`).
    #[must_use]
    #[inline]
    pub fn windows_group_command(&self, mode: &str, group: &str) -> Command {
        let mut command = Command::new(&self.launcher);
        let _unused14 = command.args(["--backend", "user", mode, group]);
        self.grant_args(&mut command);
        command
    }

    /// The launcher command that puts the denies on the shared `dxh-host` group
    /// (`--ensure-host-denies`) or takes them off (`--remove-host-denies`).
    #[must_use]
    #[inline]
    pub fn windows_host_command(&self, mode: &str) -> Command {
        let mut command = Command::new(&self.launcher);
        let _unused15 = command.args(["--backend", "user", mode]);
        self.deny_args(&mut command);
        command
    }
}

#[derive(Debug)]
/// A Windows local group holding the grants for every run of one qualification.
///
/// Setting the inherited entries once, while the root is nearly empty, spares each run from
/// rewriting the ACLs of whole trees. The denies go on the shared `dxh-host` group, which keeps
/// them between qualifications, so a tree that already has them is not walked again. Dropping it
/// removes the grants and the group.
pub struct AclGroup {
    isolation: Isolation,
    name: String,
    out: PathBuf,
}

impl AclGroup {
    /// Creates the group and points `isolation` at it. The time spent on each path, at setup and
    /// at teardown, goes to `out`'s timeline.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    #[inline]
    pub fn setup(isolation: &mut Isolation, name: &str, out: &Path) -> Result<Self, String> {
        for (command, group) in [
            (
                isolation.windows_host_command("--ensure-host-denies"),
                "dxh-host",
            ),
            (isolation.windows_group_command("--setup-group", name), name),
        ] {
            let outcome = capture(command)?;
            for line in outcome.stdout.lines() {
                timeline(out, line);
            }
            if outcome.exit != 0i32 {
                return Err(format!(
                    "cannot set up the ACL group {group} (exit {}): {}",
                    outcome.exit,
                    outcome.stderr.trim()
                ));
            }
        }
        isolation.group = Some(name.to_owned());
        Ok(Self {
            isolation: isolation.clone(),
            name: name.to_owned(),
            out: out.to_owned(),
        })
    }
}

impl Drop for AclGroup {
    #[inline]
    fn drop(&mut self) {
        let started = Instant::now();
        let command = self
            .isolation
            .windows_group_command("--teardown-group", &self.name);
        let outcome = capture(command);
        if let Ok(outcome) = &outcome {
            for line in outcome.stdout.lines() {
                timeline(&self.out, line);
            }
        }
        timeline(
            &self.out,
            &format!("acl teardown: {}s", started.elapsed().as_secs()),
        );
        match outcome {
            Ok(outcome) if outcome.exit == 0i32 => {}
            Ok(outcome) => eprintln!(
                "cannot remove the ACL group {}: {}",
                self.name,
                outcome.stderr.trim()
            ),
            Err(err) => eprintln!("cannot remove the ACL group {}: {err}", self.name),
        }
    }
}

#[derive(Debug, Clone)]
/// The outcome.
pub struct Outcome {
    /// The exit.
    pub exit: i32,
    /// The stderr.
    pub stderr: String,
    /// The stdout.
    pub stdout: String,
}

#[derive(Debug)]
/// The probe.
pub struct Probe<'a> {
    /// The command.
    pub command: &'static str,
    /// The expect.
    pub expect: Expect,
    /// The extra.
    pub extra: Vec<String>,
    /// The home.
    pub home: &'a Path,
    /// The name.
    pub name: String,
    /// The net.
    pub net: Net,
    /// The output root.
    pub output_root: &'a Path,
    /// The repos.
    pub repos: &'a Path,
    /// The targets.
    pub targets: Vec<String>,
}

#[derive(Debug)]
/// The dx run.
pub struct DxRun<'a> {
    /// The command.
    pub command: &'a str,
    /// The home.
    pub home: &'a Path,
    /// The name.
    pub name: &'a str,
    /// The net.
    pub net: Net,
    /// The output root.
    pub output_root: &'a Path,
    /// The repos.
    pub repos: &'a Path,
    /// The targets.
    pub targets: &'a [String],
}

struct Exec<'a> {
    argv: &'a [String],
    expect: &'a Expect,
    home: &'a Path,
    name: &'a str,
    net: Net,
    recorded: Vec<String>,
    windows: Option<WindowsRun>,
}

#[derive(Debug)]
/// The session.
pub struct Session {
    /// The absolute pinned coreutils applet directory; empty on Windows.
    pub applets: PathBuf,
    /// The MSYS bash the Windows Bazel runs genrules with.
    pub bash: Option<PathBuf>,
    /// The binary every probe runs: bazelisk, or on Windows the Bazel it resolved.
    pub bazel: PathBuf,
    /// The bazelisk.
    pub bazelisk: PathBuf,
    /// The bazelisk home.
    pub bazelisk_home: PathBuf,
    /// The isolation.
    pub isolation: Isolation,
    /// The manifest.
    pub manifest: Manifest,
    /// The out.
    pub out: PathBuf,
    /// The probes.
    pub probes: Vec<Value>,
    /// The root.
    pub root: PathBuf,
    /// The source.
    pub source: PathBuf,
    /// The workspace.
    pub workspace: PathBuf,
}

impl Session {
    fn action_path(&self) -> String {
        action_path(
            env::var("SystemRoot").ok().as_deref(),
            Some(&self.root.join("bin").join("shims")),
            &self.applets,
        )
    }

    fn bazel_argv(&self, probe: &Probe<'_>) -> Vec<String> {
        let mut argv = vec![
            "/usr/bin/env".to_owned(),
            "-i".to_owned(),
            format!("HOME={}", probe.home.display()),
            format!("PATH={}", self.applets.display()),
            format!("BAZELISK_HOME={}", self.bazelisk_home.display()),
            format!("XDG_CACHE_HOME={}", cache_home(probe.output_root).display()),
            UNIX_BAZEL_SH.to_owned(),
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "cd \"$0\" && \"$@\"; rc=$?; \"$1\" \"$2\" \"$3\" \"$4\" shutdown >/dev/null 2>&1; exit $rc"
                .to_owned(),
            self.workspace.to_string_lossy().into_owned(),
        ];
        argv.extend(self.bazel_tail(probe));
        argv
    }

    // LCOV_EXCL_START - reason: runs only inside the isolated qualification, issue: 1758
    /// Puts a `bazel` that runs the resolved bazelisk on dx's PATH. On Windows it is the
    /// bazelisk binary itself, since dx only finds `.exe` files there; `run_dx` passes the
    /// startup flags instead.
    fn bazel_bin(&self, output_root: &Path) -> Result<PathBuf, String> {
        let dir = self.root.join("bin").join("path");
        fs::create_dir_all(&dir)
            .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
        if cfg!(windows) {
            let dest = dir.join("bazel.exe");
            if !dest.exists() {
                fs::hard_link(&self.bazel, &dest)
                    .or_else(|_| fs::copy(&self.bazel, &dest).map(drop))
                    .map_err(|err| format!("cannot link {}: {err}", dest.display()))?;
            }
            return Ok(dir);
        }
        let flags: Vec<String> = startup_flags(output_root)
            .iter()
            .map(|flag| shell_quote(flag))
            .collect();
        let script = format!(
            "#!/bin/sh\nexec {} {} \"$@\"\n",
            shell_quote(&self.bazel.to_string_lossy()),
            flags.join(" ")
        );
        let bazel = dir.join("bazel");
        write(&bazel, &script)?;
        #[cfg(unix)]
        executable(&bazel)?;
        Ok(dir)
    }

    /// The bazelisk command line of one probe, without the process wrapper. Build-like
    /// verbs carry the settings and disk cache dx adds, so dx reuses the probe builds.
    fn bazel_tail(&self, probe: &Probe<'_>) -> Vec<String> {
        let mut argv = vec![self.bazel.to_string_lossy().into_owned()];
        argv.extend(startup_flags(probe.output_root));
        argv.extend([
            "--max_idle_secs=60".to_owned(),
            probe.command.to_owned(),
            format!("--repository_cache={}", probe.repos.display()),
        ]);
        argv.extend(COMMON_FLAGS.iter().map(|flag| (*flag).to_owned()));
        let analyzes = probe.command != "mod";
        if analyzes {
            argv.extend(ACTION_FLAGS.iter().map(|flag| (*flag).to_owned()));
        }
        if dx_process::takes_shared_settings(probe.command) && self.rust_settings() {
            argv.extend(dx_process::head_settings(&self.manifest.repo_name));
        }
        argv.extend(self.dx_verb_options(probe.home, probe.output_root, probe.command));
        if analyzes {
            argv.extend(self.platform_flag());
            argv.extend(self.shell_flag());
        }
        argv.extend(probe.extra.iter().cloned());
        if !probe.targets.is_empty() {
            argv.push("--".to_owned());
            argv.extend(probe.targets.iter().cloned());
        }
        argv
    }

    /// The cache and gc flags dx adds after `command` for this home and output root.
    fn dx_verb_options(&self, home: &Path, output_root: &Path, command: &str) -> Vec<String> {
        use dx_process::rc;
        let cache = cache_home(output_root);
        let env_get = |key: &str| match key {
            "HOME" => Some(home.to_string_lossy().into_owned()),
            "XDG_CACHE_HOME" => Some(cache.to_string_lossy().into_owned()),
            _ => None,
        };
        let read = |path: &Path| fs::read_to_string(path).ok();
        rc::BazelRcPolicy::from_env(&env_get, &self.workspace, &read).verb_options(
            command,
            None,
            &[],
        )
    }

    fn execute(&mut self, exec: Exec<'_>) -> Result<Outcome, String> {
        let Exec {
            name,
            net,
            home,
            argv,
            recorded,
            expect,
            windows,
        } = exec;
        let started = Instant::now();
        let outcome = match windows {
            Some(run) => {
                let mut command = self.isolation.command(net, argv);
                let _unused24 = command
                    .env_clear()
                    .envs(run.env)
                    .current_dir(&self.workspace);
                // The launcher's kill-on-close job ends the Bazel server, so no shutdown launch.
                let outcome = capture(command)?;
                timeline(
                    &self.out,
                    &format!("{name}: {}s", started.elapsed().as_secs()),
                );
                copy_latest_profile(
                    &run.output_base,
                    &self.out.join("logs").join(format!("{name}.profile.gz")),
                );
                outcome
            }
            None => capture(self.isolation.command(net, argv))?,
        };
        let seconds = started.elapsed().as_secs();
        let log = format!("{}{}", outcome.stdout, outcome.stderr);
        let logs = self.out.join("logs");
        fs::create_dir_all(&logs).map_err(|err| format!("cannot create logs: {err}"))?;
        let log_path = logs.join(format!("{name}.log"));
        fs::write(&log_path, &log)
            .map_err(|err| format!("cannot write {}: {err}", log_path.display()))?;
        let checked = verdict(expect, outcome.exit, &log);
        let (expected, marker) = match expect {
            Expect::Pass | Expect::Findings => ("pass", ""),
            Expect::Fail(marker) => ("fail", marker.as_str()),
        };
        self.probes.push(json!({
            "name": name,
            "network": if net == Net::Denied { "denied" } else { "allowed" },
            "home": home.to_string_lossy(),
            "argv": recorded,
            "expect": expected,
            "marker": marker,
            "exit": outcome.exit,
            "seconds": seconds,
            "log": format!("logs/{name}.log"),
            "verdict": if checked.is_ok() { "ok" } else { "wrong" },
            "detail": checked.as_ref().err().cloned().unwrap_or_default(),
        }));
        checked.map_err(|err| {
            let lines: Vec<&str> = log.lines().collect();
            let log_tail = lines
                .get(lines.len().saturating_sub(40)..)
                .unwrap_or_default()
                .join("\n");
            let module =
                fs::read_to_string(self.workspace.join("MODULE.bazel")).unwrap_or_default();
            let testlogs = dx_testing::copy_test_logs(
                &self.workspace.join("bazel-testlogs"),
                &logs.join(name).join("testlogs"),
            );
            format!(
                "probe {name} {err}; see {}\nlog tail:\n{}\nconsumer MODULE.bazel:\n{module}{testlogs}",
                log_path.display(),
                log_tail
            )
        })?;
        Ok(outcome)
    }

    /// The targets of the `hermetic_test` probe. With coverage targets it also
    /// builds the `generate_check` binary, so `dx_generate_check` only runs it.
    #[must_use]
    #[inline]
    pub fn hermetic_test_targets(&self) -> Vec<String> {
        let mut targets = self.manifest.patterns.clone();
        if !self.manifest.coverage.is_empty() {
            targets.push(format!("@{}//dx:generate_check", self.manifest.repo_name));
        }
        targets
    }

    fn platform_flag(&self) -> Option<String> {
        Some(self.manifest.platform.as_str())
            .filter(|platform| !platform.is_empty())
            .map(|platform| format!("--platforms={platform}"))
    }

    /// Runs one probe, logs it and records its verdict.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    #[inline]
    pub fn run(&mut self, probe: &Probe<'_>) -> Result<Outcome, String> {
        if cfg!(windows) {
            let argv = self.bazel_tail(probe);
            let mut env = self.windows_env(probe.home, &self.action_path());
            env.push(xdg_cache_home(probe.output_root));
            let run = WindowsRun {
                env,
                output_base: PathBuf::from(windows_output_base(probe.output_root)),
            };
            return self.execute(Exec {
                argv: &argv,
                expect: &probe.expect,
                home: probe.home,
                name: &probe.name,
                net: probe.net,
                recorded: argv.clone(),
                windows: Some(run),
            });
        }
        let argv = self.bazel_argv(probe);
        let recorded = argv.get(UNIX_ENV_PREFIX..).unwrap_or_default().to_vec();
        self.execute(Exec {
            argv: &argv,
            expect: &probe.expect,
            home: probe.home,
            name: &probe.name,
            net: probe.net,
            recorded,
            windows: None,
        })
    }

    /// Runs the dx binary on `targets` with `bazel` on its PATH.
    ///
    /// # Errors
    ///
    /// Returns `Err` when the operation fails.
    #[inline]
    pub fn run_dx(&mut self, run: &DxRun<'_>) -> Result<Outcome, String> {
        let DxRun {
            name,
            net,
            command,
            targets,
            home,
            output_root,
            repos,
        } = *run;
        let bin = self.bazel_bin(output_root)?;
        let mut args = vec![command.to_owned()];
        args.extend(targets.iter().cloned());
        if command == "lint" {
            args.extend(["--output".to_owned(), "json".to_owned()]);
        }
        if name == "dx_generate" {
            args.push("--apply".to_owned());
        }
        if name == "dx_generate_check" {
            args.push("--diff".to_owned());
        }
        args.extend(dx_startup_options(output_root, cfg!(windows)));
        args.extend([
            "--".to_owned(),
            format!("--repository_cache={}", repos.display()),
        ]);
        if net == Net::Denied {
            args.push("--repository_disable_download".to_owned());
        }
        args.extend(
            COMMON_FLAGS
                .iter()
                .chain(ACTION_FLAGS)
                .map(|flag| (*flag).to_owned()),
        );
        args.extend(self.platform_flag());
        args.extend(self.shell_flag());
        if cfg!(windows) {
            let path = dx_windows_path(&bin, self.bash.as_deref(), &self.action_path());
            let mut invocation = vec![self.manifest.dx.to_string_lossy().into_owned()];
            invocation.extend(args);
            let expect = if command == "lint" {
                Expect::Findings
            } else {
                Expect::Pass
            };
            let mut env = self.windows_env(home, &path);
            env.push(xdg_cache_home(output_root));
            let windows_run = WindowsRun {
                env,
                output_base: PathBuf::from(windows_output_base(output_root)),
            };
            return self.execute(Exec {
                argv: &invocation,
                expect: &expect,
                home,
                name,
                net,
                recorded: invocation.clone(),
                windows: Some(windows_run),
            });
        }
        let mut invocation = vec![
            "/usr/bin/env".to_owned(),
            "-i".to_owned(),
            format!("HOME={}", home.display()),
            format!("PATH={}:{}", bin.display(), self.applets.display()),
            format!("BAZELISK_HOME={}", self.bazelisk_home.display()),
            format!("XDG_CACHE_HOME={}", cache_home(output_root).display()),
            UNIX_BAZEL_SH.to_owned(),
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "cd \"$0\" && \"$@\"; rc=$?; bazel --max_idle_secs=60 shutdown >/dev/null 2>&1; exit $rc"
                .to_owned(),
            self.workspace.to_string_lossy().into_owned(),
            self.manifest.dx.to_string_lossy().into_owned(),
        ];
        invocation.extend(args);
        let recorded = invocation
            .get(UNIX_ENV_PREFIX..)
            .unwrap_or_default()
            .to_vec();
        // Lint exits 1 when it reports findings, which the manifest then compares.
        let expect = if command == "lint" {
            Expect::Findings
        } else {
            Expect::Pass
        };
        self.execute(Exec {
            argv: &invocation,
            expect: &expect,
            home,
            name,
            net,
            recorded,
            windows: None,
        })
    }

    /// Whether the consumer's generated preset sets the shared settings, as dx reads it.
    fn rust_settings(&self) -> bool {
        fs::read_to_string(self.workspace.join(dx_preset::PRESET_FILE))
            .is_ok_and(|text| dx_process::preset_sets_settings(&text, &self.manifest.repo_name))
    }

    fn shell_flag(&self) -> Option<String> {
        self.bash
            .as_ref()
            .filter(|_| cfg!(windows))
            .map(|bash| format!("--shell_executable={}", bash.display()))
    }

    /// The environment a Windows action gets: nothing inherited but the system and toolchain variables.
    #[must_use]
    #[inline]
    pub fn windows_env(&self, home: &Path, path: &str) -> Vec<(String, String)> {
        if !cfg!(windows) {
            return Vec::new();
        }
        let temp = self.root.join("tmp");
        if let Err(err) = fs::create_dir_all(&temp) {
            eprintln!("cannot create {}: {err}", temp.display());
        }
        let mut env = vec![
            ("HOME".to_owned(), home.to_string_lossy().into_owned()),
            (
                "USERPROFILE".to_owned(),
                home.to_string_lossy().into_owned(),
            ),
            ("PATH".to_owned(), path.to_owned()),
            (
                "BAZELISK_HOME".to_owned(),
                self.bazelisk_home.to_string_lossy().into_owned(),
            ),
            ("TEMP".to_owned(), temp.to_string_lossy().into_owned()),
            ("TMP".to_owned(), temp.to_string_lossy().into_owned()),
        ];
        for key in windows_passthrough(self.manifest.is_msvc()) {
            if let Ok(value) = env::var(key) {
                env.push((key.to_owned(), value));
            }
        }
        if let Some(bash) = self.bash.as_ref() {
            env.push(("BAZEL_SH".to_owned(), bash.to_string_lossy().into_owned()));
        }
        env
    }
    // LCOV_EXCL_STOP - reason: end isolated qualification, issue: 1758
}

/// One source file of a coverage report with its line counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoveredSource {
    /// The lines found.
    pub lines_found: u64,
    /// The lines hit.
    pub lines_hit: u64,
    /// The path.
    pub path: String,
}

/// Lists the host SDK directories, including versioned LLVM trees.
#[inline]
pub fn sdk_candidates() -> Vec<PathBuf> {
    if cfg!(windows) {
        return windows_host_dirs();
    }
    let mut dirs: Vec<PathBuf> = SDK_DIRS.iter().map(PathBuf::from).collect();
    for dir_prefix in SDK_DIR_PREFIXES {
        let (parent, prefix) = (&dir_prefix.0, &dir_prefix.1);
        let Ok(entries) = fs::read_dir(parent) else {
            continue;
        };
        let mut found: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
            .map(|entry| entry.path())
            .collect();
        found.sort();
        dirs.extend(found);
    }
    dirs
}

/// The PATH of every action: the pinned coreutils applet directory on Unix, system directories only plus the shim directory on Windows.
///
/// Bazel starts `cmd_ps` genrules as a bare `powershell.exe`, so its directory is listed too.
#[must_use]
#[inline]
pub fn action_path(system_root: Option<&str>, shim_dir: Option<&Path>, applets: &Path) -> String {
    if !cfg!(windows) {
        return applets.display().to_string();
    }
    let root = system_root.unwrap_or(r"C:\Windows");
    let mut dirs = vec![
        format!(r"{root}\System32"),
        root.to_owned(),
        format!(r"{root}\System32\WindowsPowerShell\v1.0"),
    ];
    dirs.extend(shim_dir.map(|dir| dir.to_string_lossy().into_owned()));
    dirs.join(";")
}

/// The bash a Windows Bazel runs genrules with: `BAZEL_SH`, then the first candidate that
/// exists. Anything under the system root is skipped, since System32's bash.exe is the WSL stub.
#[inline]
pub fn windows_bash(
    bazel_sh: Option<&Path>,
    system_root: &str,
    candidates: &[PathBuf],
) -> Option<PathBuf> {
    let root = PathBuf::from(system_root.to_lowercase());
    bazel_sh
        .into_iter()
        .chain(candidates.iter().map(PathBuf::as_path))
        .filter(|path| !PathBuf::from(path.to_string_lossy().to_lowercase()).starts_with(&root))
        .find(|path| path.is_file())
        .map(Path::to_path_buf)
}

/// The Windows tool directories under Program Files and the local profile: Python, Node, JDK and LLVM.
#[must_use]
#[inline]
pub fn windows_tool_dirs(
    program_files: Option<&Path>,
    local_app_data: Option<&Path>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut versioned_under = |parent: PathBuf, prefix: &str, sub: &str| {
        let Ok(entries) = fs::read_dir(&parent) else {
            return;
        };
        let mut found: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
            .map(|entry| entry.path().join(sub))
            .collect();
        found.sort();
        dirs.extend(found);
    };
    if let Some(root) = program_files {
        versioned_under(root.to_path_buf(), "Python", "");
        versioned_under(root.join("Java"), "jdk", "bin");
        versioned_under(root.join("Eclipse Adoptium"), "jdk", "bin");
        versioned_under(root.to_path_buf(), "nodejs", "");
        versioned_under(root.to_path_buf(), "LLVM", "bin");
    }
    if let Some(local) = local_app_data {
        versioned_under(local.join("Programs").join("Python"), "Python", "");
    }
    dirs.into_iter()
        .filter_map(|dir| canonical(&dir))
        .filter(|dir| dir.is_dir())
        .collect()
}

/// The preinstalled Visual Studio and Windows SDK trees an MSVC qualification must not read.
#[must_use]
#[inline]
pub fn windows_msvc_denies(
    program_files: Option<&Path>,
    program_files_x86: Option<&Path>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for (root, name) in [
        (program_files_x86, "Microsoft Visual Studio"),
        (program_files, "Microsoft Visual Studio"),
        (program_files_x86, "Windows Kits"),
        (program_files, "Windows Kits"),
        (program_files_x86, "Microsoft SDKs"),
    ] {
        if let Some(dir) = root.map(|base| base.join(name)).filter(|dir| dir.is_dir())
            && !dirs.contains(&dir)
        {
            dirs.push(dir);
        }
    }
    dirs
}

/// Resolves symlinks and drops the `\\?\` prefix Windows adds, so paths compare equal.
fn canonical(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path)
        .ok()
        .map(|real| dx_path::without_verbatim(&real))
}

/// Reads a directory variable, falling back to the default location when Bazel's test environment lacks it.
fn windows_dir(name: &str, fallback: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    env::var_os(name).map(PathBuf::from).or_else(fallback)
}

/// The directories the Windows host keeps compilers and interpreters in.
fn windows_host_dirs() -> Vec<PathBuf> {
    let drive = env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    let program_files = windows_dir("ProgramFiles", || {
        Some(PathBuf::from(format!(r"{drive}\Program Files")))
    });
    let local = windows_dir("LOCALAPPDATA", || {
        env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(r"AppData\Local"))
    });
    windows_tool_dirs(program_files.as_deref(), local.as_deref())
}

/// Marker strings the probes expect, by host OS: (ambient tool, network, home config).
#[must_use]
#[inline]
pub fn markers(os: &str) -> (&'static str, &'static str, &'static str) {
    if os == "macos" {
        (MACOS_DENIED_MARKER, MACOS_DENIED_MARKER, HOME_MARKER)
    } else if os == "windows" {
        (AMBIENT_MARKER, WINDOWS_DENIED_MARKER, HOME_MARKER)
    } else {
        (AMBIENT_MARKER, NETWORK_MARKER, HOME_MARKER)
    }
}

/// The passthrough variables for a run: the Visual Studio ones go when that tree is denied.
#[must_use]
#[inline]
pub fn windows_passthrough(vs_denied: bool) -> Vec<&'static str> {
    WINDOWS_PASSTHROUGH
        .iter()
        .copied()
        .filter(|key| !(vs_denied && key.starts_with("BAZEL_VC")))
        .collect()
}

/// The sandbox denies the registry connection on macOS before DNS can fail. Linux and the
/// Windows run account both fail at DNS.
#[must_use]
#[inline]
pub fn miss_marker(os: &str) -> &'static str {
    if os == "macos" {
        MACOS_DENIED_MARKER
    } else {
        MISS_MARKER
    }
}

fn at<'a>(value: &'a Value, pointer: &str) -> &'a Value {
    value.pointer(pointer).unwrap_or(&NULL)
}

fn set(value: &mut Value, key: &str, field: Value) {
    if let Some(object) = value.as_object_mut() {
        let _unused1 = object.insert(key.to_owned(), field);
    }
}

fn strings(value: &Value, key: &str) -> Result<Vec<String>, String> {
    value
        .get(key)
        .unwrap_or(&NULL)
        .as_array()
        .ok_or_else(|| format!("manifest field {key} must be a list"))?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("manifest field {key} holds a non-string"))
        })
        .collect()
}

fn string(value: &Value, key: &str) -> Result<String, String> {
    match value.get(key).and_then(Value::as_str) {
        Some(text) if !text.is_empty() => Ok(text.to_owned()),
        _ => Err(format!("manifest field {key} must be a non-empty string")),
    }
}

/// Rejects a consumer path that is absolute or climbs out of the workspace.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn checked_dest(dest: &str) -> Result<String, String> {
    let bad = dest.is_empty()
        || dest.starts_with('/')
        || dest.contains('\\')
        || dest
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if bad {
        return Err(format!(
            "consumer path {dest:?} must stay inside the workspace"
        ));
    }
    Ok(dest.to_owned())
}

/// Names the probe that builds one expected-failure target.
#[must_use]
#[inline]
pub fn failure_probe_name(label: &str) -> String {
    let body: String = label
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    format!("fails_{body}")
}

fn parse_failures(value: &Value) -> Result<Vec<(String, String)>, String> {
    let mut failures = Vec::new();
    for (label, marker) in at(value, "/failures")
        .as_object()
        .ok_or_else(|| "manifest field failures must be a map".to_owned())?
    {
        if !label.starts_with("//") {
            return Err(format!("failure target {label} must be a //label"));
        }
        let text = marker
            .as_str()
            .filter(|text| !text.is_empty())
            .ok_or_else(|| format!("failure target {label} needs a non-empty marker"))?;
        failures.push((label.clone(), text.to_owned()));
    }
    failures.sort();
    let mut names: Vec<String> = failures
        .iter()
        .map(|entry| {
            let label = &entry.0;
            failure_probe_name(label)
        })
        .collect();
    names.sort();
    if let Some(pair) = names
        .iter()
        .zip(names.iter().skip(1))
        .find(|&(left, right)| left == right)
    {
        return Err(format!(
            "two failure targets share the probe name {}",
            pair.0
        ));
    }
    Ok(failures)
}

fn parse_coverage(
    value: &Value,
    files: &[(PathBuf, String)],
) -> Result<(Vec<String>, Vec<String>), String> {
    let coverage = strings(value, "coverage")?;
    if let Some(bad) = coverage.iter().find(|pattern| !pattern.starts_with("//")) {
        return Err(format!(
            "coverage pattern {bad} must be a positive //pattern"
        ));
    }
    let covered = strings(value, "covered")?;
    if coverage.is_empty() != covered.is_empty() {
        return Err("manifest fields coverage and covered must be set together".to_owned());
    }
    for path in &covered {
        let _unused2 = checked_dest(path)?;
        if !files.iter().any(|entry| {
            let dest = &entry.1;
            dest == path
        }) {
            return Err(format!("covered path {path} is not a consumer file"));
        }
    }
    Ok((coverage, covered))
}

fn parse_lint_findings(value: &Value) -> Result<Vec<(String, u64)>, String> {
    let Some(map) = at(value, "/lint_findings").as_object() else {
        return Ok(Vec::new());
    };
    let mut findings = Vec::new();
    for (key, count) in map {
        if !key.contains(':') {
            return Err(format!("lint_findings key {key} must be tool:rule"));
        }
        let parsed = count
            .as_str()
            .and_then(|text| text.parse::<u64>().ok())
            .ok_or_else(|| format!("lint_findings count for {key} must be a whole number"))?;
        findings.push((key.clone(), parsed));
    }
    findings.sort();
    Ok(findings)
}

/// Parses the manifest a qualification target writes, resolving paths against `base`.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn parse_manifest(text: &str, base: &Path) -> Result<Manifest, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|err| format!("manifest is not JSON: {err}"))?;
    let mut files = Vec::new();
    for entry in at(&value, "/files")
        .as_array()
        .ok_or_else(|| "manifest field files must be a list".to_owned())?
    {
        let src = at(entry, "/src")
            .as_str()
            .ok_or_else(|| "manifest file entry needs src".to_owned())?;
        let dest = at(entry, "/dest")
            .as_str()
            .ok_or_else(|| "manifest file entry needs dest".to_owned())?;
        files.push((base.join(src), checked_dest(dest)?));
    }
    let patterns = strings(&value, "patterns")?;
    if patterns.is_empty() {
        return Err("manifest names no consumer target patterns".to_owned());
    }
    if let Some(negative) = patterns.iter().find(|pattern| pattern.starts_with('-')) {
        return Err(format!(
            "manifest pattern {negative} is negative; list only the targets to qualify"
        ));
    }
    let languages = strings(&value, "languages")?;
    if languages.is_empty() {
        return Err("manifest names no languages".to_owned());
    }
    let failures = parse_failures(&value)?;
    let (coverage, covered) = parse_coverage(&value, &files)?;
    let fragment = at(&value, "/module_fragment").as_str().unwrap_or("");
    let compiler = match at(&value, "/compiler/name")
        .as_str()
        .filter(|name| !name.is_empty())
    {
        Some(name) => Some((
            name.to_owned(),
            string(at(&value, "/compiler"), "producer")?,
        )),
        None => None,
    };
    let repo_name = string(&value, "repo_name")?;
    let module_fragment = if fragment.is_empty() {
        None
    } else {
        Some(base.join(fragment))
    };
    Ok(Manifest {
        bazelversion: base.join(string(&value, "bazelversion")?),
        compiler,
        coverage,
        covered,
        dx: base.join(string(&value, "dx")?),
        failures,
        fetch_fails: at(&value, "/fetch_fails").as_bool().unwrap_or(false),
        files,
        generate: at(&value, "/generate").as_bool().unwrap_or(false),
        label: string(&value, "label")?,
        languages,
        lint_findings: parse_lint_findings(&value)?,
        module: string(&value, "module")?,
        module_file: base.join(string(&value, "module_file")?),
        module_fragment,
        patterns,
        platform: at(&value, "/platform").as_str().unwrap_or("").to_owned(),
        repo_name,
        workspace_dir: checked_dest(&string(&value, "workspace_dir")?)?,
    })
}

/// Returns the leak package that proves each isolation boundary.
#[must_use]
#[inline]
pub fn leaks_build(tool: &str) -> String {
    format!(
        "genrule(\n    name = \"ambient_tool\",\n    outs = [\"ambient_tool.txt\"],\n    cmd = \"{tool} --version > $@\",\n    tags = [\"manual\"],\n)\n\ngenrule(\n    name = \"home_config\",\n    outs = [\"home_config.txt\"],\n    cmd = \"test \\\"$${{DX_HOME_CONFIG:-absent}}\\\" = present || {{ echo dx-hermetic: home config $${{DX_HOME_CONFIG:-absent}} >&2; exit 1; }}; echo present > $@\",\n    tags = [\"manual\"],\n)\n\ngenrule(\n    name = \"network\",\n    outs = [\"network.txt\"],\n    cmd = \"exec 3<>/dev/tcp/1.1.1.1/443 && echo connected > $@\",\n    tags = [\n        \"manual\",\n        \"requires-network\",\n    ],\n)\n"
    )
}

/// Returns the leak package with PowerShell genrules, for a Windows host.
#[must_use]
#[inline]
pub fn leaks_build_windows(tool: &str) -> String {
    let ambient = format!("{tool} --version | Out-File -FilePath '$@'; exit $$LASTEXITCODE");
    let home = "if ($$env:DX_HOME_CONFIG -eq 'present') { Set-Content -Path '$@' -Value present } else { [Console]::Error.WriteLine('dx-hermetic: home config absent'); exit 1 }";
    let network = "try { $$null = New-Object System.Net.Sockets.TcpClient('1.1.1.1', 443); Set-Content -Path '$@' -Value connected } catch { $$e = $$_.Exception; if ($$e.InnerException) { $$e = $$e.InnerException }; [Console]::Error.WriteLine('connect failed: os error ' + $$e.NativeErrorCode); exit 1 }";
    format!(
        "genrule(\n    name = \"ambient_tool\",\n    outs = [\"ambient_tool.txt\"],\n    cmd_ps = \"{ambient}\",\n    tags = [\"manual\"],\n)\n\ngenrule(\n    name = \"home_config\",\n    outs = [\"home_config.txt\"],\n    cmd_ps = \"{home}\",\n    tags = [\"manual\"],\n)\n\ngenrule(\n    name = \"network\",\n    outs = [\"network.txt\"],\n    cmd_ps = \"{network}\",\n    tags = [\n        \"manual\",\n        \"requires-network\",\n    ],\n)\n"
    )
}

/// Returns the leak package for the host this qualification runs on.
#[must_use]
#[inline]
pub fn leaks_build_host(tool: &str) -> String {
    if cfg!(windows) {
        leaks_build_windows(tool)
    } else {
        leaks_build(tool)
    }
}

/// Reports whether one probe ended the way the qualification requires.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn verdict(expect: &Expect, exit: i32, log: &str) -> Result<(), String> {
    match *expect {
        Expect::Pass if exit == 0 => Ok(()),
        Expect::Pass => Err(format!("exited {exit}, want 0")),
        Expect::Findings if exit == 0 || exit == 1 => Ok(()),
        Expect::Findings => Err(format!("exited {exit}, want 0 or 1")),
        Expect::Fail(_) if exit == 0 => Err("succeeded, want a failure".to_owned()),
        Expect::Fail(ref marker) if log.contains(marker.as_str()) => Ok(()),
        Expect::Fail(ref marker) => Err(format!("exited {exit} without {marker:?}")),
    }
}

/// Names a core WebAssembly module wasm32, or None for any other file.
#[must_use]
#[inline]
pub fn wasm_machine(head: &[u8]) -> Option<String> {
    head.starts_with(b"\0asm\x01\0\0\0")
        .then(|| "wasm32".to_owned())
}

/// Reads the home directory of one user from passwd text.
#[must_use]
#[inline]
pub fn passwd_home(passwd: &str, uid: u32) -> Option<PathBuf> {
    passwd.lines().find_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        (fields.len() >= 7 && fields.get(2) == Some(&uid.to_string().as_str()))
            .then(|| fields.get(5).map(PathBuf::from))
            .flatten()
    })
}

/// Reads the real user or group id from /proc/self/status text.
#[must_use]
#[inline]
pub fn status_id(status: &str, key: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix(key))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|id| id.parse().ok())
}

fn versioned(entry: &str, name: &str) -> bool {
    entry
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|rest| rest.starts_with(|ch: char| ch.is_ascii_digit()))
}

/// Finds every ambient tool and its versioned variants under the given directories, resolved and deduplicated.
#[inline]
pub fn ambient_tools(dirs: &[PathBuf], names: &[&str]) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for name in names {
        for dir in dirs {
            let mut entries = vec![(*name).to_owned()];
            if let Ok(listing) = fs::read_dir(dir) {
                let mut extra: Vec<String> = listing
                    .filter_map(Result::ok)
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|entry| versioned(entry, name))
                    .collect();
                extra.sort();
                entries.extend(extra);
            }
            for entry in entries {
                let file = format!("{entry}{EXE_SUFFIX}");
                let Some(real) = canonical(&dir.join(&file)) else {
                    continue;
                };
                if real.is_file() && !found.iter().any(|held| held.1 == real) {
                    found.push((entry, real));
                }
            }
        }
    }
    found
}

fn covers(outer: &Path, inner: &Path) -> bool {
    inner.starts_with(outer)
}

/// Quotes a path for a sandbox profile string, resolving symlinks like `/var`.
fn profile_path(path: &Path) -> String {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    real.to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

/// Appends one line to `logs/timeline.log`, which survives a qualification killed by a timeout.
fn timeline(out: &Path, line: &str) {
    use std::io::Write as _;
    let logs = out.join("logs");
    if let Err(err) = fs::create_dir_all(&logs) {
        eprintln!("cannot create {}: {err}", logs.display());
        return;
    }
    let path = logs.join("timeline.log");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path)
        && let Err(err) = writeln!(file, "{line}")
    {
        eprintln!("cannot write {}: {err}", path.display());
    }
}

/// Copies Bazel's newest `command-*.profile.gz` trace in `output_base` to `dest`, if any.
#[inline]
pub fn copy_latest_profile(output_base: &Path, dest: &Path) {
    let Ok(entries) = fs::read_dir(output_base) else {
        return;
    };
    let newest = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("command-") && name.ends_with(".profile.gz")
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .max_by_key(|entry| {
            let modified = &entry.0;
            *modified
        });
    if let Some((_, path)) = newest
        && let Err(err) = fs::copy(&path, dest)
    {
        eprintln!(
            "cannot copy {} to {}: {err}",
            path.display(),
            dest.display()
        );
    }
}

/// The real user and group id: /proc/self/status on Linux, `id` elsewhere.
fn real_ids() -> Result<(u32, u32), String> {
    if cfg!(windows) {
        return Ok((0, 0));
    }
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        let uid = status_id(&status, "Uid:").ok_or("no Uid in /proc/self/status")?;
        let gid = status_id(&status, "Gid:").ok_or("no Gid in /proc/self/status")?;
        return Ok((uid, gid));
    }
    let id = |flag: &str| -> Result<u32, String> {
        let out = Command::new("/usr/bin/id")
            .arg(flag)
            .output()
            .map_err(|err| format!("cannot run id {flag}: {err}"))?;
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse()
            .map_err(|err| format!("bad id {flag} output: {err}"))
    };
    Ok((id("-u")?, id("-g")?))
}

/// Runs one command, capturing its exit code and output.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn capture(mut command: Command) -> Result<Outcome, String> {
    let output = command
        .output()
        .map_err(|err| format!("cannot start {command:?}: {err}"))?;
    Ok(Outcome {
        exit: output.status.code().unwrap_or(-1),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
    })
}

/// Builds the cquery expression for the non-manual targets the patterns name.
#[must_use]
#[inline]
pub fn built_query(patterns: &[String]) -> String {
    let all = patterns.join(" + ");
    format!("({all}) except attr(tags, \"\\bmanual\\b\", {all})")
}

/// Hashes and identifies every output file cquery listed.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn artifacts(workspace: &Path, listed: &str) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for line in listed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let path = workspace.join(line);
        if path.is_dir() {
            continue;
        }
        let bytes =
            fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        out.push(json!({
            "path": line,
            "bytes": bytes.len(),
            "sha256": sha256_hex(&bytes),
            "machine": dx_binfmt::machine(&bytes).or_else(|| wasm_machine(&bytes)),
            "producers": dx_binfmt::producers(&bytes),
        }));
    }
    if out.is_empty() {
        return Err("cquery listed no consumer artifacts".to_owned());
    }
    Ok(out)
}

/// The extra action flags the ambient-tool probe needs on Windows.
///
/// The strict action PATH has no shim directory, so the ambient-tool action takes the isolated
/// PATH, where the ambient tool resolves to the shim. It also takes PATHEXT: the strict env drops
/// it, and without it PowerShell does not resolve the `.cmd` shim.
#[must_use]
#[inline]
pub fn leak_flags(name: &str) -> Vec<String> {
    if cfg!(windows) && name == "ambient_tool" {
        vec![
            "--action_env=PATH".to_owned(),
            "--action_env=PATHEXT".to_owned(),
        ]
    } else {
        Vec::new()
    }
}

fn probe_expectation(name: &str, os: &str) -> (&'static str, &'static str) {
    let (ambient, network, home) = markers(os);
    match name {
        "ambient_tool" => ("fail", ambient),
        "network" => ("fail", network),
        "home_config" => ("fail", home),
        "cache_miss" => ("fail", miss_marker(os)),
        _ => ("pass", ""),
    }
}

fn unique_machines(artifacts: &[Value]) -> Vec<String> {
    let mut machines: Vec<String> = artifacts
        .iter()
        .filter_map(|artifact| at(artifact, "/machine").as_str().map(str::to_owned))
        .collect();
    machines.sort();
    machines.dedup();
    machines
}

/// Turns coverage patterns into the workspace path prefixes they own.
#[must_use]
#[inline]
pub fn owned_prefixes(coverage: &[String]) -> Vec<String> {
    coverage
        .iter()
        .map(|pattern| {
            let body = pattern.trim_start_matches("//");
            let package = match body.strip_suffix("...") {
                Some(rest) => rest.trim_end_matches('/'),
                None => body.split(':').next().unwrap_or_default(),
            };
            if package.is_empty() {
                String::new()
            } else {
                format!("{package}/")
            }
        })
        .collect()
}

/// Reads the per-file line counts of an LCOV report.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn coverage_sources(report: &str) -> Result<Vec<CoveredSource>, String> {
    let files = dx_lcov::parse_lcov(report).map_err(|err| format!("coverage report: {err}"))?;
    Ok(files
        .into_iter()
        .map(|(path, hits)| CoveredSource {
            lines_found: hits.lines.len() as u64,
            lines_hit: hits.lines.values().filter(|count| **count > 0).count() as u64,
            path,
        })
        .collect())
}

/// Reads coverage sources back from recorded evidence.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn sources_from_json(value: &Value) -> Result<Vec<CoveredSource>, String> {
    value
        .as_array()
        .ok_or_else(|| "evidence records no coverage sources".to_owned())?
        .iter()
        .map(|source| {
            Ok(CoveredSource {
                lines_found: at(source, "/lines_found")
                    .as_u64()
                    .ok_or_else(|| "coverage source has no lines_found".to_owned())?,
                lines_hit: at(source, "/lines_hit")
                    .as_u64()
                    .ok_or_else(|| "coverage source has no lines_hit".to_owned())?,
                path: at(source, "/path")
                    .as_str()
                    .ok_or_else(|| "coverage source has no path".to_owned())?
                    .to_owned(),
            })
        })
        .collect()
}

fn source_package_path(path: &str) -> &str {
    let parts: Vec<&str> = path.splitn(4, '/').collect();
    match parts.as_slice() {
        ["bazel-out", _, "bin", rest] => rest,
        _ => path,
    }
}

/// Checks a coverage report holds only owned consumer sources and hits every covered one.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn check_coverage(sources: &[CoveredSource], manifest: &Manifest) -> Result<(), String> {
    if sources.is_empty() {
        return Err("coverage report has no source files".to_owned());
    }
    let prefixes = owned_prefixes(&manifest.coverage);
    for source in sources {
        let path = source.path.as_str();
        if path.starts_with('/')
            || Path::new(path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
            || Path::new(path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("class"))
            || path.split('/').any(|part| part == "external")
        {
            return Err(format!("coverage report names a non-source file {path}"));
        }
        let owned = source_package_path(path);
        if !prefixes
            .iter()
            .any(|prefix| owned.starts_with(prefix.as_str()))
        {
            return Err(format!(
                "coverage report names {path} outside the coverage patterns"
            ));
        }
    }
    for path in &manifest.covered {
        let Some(source) = sources.iter().find(|source| source.path == *path) else {
            return Err(format!("coverage report misses {path}"));
        };
        if source.lines_hit == 0 {
            return Err(format!("coverage report shows no hit lines in {path}"));
        }
    }
    Ok(())
}

/// Counts the `tool:rule` pairs of the diagnostic events in `dx lint --output json` stdout.
#[must_use]
#[inline]
pub fn lint_counts(stdout: &str) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    for event in stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
    {
        if at(&event, "/event") != "diagnostic" {
            continue;
        }
        if let (Some(tool), Some(rule)) =
            (at(&event, "/tool").as_str(), at(&event, "/rule").as_str())
        {
            *counts.entry(format!("{tool}:{rule}")).or_insert(0) += 1;
        }
    }
    counts
}

fn check_lint(recorded: &Value, want: &[(String, u64)]) -> Result<(), String> {
    let mut got: Vec<(String, u64)> = recorded
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(key, count)| (key.clone(), count.as_u64().unwrap_or(u64::MAX)))
                .collect()
        })
        .unwrap_or_default();
    got.sort();
    if got != want {
        return Err(format!("lint findings {got:?} disagree with {want:?}"));
    }
    Ok(())
}

fn required_probes<'a>(manifest: &'a Manifest, os: &str) -> Vec<(String, &'a str, &'a str, Net)> {
    let mut required: Vec<(String, &str, &str, Net)> = Vec::new();
    if manifest.fetch_fails {
        for entry in &manifest.failures {
            let (label, marker) = (&entry.0, &entry.1);
            required.push((failure_probe_name(label), "fail", marker, Net::Denied));
        }
        return required;
    }
    if manifest.generate {
        required.push(("dx_generate".to_owned(), "pass", "", Net::Allowed));
    }
    required.extend(REQUIRED_PROBES.iter().map(|name| {
        let (expect, marker) = probe_expectation(name, os);
        let net = if *name == "fetch" {
            Net::Allowed
        } else {
            Net::Denied
        };
        ((*name).to_owned(), expect, marker, net)
    }));
    if !manifest.coverage.is_empty() {
        required.push(("fetch_coverage".to_owned(), "pass", "", Net::Allowed));
        required.push(("coverage".to_owned(), "pass", "", Net::Denied));
        for name in DX_PROBES {
            required.push(((*name).to_owned(), "pass", "", Net::Denied));
        }
    }
    if !manifest.lint_findings.is_empty() {
        required.push(("dx_lint".to_owned(), "pass", "", Net::Denied));
    }
    for entry in &manifest.failures {
        let (label, marker) = (&entry.0, &entry.1);
        required.push((failure_probe_name(label), "fail", marker, Net::Denied));
    }
    required
}

/// Checks evidence against the commit and the manifest it must describe.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn verify_evidence(evidence: &Value, commit: &str, manifest: &Manifest) -> Result<(), String> {
    verify_evidence_header(evidence, commit, manifest)?;
    verify_probes(evidence, manifest)?;
    if !manifest.coverage.is_empty() {
        check_coverage(
            &sources_from_json(at(evidence, "/coverage/sources"))?,
            manifest,
        )?;
    }
    if !manifest.lint_findings.is_empty() {
        check_lint(at(evidence, "/lint"), &manifest.lint_findings)?;
    }
    if manifest.fetch_fails {
        if *at(evidence, "/downloads") != json!([]) {
            return Err(format!(
                "a consumer that fails at fetch downloaded {}",
                at(evidence, "/downloads")
            ));
        }
        return Ok(());
    }
    let artifacts = at(evidence, "/artifacts")
        .as_array()
        .cloned()
        .unwrap_or_default();
    if artifacts.is_empty() {
        return Err("evidence names no built artifacts".to_owned());
    }
    for artifact in &artifacts {
        let digest = at(artifact, "/sha256").as_str().unwrap_or_default();
        if digest.len() != 64 || !digest.bytes().all(|item| item.is_ascii_hexdigit()) {
            return Err(format!("artifact {} has no sha256", at(artifact, "/path")));
        }
    }
    if *at(evidence, "/target/machines") != json!(unique_machines(&artifacts)) {
        return Err("evidence target machines disagree with its artifacts".to_owned());
    }
    if let Some((name, producer)) = manifest.compiler.as_ref() {
        check_compiler(name, producer, &artifacts)?;
    }
    let native = manifest
        .languages
        .iter()
        .any(|language| NATIVE_LANGUAGES.contains(&language.as_str()));
    if native && unique_machines(&artifacts).is_empty() {
        return Err("evidence names no native artifact machine".to_owned());
    }
    Ok(())
}

fn verify_evidence_header(
    evidence: &Value,
    commit: &str,
    manifest: &Manifest,
) -> Result<(), String> {
    let label = manifest.label.as_str();
    let languages = manifest.languages.as_slice();
    if at(evidence, "/schema") != SCHEMA {
        return Err(format!("evidence schema must be {SCHEMA}"));
    }
    if at(evidence, "/qualification") != label {
        return Err(format!(
            "evidence describes {}, want {label}",
            at(evidence, "/qualification")
        ));
    }
    if at(evidence, "/rules_dx/commit") != commit {
        return Err(format!(
            "evidence is stale: it records commit {}, want {commit}",
            at(evidence, "/rules_dx/commit")
        ));
    }
    if *at(evidence, "/rules_dx/dirty") != false {
        return Err(format!(
            "evidence came from a tree with uncommitted changes: {}",
            at(evidence, "/rules_dx/changes")
        ));
    }
    let recorded: Vec<&str> = at(evidence, "/languages")
        .as_array()
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if languages.is_empty() || recorded != languages {
        return Err(format!(
            "evidence languages {} disagree with the required {languages:?}",
            at(evidence, "/languages")
        ));
    }
    if at(evidence, "/result") != "qualified" {
        return Err(format!("evidence result is {}", at(evidence, "/result")));
    }
    for key in ["os", "arch", "kernel"] {
        if at(evidence, &format!("/host/{key}"))
            .as_str()
            .unwrap_or_default()
            .is_empty()
        {
            return Err(format!("evidence names no host {key}"));
        }
    }
    Ok(())
}

fn verify_probes(evidence: &Value, manifest: &Manifest) -> Result<(), String> {
    let probes = at(evidence, "/probes")
        .as_array()
        .cloned()
        .unwrap_or_default();
    for (name, expect, marker, net) in required_probes(
        manifest,
        at(evidence, "/exec/os").as_str().unwrap_or("linux"),
    ) {
        let Some(probe) = probes
            .iter()
            .find(|probe| at(probe, "/name") == name.as_str())
        else {
            return Err(format!("evidence is missing required probe {name}"));
        };
        if at(probe, "/verdict") != "ok" {
            return Err(format!("required probe {name} did not hold"));
        }
        if at(probe, "/expect") != expect || at(probe, "/marker") != marker {
            return Err(format!(
                "required probe {name} recorded expect {} marker {}, want {expect} {marker:?}",
                at(probe, "/expect"),
                at(probe, "/marker")
            ));
        }
        if net == Net::Denied && at(probe, "/network") != "denied" {
            return Err(format!("required probe {name} ran with network"));
        }
    }
    for entry in &manifest.failures {
        let label = &entry.0;
        let name = failure_probe_name(label);
        let built = probes
            .iter()
            .filter(|probe| at(probe, "/name") == name.as_str())
            .all(|probe| {
                at(probe, "/argv")
                    .as_array()
                    .is_some_and(|argv| argv.iter().any(|arg| arg == label.as_str()))
            });
        if !built {
            return Err(format!("probe {name} did not build {label}"));
        }
    }
    Ok(())
}

fn check_compiler(name: &str, producer: &str, artifacts: &[Value]) -> Result<(), String> {
    let mut signed = 0usize;
    for artifact in artifacts {
        let found: Vec<&str> = at(artifact, "/producers")
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if found.is_empty() {
            continue;
        }
        signed += 1;
        if !found.contains(&producer) {
            return Err(format!(
                "artifact {} was not built by {name} ({producer:?}); its producers are {found:?}",
                at(artifact, "/path")
            ));
        }
    }
    if signed == 0 {
        return Err(format!(
            "no artifact names its producer, so {name} ({producer:?}) is unproven"
        ));
    }
    Ok(())
}

fn git(source: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(dx_test_scratch::git_program());
    let _unused25 = command.arg("-C").arg(source).args(args);
    let outcome = capture(command)?;
    if outcome.exit != 0i32 {
        return Err(format!("git {args:?} failed: {}", outcome.stderr));
    }
    Ok(outcome.stdout.trim().to_owned())
}

fn native(path: &Path) -> bool {
    use std::io::Read as _;
    let mut head = [0u8; 20];
    if File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_err()
    {
        return false;
    }
    let mach_o = [
        b"\xcf\xfa\xed\xfe".as_slice(),
        b"\xfe\xed\xfa\xcf",
        b"\xca\xfe\xba\xbe",
    ]
    .iter()
    .any(|magic| head.starts_with(magic));
    mach_o
        || head.starts_with(b"MZ")
        || (head.starts_with(b"\x7fELF") && dx_binfmt::machine(&head).is_some())
}

fn read_head(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let mut head = Vec::new();
    let _unused42 = File::open(path)
        .and_then(|file| file.take(4096).read_to_end(&mut head))
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    Ok(head)
}

/// Whether Windows can load the image at another base: a PE with relocations stripped
/// (COFF Characteristics bit 0x1) cannot, and an `AppContainer` always relocates.
#[must_use]
#[inline]
pub fn relocatable(head: &[u8]) -> bool {
    if !head.starts_with(b"MZ") {
        return true;
    }
    let Some(pe) = head
        .get(0x3c..0x40)
        .and_then(|item| <[u8; 4]>::try_from(item).ok())
        .map(|item| u32::from_le_bytes(item) as usize)
    else {
        return true;
    };
    if head.get(pe..pe + 4) != Some(b"PE\0\0".as_slice()) {
        return true;
    }
    head.get(pe + 22)
        .is_none_or(|characteristics| characteristics & 0x1 == 0)
}

/// The Bazel binary `bazelisk --print_env` resolved: `BAZEL_REAL` when a wrapper is configured, otherwise the directory bazelisk puts first on the `PATH` it prints.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn bazel_real(stdout: &str) -> Result<PathBuf, String> {
    let lookup = |key: &str| {
        stdout.lines().find_map(|line| {
            let (name, found) = line.trim_end().split_once('=')?;
            Some(found)
                .filter(|found| name.eq_ignore_ascii_case(key) && !found.is_empty())
                .map(str::to_owned)
        })
    };
    if let Some(real) = lookup("BAZEL_REAL") {
        return Ok(PathBuf::from(real));
    }
    lookup("PATH")
        .and_then(|path| path.split(';').next().map(str::to_owned))
        .filter(|dir| !dir.is_empty())
        .map(|dir| Path::new(&dir).join(format!("bazel{EXE_SUFFIX}")))
        .ok_or_else(|| "bazelisk --print_env printed neither BAZEL_REAL nor PATH".to_owned())
}

fn find_bazelisk(chosen: Option<&str>, path: &str) -> Result<PathBuf, String> {
    if let Some(chosen) = chosen.filter(|chosen| !chosen.is_empty()) {
        let mut chosen = PathBuf::from(chosen);
        let exe = PathBuf::from(format!("{}{}", chosen.display(), EXE_SUFFIX));
        if !EXE_SUFFIX.is_empty() && chosen.extension().is_none() && exe.is_file() {
            chosen = exe;
        }
        if !native(&chosen) {
            return Err(format!(
                "DX_HERMETIC_BAZELISK {} is not a native bazelisk binary; a wrapper script would run outside the isolation",
                chosen.display()
            ));
        }
        return Ok(chosen);
    }
    for name in ["bazelisk", "bazel"] {
        for dir in env::split_paths(path).filter(|dir| !dir.as_os_str().is_empty()) {
            let candidate = dir.join(format!("{name}{EXE_SUFFIX}"));
            if candidate.is_file() && native(&candidate) {
                return Ok(candidate);
            }
        }
    }
    Err("no native bazelisk: set DX_HERMETIC_BAZELISK or put bazelisk on PATH".to_owned())
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    fs::write(path, text).map_err(|err| format!("cannot write {}: {err}", path.display()))
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|err| format!("cannot copy {} to {}: {err}", from.display(), to.display()))
}

/// Derives the consumer BUILD file from a repository one: `rules_dx` renamed, repository-only statements dropped.
#[must_use]
#[inline]
pub fn consumer_build(text: &str, repo_name: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut depth = 0i32;
    for line in text.lines() {
        let drop = if depth > 0i32 {
            true
        } else {
            (line.starts_with("package(") && line != "package(default_visibility = _PUBLIC)")
                || line.starts_with("exports_files(")
                || line.starts_with("real_source_target(")
                || (line.starts_with("load(") && line.contains("//core/quality:fixtures.bzl"))
        };
        if drop {
            depth += i32::try_from(line.matches('(').count()).unwrap_or(i32::MAX)
                - i32::try_from(line.matches(')').count()).unwrap_or(i32::MAX);
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("visibility = ") && trimmed.ends_with("],") {
            continue;
        }
        out.push(line.replace("@rules_dx//", &format!("@{repo_name}//")));
    }
    let mut joined = String::new();
    for line in out {
        if line.is_empty() && (joined.is_empty() || joined.ends_with("\n\n")) {
            continue;
        }
        joined.push_str(&line);
        joined.push('\n');
    }
    format!("{}\n", joined.trim_end())
}

#[cfg(unix)]
fn executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, Permissions::from_mode(0o755))
        .map_err(|err| format!("cannot mark {} executable: {err}", path.display()))
}

/// The ids of the `dx_licenses.accept(ids = [...])` tags in a module fragment.
fn accepted_licenses(fragment: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for line in fragment.lines() {
        let Some(rest) = line.trim().strip_prefix("dx_licenses.accept(") else {
            continue;
        };
        let body = rest.split(']').next().unwrap_or_default();
        let list = body.split('[').nth(1).unwrap_or_default();
        ids.extend(
            list.split(',')
                .map(|id| id.trim().trim_matches('"'))
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
        );
    }
    ids
}

fn without_license_tags(fragment: &str) -> String {
    fragment
        .lines()
        .filter(|line| {
            let line = line.trim();
            !line.starts_with("dx_licenses.accept(") && !line.starts_with("dx_licenses = ")
        })
        .fold(String::new(), |mut text, line| {
            text.push_str(line);
            text.push('\n');
            text
        })
}

fn run_init(manifest: &Manifest, workspace: &Path) -> Result<(), String> {
    let workspace_text = workspace.to_string_lossy().into_owned();
    let mut args = vec![
        "init".to_owned(),
        "--apply".to_owned(),
        "--no-generate".to_owned(),
        "--workspace".to_owned(),
        workspace_text,
    ];
    if let Some(path) = manifest.module_fragment.as_ref() {
        let fragment = fs::read_to_string(path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        for id in accepted_licenses(&fragment) {
            args.push("--accept-license".to_owned());
            args.push(id);
        }
    }
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let init = dx_testing::run(&manifest.dx, &arg_refs, &[])
        .map_err(|err| format!("cannot run dx init: {err}"))?;
    if !init.status.success() {
        return Err(format!("dx init failed: {}", init.combined()));
    }
    Ok(())
}

fn materialize_init(manifest: &Manifest, workspace: &Path, source: &Path) -> Result<(), String> {
    run_init(manifest, workspace)?;
    let snippet = fs::read_to_string(workspace.join("MODULE.bazel"))
        .map_err(|err| format!("dx init wrote no MODULE.bazel: {err}"))?;
    let raw_fragment = match &manifest.module_fragment {
        Some(path) => fs::read_to_string(path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?,
        None => String::new(),
    };
    let fragment = without_license_tags(&raw_fragment);
    let composed = compose_module(
        &snippet,
        &manifest.module,
        &manifest.repo_name,
        &fragment,
        source,
    )?;
    // A floor search resolves candidate versions: DX_CONSUMER_OVERRIDES=module=version,...
    let module = match env::var(dx_floor::OVERRIDES_ENV) {
        Ok(spec) if !spec.trim().is_empty() => {
            dx_floor::apply_overrides(&composed, &dx_floor::parse_pairs(&spec)?)?
        }
        _ => composed,
    };
    write(&workspace.join("MODULE.bazel"), &module)?;
    let _unused26 = write_user_patches(workspace, &APPLE_SUPPORT_SKIP)?;
    copy(&manifest.bazelversion, &workspace.join(".bazelversion"))
}

/// Points the preset `dx init` wrote at the repo name the composed MODULE.bazel gives `rules_dx`.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn rename_preset(workspace: &Path, repo_name: &str) -> Result<(), String> {
    let path = workspace.join(dx_preset::PRESET_FILE);
    let text = fs::read_to_string(&path)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    write(
        &path,
        &text.replace("@rules_dx//", &format!("@{repo_name}//")),
    )
}

/// Builds the consumer workspace with the public dx entry point and its own files.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn materialize(
    manifest: &Manifest,
    workspace: &Path,
    source: &Path,
    ambient: &str,
) -> Result<(), String> {
    fs::create_dir_all(workspace)
        .map_err(|err| format!("cannot create {}: {err}", workspace.display()))?;
    let repo = &manifest.repo_name;
    materialize_init(manifest, workspace, source)?;
    for entry in &manifest.files {
        let (src, dest) = (&entry.0, &entry.1);
        if dest.ends_with("BUILD.bazel") {
            let text = fs::read_to_string(src)
                .map_err(|err| format!("cannot read {}: {err}", src.display()))?;
            write(&workspace.join(dest), &consumer_build(&text, repo))?;
        } else {
            copy(src, &workspace.join(dest))?;
        }
    }
    // The composed MODULE.bazel stays.
    let module_path = workspace.join("MODULE.bazel");
    let module = fs::read_to_string(&module_path)
        .map_err(|err| format!("cannot read {}: {err}", module_path.display()))?;
    run_init(manifest, workspace)?;
    write(&module_path, &module)?;
    rename_preset(workspace, repo)?;
    write(
        &workspace.join(LEAKS_PACKAGE).join("BUILD.bazel"),
        &leaks_build_host(ambient),
    )
}

fn windows_build() -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let root = env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_owned());
    let cmd = Path::new(&root).join("System32").join("cmd.exe");
    let out = Command::new(cmd).args(["/c", "ver"]).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let start = text.find("[Version ")? + "[Version ".len();
    let rest = text.get(start..)?;
    Some(rest.get(..rest.find(']')?)?.to_owned())
}

fn host() -> Value {
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .filter(|release| !release.trim().is_empty())
        .or_else(|| {
            let out = Command::new("uname").arg("-r").output().ok()?;
            String::from_utf8(out.stdout).ok()
        })
        .or_else(windows_build)
        .unwrap_or_default();
    json!({
        "os": OS,
        "arch": ARCH,
        "kernel": kernel.trim(),
    })
}

/// Where a qualification runs.
///
/// Windows gets a short root on the drive of `tmp`, because bsdtar changes into each npm package
/// directory and `SetCurrentDirectory` stops at 258 characters; the nested execroot under
/// `TEST_TMPDIR` is too deep for that.
#[must_use]
#[inline]
pub fn qualification_root_for(tmp: &Path, windows: bool) -> PathBuf {
    let text = tmp.to_string_lossy();
    let drive = match text.as_bytes() {
        [letter, b':', ..] if windows && letter.is_ascii_alphabetic() => text.get(..2),
        _ => None,
    };
    let digest = sha256_hex(text.as_bytes());
    match (drive, digest.get(..6)) {
        (Some(drive), Some(short)) => PathBuf::from(format!("{drive}\\q\\{short}")),
        _ => tmp.join("qualification"),
    }
}

#[must_use]
/// Implements qualification root.
#[inline]
pub fn qualification_root(tmp: &Path) -> PathBuf {
    qualification_root_for(tmp, cfg!(windows))
}

/// The startup flags of every nested Bazel. On Windows the output base is a sibling of
/// `output_root` named by its first letter (`cold` gets `c`) instead of Bazel's 32-character
/// hash under it, for the same path length reason.
fn startup_flags_for(output_root: &Path, windows: bool) -> Vec<String> {
    let root = output_root.display().to_string();
    let mut flags = vec![
        "--nosystem_rc".to_owned(),
        format!("--output_user_root={root}"),
    ];
    if windows {
        flags.push(format!(
            "--output_base={}",
            windows_output_base(output_root)
        ));
    }
    flags
}

/// The Windows output base for `output_root`: its parent plus the first letter of its name.
fn windows_output_base(output_root: &Path) -> String {
    let root = output_root.display().to_string();
    let name = root.rfind(['\\', '/']).map_or(0, |at| at + 1);
    let end = root
        .get(name..)
        .and_then(|rest| rest.chars().next())
        .map_or(name, |ch| name + ch.len_utf8());
    root.get(..end).unwrap_or(&root).to_owned()
}

/// The workspace rules log `contexts` without the modules that `module` overrides with `local_path_override`.
#[must_use]
#[inline]
pub fn refetch_candidates(contexts: Vec<String>, module: &str) -> Vec<String> {
    let local = compose::local_override_repos(module);
    contexts
        .into_iter()
        .filter(|context| !local.contains(context))
        .collect()
}

/// The length of `arg` once quoted for `CommandLineToArgvW`.
#[must_use]
#[inline]
pub fn quoted_len(arg: &str) -> usize {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '"']) {
        return arg.encode_utf16().count();
    }
    arg.encode_utf16().count() * 2 + 2
}

/// Splits `args` into batches whose command line, after `base` characters, stays within `limit`.
#[must_use]
#[inline]
pub fn command_line_batches(base: usize, args: &[String], limit: usize) -> Vec<Vec<String>> {
    let mut batches: Vec<Vec<String>> = Vec::new();
    let mut length = base;
    for arg in args {
        let extra = quoted_len(arg) + 1;
        match batches.last_mut() {
            Some(batch) if length + extra <= limit => batch.push(arg.clone()),
            _ => {
                batches.push(vec![arg.clone()]);
                length = base;
            }
        }
        length += extra;
    }
    batches
}

/// The `(bzl label, rule name)` of each repository in `bazel mod show_repo --output=streamed_jsonproto` output, by canonical name.
#[must_use]
#[inline]
pub fn show_repo_rules(stdout: &str) -> BTreeMap<String, (String, String)> {
    stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|repo| {
            let field = |key: &str| repo.get(key).and_then(Value::as_str).map(str::to_owned);
            Some((
                field("canonicalName")?,
                (field("repoRuleBzlLabel")?, field("repoRuleName")?),
            ))
        })
        .collect()
}

/// The `external` directories of the output bases under `output_root`.
fn external_dirs(output_root: &Path) -> Vec<PathBuf> {
    if cfg!(windows) {
        return vec![PathBuf::from(windows_output_base(output_root)).join("external")];
    }
    fs::read_dir(output_root)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path().join("external"))
                .filter(|external| external.is_dir())
                .collect()
        })
        .unwrap_or_default()
}

/// The file of `.bzl` label `@@repo//package:file` under an `external` directory.
#[must_use]
#[inline]
pub fn external_bzl(external: &Path, label: &str) -> Option<PathBuf> {
    let (repo, path) = label.strip_prefix("@@")?.split_once("//")?;
    let (package, file) = path.split_once(':')?;
    if repo.is_empty() {
        return None;
    }
    Some(external.join(repo).join(package).join(file))
}

/// Whether the rule of the `repository @@name` context is declared with `local = True`.
fn local_rule_repo(
    context: &str,
    rules: &BTreeMap<String, (String, String)>,
    externals: &[PathBuf],
) -> bool {
    let Some((label, rule)) = context
        .strip_prefix("repository @@")
        .and_then(|name| rules.get(name))
    else {
        return false;
    };
    externals
        .iter()
        .filter_map(|external| external_bzl(external, label))
        .find_map(|bzl| fs::read_to_string(bzl).ok())
        .is_some_and(|source| declares_local_rule(&source, rule))
}

/// Whether `source` declares `rule` as `repository_rule(..., local = True)`, through top-level `rule = other` aliases.
#[must_use]
#[inline]
pub fn declares_local_rule(source: &str, rule: &str) -> bool {
    let mut name = rule.to_owned();
    for _ in 0u8..8u8 {
        let Some(value) = top_level_value(source, &name) else {
            return false;
        };
        if let Some(call) = value
            .strip_prefix("repository_rule")
            .and_then(|rest| rest.trim_start().strip_prefix('('))
        {
            return call_arguments(call)
                .iter()
                .any(|argument| argument.split_whitespace().collect::<String>() == "local=True");
        }
        let alias: String = value
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
            .collect();
        if alias.is_empty() || alias == name {
            return false;
        }
        name = alias;
    }
    false
}

/// The text after `name =` of the first top-level assignment to `name` in `source`.
fn top_level_value<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let mut start = 0usize;
    for line in source.split_inclusive('\n') {
        let end = start.saturating_add(line.len());
        let value = line
            .strip_prefix(name)
            .map(|after| after.trim_start_matches([' ', '\t']))
            .and_then(|after| after.strip_prefix('='))
            .filter(|value| !value.starts_with('='));
        if let Some(found) = value {
            return source
                .get(end.saturating_sub(found.len())..)
                .map(str::trim_start);
        }
        start = end;
    }
    None
}

/// The top-level arguments of a call whose text starts after its `(`.
fn call_arguments(call: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut chars = call.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' | '\'' => {
                current.push('"');
                let second = chars.next_if_eq(&ch).is_some();
                let triple = second && chars.next_if_eq(&ch).is_some();
                if second && !triple {
                    continue;
                }
                let mut run = 0u8;
                while let Some(inner) = chars.next() {
                    if inner == '\\' {
                        let _unused27 = chars.next();
                        run = 0;
                    } else if inner == ch {
                        run = run.saturating_add(1);
                        if !triple || run == 3 {
                            break;
                        }
                    } else {
                        run = 0;
                    }
                }
            }
            '#' => while chars.next_if(|inner| *inner != '\n').is_some() {},
            '(' | '[' | '{' => {
                depth = depth.saturating_add(1);
                current.push(ch);
            }
            ')' | ']' | '}' if depth == 0 => break,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                current.push(ch);
            }
            ',' if depth == 0 => arguments.push(mem::take(&mut current)),
            _ => current.push(ch),
        }
    }
    arguments.push(current);
    arguments
}

/// The Windows bash path `rules_shell` detected in `output_base`, read from its generated BUILD.
#[must_use]
#[inline]
pub fn detected_windows_sh(output_base: &Path) -> Option<String> {
    let entries = fs::read_dir(output_base.join("external")).ok()?;
    let repo = entries
        .filter_map(Result::ok)
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .ends_with("local_config_shell")
        })?
        .path();
    let build = fs::read_to_string(repo.join("BUILD")).ok()?;
    let (_, after_name) = build.split_once("name = \"windows_sh\"")?;
    let (_, rest) = after_name.split_once("path = ")?;
    let quote = rest.chars().next().filter(|ch| *ch == '"' || *ch == '\'')?;
    let value = rest.get(quote.len_utf8()..)?;
    Some(value.get(..value.find(quote)?)?.to_owned())
}

/// Fails when `rules_shell` gave the Windows sh toolchain no bash, or System32's bash.exe, which is the WSL stub.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn check_windows_sh(detected: &str, system_root: &str) -> Result<(), String> {
    let normal = |path: &str| path.replace('\\', "/").to_lowercase();
    if detected.is_empty() {
        return Err("rules_shell found no bash for the Windows sh toolchain".to_owned());
    }
    if normal(detected).starts_with(&normal(system_root)) {
        return Err(format!(
            "rules_shell picked {detected}, the WSL stub, for the Windows sh toolchain"
        ));
    }
    Ok(())
}

/// The Windows startup flags as dx `--bazel-startup-option` arguments. dx rejects
/// `--nosystem_rc`, so it is left out. Elsewhere the `bazel` script carries the flags.
#[must_use]
#[inline]
pub fn dx_startup_options(output_root: &Path, windows: bool) -> Vec<String> {
    if !windows {
        return Vec::new();
    }
    startup_flags_for(output_root, true)
        .into_iter()
        .filter(|flag| flag != "--nosystem_rc")
        .map(|flag| format!("--bazel-startup-option={flag}"))
        .collect()
}

/// The PATH dx runs with on Windows. The bash dir goes ahead of System32, so a `bash`
/// looked up on PATH (the `sh_binary` launcher fallback, `#!/usr/bin/env bash` scripts)
/// finds MSYS bash and not the WSL stub.
#[inline]
pub fn dx_windows_path(bin: &Path, bash: Option<&Path>, action_path: &str) -> String {
    let mut dirs = vec![bin.to_string_lossy().into_owned()];
    dirs.extend(
        bash.and_then(Path::parent)
            .map(|dir| dir.to_string_lossy().into_owned()),
    );
    dirs.push(action_path.to_owned());
    dirs.join(";")
}

fn startup_flags(output_root: &Path) -> Vec<String> {
    startup_flags_for(output_root, cfg!(windows))
}

/// The user cache dir of every Bazel and dx call on `output_root`. dx puts its disk cache
/// there, so raw probes and dx share one cache per root and `warm` stays cold to `cold`.
fn cache_home(output_root: &Path) -> PathBuf {
    let name = output_root
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    output_root.with_file_name(format!("{name}_cache"))
}

fn xdg_cache_home(output_root: &Path) -> (String, String) {
    (
        "XDG_CACHE_HOME".to_owned(),
        cache_home(output_root).to_string_lossy().into_owned(),
    )
}

/// Removes a qualification root, including Bazel's read-only trees, and reports whether it is gone.
#[must_use]
#[inline]
pub fn remove_root(root: &Path) -> bool {
    dx_process::remove_tree(root)
}

/// The `.cmd` file that runs every Windows isolation check in one launch. Each deny is a
/// path and whether it is a directory; a readable one prints `READABLE <path>`, the bash
/// probe prints `BASH <exit>`, and a finished run prints `DONE`.
fn isolation_check_script(
    denies: &[(PathBuf, bool)],
    bash: Option<&Path>,
) -> Result<String, String> {
    let mut lines = vec!["@echo off".to_owned()];
    for entry in denies {
        let (deny, is_dir) = (&entry.0, &entry.1);
        let path = deny.display().to_string();
        if path.contains('%') {
            return Err(format!(
                "{path} contains % and cannot be checked by cmd.exe"
            ));
        }
        let command = if *is_dir { "dir /b" } else { "type" };
        let echoed = path.replace('^', "^^").replace('&', "^&");
        lines.push(format!(
            "{command} \"{path}\" >nul 2>&1 && echo READABLE {echoed}"
        ));
    }
    if let Some(bash) = bash {
        let path = bash.display().to_string();
        if path.contains('%') {
            return Err(format!("{path} contains % and cannot be run by cmd.exe"));
        }
        lines.push(format!("\"{path}\" -c \"exit 0\""));
        lines.push("echo BASH %ERRORLEVEL%".to_owned());
    }
    lines.push("echo DONE".to_owned());
    lines.push("exit /b 0".to_owned());
    Ok(format!("{}\r\n", lines.join("\r\n")))
}

/// Turns the output of the isolation check script into the first failure it reports.
fn isolation_check_result(outcome: &Outcome, bash: Option<&Path>) -> Result<(), String> {
    let lines: Vec<&str> = outcome.stdout.lines().map(str::trim).collect();
    if outcome.exit != 0i32 || !lines.contains(&"DONE") {
        return Err(preflight_error(outcome));
    }
    if let Some(path) = lines.iter().find_map(|line| line.strip_prefix("READABLE ")) {
        return Err(format!("{path} is still readable inside the isolation"));
    }
    let bash_exit = lines
        .iter()
        .find_map(|line| line.strip_prefix("BASH "))
        .map(|exit| exit.parse::<i32>().unwrap_or(-1i32));
    match (bash, bash_exit) {
        (Some(bash), Some(exit)) if exit != 0 => Err(format!(
            "the isolated account cannot run {} (exit {exit}): {}",
            bash.display(),
            outcome.stderr.trim()
        )),
        _ => Ok(()),
    }
}

fn preflight_error(outcome: &Outcome) -> String {
    format!(
        "namespace isolation is unavailable on this host (exit {}): {}; unprivileged user, mount and network namespaces are required, and Ubuntu 24.04 needs kernel.apparmor_restrict_unprivileged_userns=0",
        outcome.exit,
        outcome.stderr.trim()
    )
}

// LCOV_EXCL_START - reason: runs only inside the isolated qualification, issue: 1758
/// Confirms this host can create the namespaces the qualification needs.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn preflight(isolation: &Isolation) -> Result<(), String> {
    let argv: &[&str] = if cfg!(windows) {
        &["cmd.exe", "/c", "exit 0"]
    } else if cfg!(target_os = "macos") {
        &["/usr/bin/true"]
    } else {
        &["/bin/true"]
    };
    let probe: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
    let outcome = capture(isolation.command(Net::Denied, &probe))?;
    if outcome.exit != 0i32 {
        return Err(preflight_error(&outcome));
    }
    Ok(())
}

/// Runs the Windows preflight, deny and bash checks as one script in one launch, since each launch logs a fresh account on. `script` must be in a granted directory.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn isolation_check(
    isolation: &Isolation,
    bash: Option<&Path>,
    script: &Path,
) -> Result<(), String> {
    let denies: Vec<(PathBuf, bool)> = isolation
        .denies
        .iter()
        .map(|deny| (deny.clone(), deny.is_dir()))
        .collect();
    write(script, &isolation_check_script(&denies, bash)?)?;
    let probe = vec![
        "cmd.exe".to_owned(),
        "/c".to_owned(),
        script.to_string_lossy().into_owned(),
    ];
    let outcome = capture(isolation.command(Net::Denied, &probe))?;
    isolation_check_result(&outcome, bash)
}

fn windows_run_name(run: u32) -> String {
    format!("dx-hermetic-{}-{run}", process::id())
}

/// The local account the launcher makes for the run named `name`.
#[must_use]
#[inline]
pub fn windows_run_account(name: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("dxh-{hash:016x}")
}

/// The accounts of every run this process has started.
#[must_use]
#[inline]
pub fn windows_own_run_accounts() -> Vec<String> {
    (0..WINDOWS_RUNS.load(Ordering::Relaxed))
        .map(|run| windows_run_account(&windows_run_name(run)))
        .collect()
}

/// The host's Visual Studio and Windows SDK trees, from the Program Files variables.
fn windows_host_msvc_denies() -> Vec<PathBuf> {
    let drive = env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    let program_files = windows_dir("ProgramFiles", || {
        Some(PathBuf::from(format!(r"{drive}\Program Files")))
    });
    let program_files_x86 = windows_dir("ProgramFiles(x86)", || {
        Some(PathBuf::from(format!(r"{drive}\Program Files (x86)")))
    });
    windows_msvc_denies(program_files.as_deref(), program_files_x86.as_deref())
}

/// Runs every probe of one qualification and returns its evidence.
#[must_use]
#[inline]
pub fn qualify(manifest: Manifest, root: &Path, out: &Path) -> Value {
    let label = manifest.label.clone();
    let mut evidence = json!({
        "schema": SCHEMA,
        "qualification": label,
        "languages": manifest.languages,
        "host": host(),
        "result": "failed",
    });
    let mut session = None;
    let outcome = run_all(manifest, root, out, &mut evidence, &mut session);
    if let Some(finished) = session {
        set(&mut evidence, "probes", json!(finished.probes));
    }
    match outcome {
        Ok(()) => set(&mut evidence, "result", json!("qualified")),
        Err(err) => set(&mut evidence, "error", json!(err)),
    }
    evidence
}

/// The `rules_dx` source tree the manifest's `MODULE.bazel` lives in.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn source_tree(manifest: &Manifest) -> Result<PathBuf, String> {
    fs::canonicalize(&manifest.module_file)
        .map(|real| dx_path::without_verbatim(&real))
        .map_err(|err| format!("cannot resolve the rules_dx source tree: {err}"))?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "rules_dx MODULE.bazel has no parent".to_owned())
}

/// Tells whether a freshly pinned Maven lock differs from the committed one, ignoring CRLF.
#[must_use]
#[inline]
pub fn lock_differs(committed: &str, pinned: &str) -> bool {
    committed.replace("\r\n", "\n") != pinned.replace("\r\n", "\n")
}

#[expect(
    clippy::too_many_lines,
    reason = "one linear sequence of qualification steps read top to bottom"
)]
fn run_all(
    manifest: Manifest,
    root: &Path,
    out: &Path,
    evidence: &mut Value,
    slot: &mut Option<Session>,
) -> Result<(), String> {
    let source = source_tree(&manifest)?;
    let commit = git(&source, &["rev-parse", "HEAD"])?;
    let changes = git(&source, &["status", "--porcelain"])?;
    set(
        evidence,
        "rules_dx",
        json!({"commit": commit, "dirty": !changes.is_empty(), "changes": changes, "source": source}),
    );
    let found = find_bazelisk(
        env::var("DX_HERMETIC_BAZELISK").ok().as_deref(),
        &env::var("PATH").unwrap_or_default(),
    )?;
    fs::create_dir_all(root.join("bin"))
        .map_err(|err| format!("cannot create {}: {err}", root.display()))?;
    let bazelisk = root.join("bin").join(format!("bazelisk{EXE_SUFFIX}"));
    copy(&found, &bazelisk)?;
    #[cfg(unix)]
    executable(&bazelisk)?;
    let shim_dir = root.join("bin").join("shims");
    let shim = root.join("bin").join(SHIM_NAME);
    write(&shim, SHIM)?;
    #[cfg(unix)]
    executable(&shim)?;
    let real_home = if cfg!(windows) {
        env::var_os("USERPROFILE").map(PathBuf::from)
    } else {
        let passwd = fs::read_to_string("/etc/passwd").unwrap_or_default();
        real_ids()
            .ok()
            .and_then(|(uid, _)| passwd_home(&passwd, uid))
            .or_else(|| env::var_os("HOME").map(PathBuf::from))
    };
    let keep = vec![root.to_path_buf(), out.to_path_buf(), source.clone()];
    let host = HostPaths::detect();
    let mut isolation = Isolation::plan_with(&host, &shim, &keep, real_home.as_deref())?;
    if cfg!(windows) && manifest.is_msvc() {
        isolation.denies.extend(windows_host_msvc_denies());
    }
    let acl_started = Instant::now();
    let _acl_group = if cfg!(windows) {
        Some(AclGroup::setup(
            &mut isolation,
            &format!("dxh-{}", process::id()),
            out,
        )?)
    } else {
        None
    };
    timeline(
        out,
        &format!("acl setup: {}s", acl_started.elapsed().as_secs()),
    );
    let ambient = ambient_tools(&host.tool_dirs, AMBIENT_TOOLS)
        .into_iter()
        .find(|entry| {
            let path = &entry.1;
            isolation.tools.contains(path)
                || (cfg!(windows) && isolation.sdk_dirs.iter().any(|dir| covers(dir, path)))
        })
        .map(|(name, _)| name)
        .ok_or("no ambient compiler or interpreter on this host for the ambient-tool probe")?;
    if cfg!(windows) {
        write(&shim_dir.join(format!("{ambient}.cmd")), SHIM)?;
    }
    let applets = if cfg!(windows) {
        PathBuf::new()
    } else {
        let files = dx_testing::env_files("DX_COREUTILS");
        let dir = files
            .first()
            .and_then(|file| file.parent())
            .ok_or("DX_COREUTILS is empty")?;
        path::absolute(dir).map_err(|error| format!("applet directory: {error}"))?
    };
    let path = action_path(
        env::var("SystemRoot").ok().as_deref(),
        Some(&shim_dir),
        &applets,
    );
    let bash = if cfg!(windows) {
        let drive = env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
        let program_files =
            env::var("ProgramFiles").unwrap_or_else(|_| format!(r"{drive}\Program Files"));
        let candidates = [
            PathBuf::from(format!(r"{drive}\msys64\usr\bin\bash.exe")),
            PathBuf::from(format!(r"{program_files}\Git\usr\bin\bash.exe")),
        ];
        let bazel_sh = env::var_os("BAZEL_SH").map(PathBuf::from);
        let system_root = env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
        Some(
            windows_bash(bazel_sh.as_deref(), &system_root, &candidates)
                .ok_or("no MSYS bash: set BAZEL_SH")?,
        )
    } else {
        None
    };
    set(
        evidence,
        "isolation",
        json!({
            "network": if cfg!(target_os = "macos") {
                "sandbox-exec profile, loopback only"
            } else if cfg!(windows) {
                "AppContainer without network capabilities"
            } else {
                "fresh network namespace with loopback only"
            },
            "path": path,
            "masked_tools": isolation.tools,
            "masked_sdk_dirs": isolation.sdk_dirs,
            "masked_home": isolation.home_dirs.iter().chain(&isolation.home_files).collect::<Vec<_>>(),
            "ambient_probe_tool": ambient,
            "bash": bash,
            "denied_dirs": isolation.denies,
            "acl_scope": isolation.group.as_ref().map(|_| "group"),
        }),
    );
    let check_started = Instant::now();
    if cfg!(windows) {
        isolation_check(
            &isolation,
            bash.as_deref(),
            &root.join("bin").join("isolation_check.cmd"),
        )?;
    } else {
        preflight(&isolation)?;
    }
    timeline(
        out,
        &format!(
            "isolation check ({} deny paths): {}s",
            isolation.denies.len(),
            check_started.elapsed().as_secs()
        ),
    );
    let workspace = root.join(&manifest.workspace_dir);
    set(
        evidence,
        "consumer",
        json!({
            "module": manifest.module,
            "repo_name": manifest.repo_name,
            "workspace": workspace,
            "patterns": manifest.patterns,
        }),
    );
    if let Some((name, producer)) = manifest.compiler.as_ref() {
        set(
            evidence,
            "compiler",
            json!({"name": name, "producer": producer}),
        );
    }
    let session = slot.insert(Session {
        applets,
        bash,
        bazel: bazelisk.clone(),
        bazelisk,
        bazelisk_home: root.join("bazelisk"),
        isolation,
        manifest,
        out: out.to_path_buf(),
        probes: Vec::new(),
        root: root.to_path_buf(),
        source,
        workspace,
    });
    let clean_home = root.join("home");
    let planted_home = root.join("home-planted");
    fs::create_dir_all(&clean_home)
        .map_err(|err| format!("cannot create {}: {err}", clean_home.display()))?;
    let materialize_started = Instant::now();
    materialize(
        &session.manifest,
        &session.workspace,
        &session.source,
        &ambient,
    )?;
    if cfg!(windows) {
        // Resolve Bazel here and run that inside.
        let printed = capture({
            let mut command = Command::new(&session.bazelisk);
            let _unused28 = command
                .env_clear()
                .envs(session.windows_env(&clean_home, &path))
                .current_dir(&session.workspace)
                .arg("--print_env");
            command
        })?;
        if printed.exit != 0i32 {
            return Err(format!("bazelisk --print_env failed: {}", printed.stderr));
        }
        let bazel = bazel_real(&printed.stdout)?;
        if !bazel.is_file() {
            return Err(format!(
                "bazelisk --print_env resolved {}, which does not exist",
                bazel.display()
            ));
        }
        let head = read_head(&bazel)?;
        if !relocatable(&head) {
            return Err(format!(
                "{} has no relocation table; an AppContainer must relocate it (error 623)",
                bazel.display()
            ));
        }
        session.bazel = bazel;
    }
    timeline(
        out,
        &format!("materialize: {}s", materialize_started.elapsed().as_secs()),
    );
    write(&planted_home.join(".bazelrc"), HOME_RC)?;
    let repos = root.join("repos");
    let empty_repos = root.join("repos-empty");
    fs::create_dir_all(&empty_repos)
        .map_err(|err| format!("cannot create {}: {err}", empty_repos.display()))?;
    let cold = root.join("cold");
    let warm = root.join("warm");
    let miss = root.join("miss");
    let patterns = session.manifest.patterns.clone();
    let coverage = session.manifest.coverage.clone();
    let failures = session.manifest.failures.clone();
    let leak = |name: &str| vec![format!("//{LEAKS_PACKAGE}:{name}")];
    if session.manifest.fetch_fails {
        let download_log = root.join("downloads.log");
        for (label, marker) in failures {
            let _unused29 = session.run(&Probe {
                command: "build",
                expect: Expect::Fail(marker),
                extra: vec![format!(
                    "--experimental_workspace_rules_log_file={}",
                    download_log.display()
                )],
                home: &clean_home,
                name: failure_probe_name(&label),
                net: Net::Denied,
                output_root: &cold,
                repos: &repos,
                targets: vec![label],
            })?;
        }
        let downloaded = record::downloads(&fs::read(&download_log).unwrap_or_default());
        set(evidence, "downloads", json!(downloaded));
        return Ok(());
    }
    if session.manifest.generate {
        let _unused30 = session.run_dx(&DxRun {
            command: "generate",
            home: &clean_home,
            name: "dx_generate",
            net: Net::Allowed,
            output_root: &cold,
            repos: &repos,
            targets: &patterns,
        })?;
    }
    let _unused31 = session.run(&Probe {
        command: "build",
        expect: Expect::Pass,
        extra: vec!["--nobuild".to_owned()],
        home: &clean_home,
        name: "fetch".to_owned(),
        net: Net::Allowed,
        output_root: &cold,
        repos: &repos,
        targets: patterns.clone(),
    })?;
    if !coverage.is_empty() {
        let mut fetched = coverage.clone();
        fetched.push(format!(
            "@{}//dx:generate_check",
            session.manifest.repo_name
        ));
        let _unused32 = session.run(&Probe {
            command: "build",
            expect: Expect::Pass,
            extra: vec![
                "--nobuild".to_owned(),
                "--collect_code_coverage".to_owned(),
                "--combined_report=lcov".to_owned(),
            ],
            home: &clean_home,
            name: "fetch_coverage".to_owned(),
            net: Net::Allowed,
            output_root: &cold,
            repos: &repos,
            targets: fetched,
        })?;
    }
    let version = capture({
        let mut command = Command::new(&session.bazelisk);
        let _unused33 = command
            .env_clear()
            .env("HOME", &clean_home)
            .env("PATH", &path)
            .env("BAZELISK_HOME", &session.bazelisk_home)
            .envs(session.windows_env(&clean_home, &path))
            .current_dir(&session.workspace)
            .arg("--version");
        command
    })?;
    set(
        evidence,
        "bazel",
        json!({
            "version": version.stdout.trim(),
            "bazelisk": found,
            "isolated": session.bazel,
        }),
    );
    // The one cold build and test. It runs on a fresh output root that only shares the
    // repository cache with `fetch`, downloads disabled and the network denied, so it
    // also proves the repository cache alone is enough. Every later probe reuses `warm`.
    let _unused34 = session.run(&Probe {
        command: "test",
        expect: Expect::Pass,
        extra: vec![
            "--repository_disable_download".to_owned(),
            "--test_output=errors".to_owned(),
        ],
        home: &clean_home,
        name: "hermetic_test".to_owned(),
        net: Net::Denied,
        output_root: &warm,
        repos: &repos,
        targets: session.hermetic_test_targets(),
    })?;
    // From a file: on Windows the run account's command line is capped at 1024 characters.
    let query = clean_home.join("artifacts.query");
    write(&query, &built_query(&patterns))?;
    let listed = session.run(&Probe {
        command: "cquery",
        expect: Expect::Pass,
        extra: vec![
            "--output=files".to_owned(),
            format!("--query_file={}", query.display()),
        ],
        home: &clean_home,
        name: "artifacts".to_owned(),
        net: Net::Denied,
        output_root: &warm,
        repos: &repos,
        targets: Vec::new(),
    })?;
    let built = artifacts(&session.workspace, &listed.stdout)?;
    set(
        evidence,
        "target",
        json!({"machines": unique_machines(&built)}),
    );
    set(evidence, "exec", json!({"os": OS, "arch": ARCH}));
    set(evidence, "artifacts", json!(built));
    let (ambient_marker, network_marker, home_marker) = markers(OS);
    for (name, marker) in [
        ("ambient_tool", ambient_marker),
        ("network", network_marker),
        ("home_config", home_marker),
    ] {
        let _unused35 = session.run(&Probe {
            command: "build",
            expect: Expect::Fail(marker.to_owned()),
            extra: leak_flags(name),
            home: &clean_home,
            name: name.to_owned(),
            net: Net::Denied,
            output_root: &cold,
            repos: &repos,
            targets: leak(name),
        })?;
    }
    let _unused36 = session.run(&Probe {
        command: "build",
        expect: Expect::Pass,
        extra: Vec::new(),
        home: &planted_home,
        name: "home_config_control".to_owned(),
        net: Net::Denied,
        output_root: &cold,
        repos: &repos,
        targets: leak("home_config"),
    })?;
    let refetch_log = root.join("refetch.log");
    let _unused37 = session.run(&Probe {
        command: "build",
        expect: Expect::Pass,
        extra: vec![format!(
            "--experimental_workspace_rules_log_file={}",
            refetch_log.display()
        )],
        home: &clean_home,
        name: "no_refetch".to_owned(),
        net: Net::Denied,
        output_root: &warm,
        repos: &repos,
        targets: patterns.clone(),
    })?;
    let module = fs::read_to_string(session.workspace.join("MODULE.bazel")).unwrap_or_default();
    let mut refetched = refetch_candidates(
        record::contexts(&fs::read(&refetch_log).unwrap_or_default()),
        &module,
    );
    if !refetched.is_empty() {
        let names: Vec<String> = refetched
            .iter()
            .filter_map(|context| context.strip_prefix("repository "))
            .map(str::to_owned)
            .collect();
        let rules_repos = root.join("refetch_rules_repos");
        let refetch_probe = |name: String, targets: Vec<String>| Probe {
            command: "mod",
            expect: Expect::Pass,
            extra: vec!["--output=streamed_jsonproto".to_owned()],
            home: &clean_home,
            name,
            net: Net::Allowed,
            output_root: &cold,
            repos: &rules_repos,
            targets,
        };
        let fixed_len = session
            .bazel_tail(&refetch_probe(String::new(), vec!["show_repo".to_owned()]))
            .iter()
            .map(|arg| quoted_len(arg) + 1)
            .sum();
        let mut rules = BTreeMap::new();
        for (index, batch) in command_line_batches(fixed_len, &names, COMMAND_LINE_LIMIT)
            .into_iter()
            .enumerate()
        {
            let mut targets = vec!["show_repo".to_owned()];
            targets.extend(batch);
            let shown = session.run(&refetch_probe(format!("refetch_rules_{index}"), targets))?;
            rules.extend(show_repo_rules(&shown.stdout));
        }
        let externals = [external_dirs(&warm), external_dirs(&cold)].concat();
        refetched.retain(|context| !local_rule_repo(context, &rules, &externals));
    }
    if !refetched.is_empty() {
        return Err(format!(
            "a restarted server refetched repositories: {refetched:?}"
        ));
    }
    if !coverage.is_empty() {
        let _unused38 = session.run(&Probe {
            command: "coverage",
            expect: Expect::Pass,
            extra: vec![
                "--combined_report=lcov".to_owned(),
                "--test_output=errors".to_owned(),
            ],
            home: &clean_home,
            name: "coverage".to_owned(),
            net: Net::Denied,
            output_root: &warm,
            repos: &repos,
            targets: coverage,
        })?;
        let report_path = session
            .workspace
            .join("bazel-out/_coverage/_coverage_report.dat");
        let report = fs::read_to_string(&report_path)
            .map_err(|err| format!("cannot read {}: {err}", report_path.display()))?;
        write(&out.join("coverage.lcov"), &report)?;
        let sources = coverage_sources(&report)?;
        set(
            evidence,
            "coverage",
            json!({
                "report": "coverage.lcov",
                "sources": sources
                    .iter()
                    .map(|covered| json!({
                        "path": covered.path,
                        "lines_found": covered.lines_found,
                        "lines_hit": covered.lines_hit,
                    }))
                    .collect::<Vec<_>>(),
            }),
        );
        check_coverage(&sources, &session.manifest)?;
        if cfg!(windows) {
            let output_base = PathBuf::from(windows_output_base(&warm));
            let detected = detected_windows_sh(&output_base);
            set(evidence, "sh_toolchain", json!(detected));
            let system_root = env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
            if let Some(found_sh) = detected.as_deref() {
                check_windows_sh(found_sh, &system_root)?;
            }
        }
        let coverage_targets = session.manifest.coverage.clone();
        for (name, command, dir) in [
            ("dx_generate_check", "generate", &warm),
            ("dx_coverage", "coverage", &warm),
        ] {
            let _unused39 = session.run_dx(&DxRun {
                command,
                home: &clean_home,
                name,
                net: Net::Denied,
                output_root: dir,
                repos: &repos,
                targets: &coverage_targets,
            })?;
        }
    }
    if !session.manifest.lint_findings.is_empty() {
        let lint = session.run_dx(&DxRun {
            command: "lint",
            home: &clean_home,
            name: "dx_lint",
            net: Net::Denied,
            output_root: &warm,
            repos: &repos,
            targets: &["//...".to_owned()],
        })?;
        let counts = lint_counts(&lint.stdout);
        if lint.exit == 1i32 && counts.is_empty() {
            return Err("dx lint exited 1 without reporting a finding".to_owned());
        }
        set(evidence, "lint", json!(counts));
    }
    for (label, marker) in failures {
        let _unused40 = session.run(&Probe {
            command: "build",
            expect: Expect::Fail(marker),
            extra: Vec::new(),
            home: &clean_home,
            name: failure_probe_name(&label),
            net: Net::Denied,
            output_root: &warm,
            repos: &repos,
            targets: vec![label],
        })?;
    }
    let _unused41 = session.run(&Probe {
        command: "build",
        expect: Expect::Fail(miss_marker(OS).to_owned()),
        extra: Vec::new(),
        home: &clean_home,
        name: "cache_miss".to_owned(),
        net: Net::Denied,
        output_root: &miss,
        repos: &empty_repos,
        targets: patterns,
    })?;
    Ok(())
}
