use core::sync::atomic::AtomicU32;
use dx_path::host::Os;
use serde_json::Value;

pub const SCHEMA: &str = "dx.hermetic.v1";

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

pub const TOOL_DIRS: &[&str] = &["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"];

pub const IP_CANDIDATES: &[&str] = &["/usr/sbin/ip", "/sbin/ip", "/usr/bin/ip", "/bin/ip"];

pub const SDK_DIRS: &[&str] = &[
    "/usr/local",
    "/opt",
    "/usr/include",
    "/usr/lib/gcc",
    "/usr/libexec/gcc",
];

pub const SDK_DIR_PREFIXES: &[(&str, &str)] = &[
    ("/usr/lib", "llvm-"),
    ("/usr/lib", "clang"),
    ("/usr/lib", "cuda"),
    ("/usr/lib", "nvidia-cuda-toolkit"),
];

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

#[must_use]
#[inline]
pub const fn shim(os: Os) -> &'static str {
    match os {
        Os::Windows => {
            "@echo off\r\necho dx-hermetic: undeclared ambient tool %0 1>&2\r\nexit /b 97\r\n"
        }
        _ => "#!/bin/sh\necho \"dx-hermetic: undeclared ambient tool $0\" >&2\nexit 97\n",
    }
}

#[must_use]
#[inline]
pub const fn shim_name(os: Os) -> &'static str {
    match os {
        Os::Windows => "ambient-tool.cmd",
        _ => "ambient-tool",
    }
}

pub const AMBIENT_MARKER: &str = "dx-hermetic: undeclared ambient tool";

pub const NETWORK_MARKER: &str = "Network is unreachable";

pub const HOME_MARKER: &str = "dx-hermetic: home config absent";

pub(crate) static WINDOWS_RUNS: AtomicU32 = AtomicU32::new(0);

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

pub const APPCONTAINER_ENV: &str = "DX_HERMETIC_APPCONTAINER";

pub const MACOS_DENIED_MARKER: &str = "Operation not permitted";

pub const WINDOWS_DENIED_MARKER: &str = "os error 10013";

pub const MISS_MARKER: &str = "Unknown host";

pub const UNIX_BAZEL_SH: &str = "BAZEL_SH=/bin/bash";

pub(crate) const UNIX_ENV_PREFIX: usize = 11;

pub const HOME_RC: &str = "build --action_env=DX_HOME_CONFIG=present\n";

pub const LEAKS_PACKAGE: &str = "dx_hermetic_leaks";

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

pub const DX_PROBES: &[&str] = &["dx_generate_check", "dx_coverage"];

pub(crate) const COMMON_FLAGS: &[&str] = &["--noshow_progress", "--color=no", "--curses=no"];

pub(crate) const ACTION_FLAGS: &[&str] = &[
    "--incompatible_strict_action_env",
    "--sandbox_default_allow_network=false",
];

pub(crate) static NULL: Value = Value::Null;

pub(crate) const NATIVE_LANGUAGES: [&str; 6] = ["appimage", "c", "cpp", "cuda", "rust", "zig"];

pub(crate) const APPLE_SUPPORT_SKIP: [(&str, &str); 1] =
    [("apple_support", "toolchains_gate.patch")];

pub const COMMAND_LINE_LIMIT: usize = 1024;
