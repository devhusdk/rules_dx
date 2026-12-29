#[derive(Clone, Copy, Debug)]
pub struct EnvVar {
    pub meaning: &'static str,
    pub name: &'static str,
    pub value: &'static str,
}

macro_rules! env_vars {
    ($($id:ident = $name:literal, $value:literal, $meaning:literal;)+) => {
        $(pub const $id: &str = $name;)+

        pub const ALL: &[EnvVar] = &[$(EnvVar { name: $name, value: $value, meaning: $meaning }),+];
    };
}

env_vars! {
    OUTPUT = "DX_OUTPUT", "<mode>", "Default for `--output`. The flag wins. Ignored in CI.";
    CACHE_DIR = "DX_CACHE_DIR", "<dir>", "Cache root of dx and the shim, absolute. Else `$XDG_CACHE_HOME/dx`, else `~/.cache/dx`.";
    BUILD_SLOT_MEMORY = "DX_BUILD_SLOT_MEMORY", "<size>", "Memory planned per `dx worktree` lane. Default `8g`.";
    DISK_WARN_BELOW_BYTES = "DX_DISK_WARN_BELOW_BYTES", "<bytes>", "Low-disk warning threshold. Default 20 GiB.";
    PROFILE_DIR = "DX_PROFILE_DIR", "<dir>", "Keep a trace of each Bazel call. See [Timings](cli/commands/build.md#timings).";
    WORKTREE_MAX_SLOTS = "DX_WORKTREE_MAX_SLOTS", "<n>", "Most slots `dx worktree` makes. Default `24`, `0` for no limit.";
    AGENT_BYPASS = "DX_AGENT_BYPASS", "1", "Turn worktree slot-cap and lease refusals into warnings. See [bypass mode](cli/commands/worktree.md#bypass-mode).";
    STOP_AT = "DX_STOP_AT", "<seconds>", "Unix time at which dx stops the run like Ctrl-C and writes its results.";
    REMOTE_CACHE_KEY = "DX_REMOTE_CACHE_KEY", "<key>", "Key of the remote cache. First of: this, `BUILDBUDDY_API_KEY`, the key file in the dx config, the BuildBuddy key file, your rc files. See [Use a remote cache](remote-cache.md).";
    BUILDBUDDY_API_KEY = "BUILDBUDDY_API_KEY", "<key>", "Key of a BuildBuddy cache, after `DX_REMOTE_CACHE_KEY`.";
    REMOTE_CACHE_OFF = "DX_REMOTE_CACHE_OFF", "1", "Turn the remote cache off for one run.";
    REMOTE_CACHE_READ_ONLY = "DX_REMOTE_CACHE_READ_ONLY", "1", "No remote cache uploads. Default in a `dx worktree` slot outside CI, where `0` turns uploads on.";
    AUDIT_TODAY = "DX_AUDIT_TODAY", "<YYYY-MM-DD>", "Date `dx security` and `dx license` use for expiry.";
    ADVISORY_BASE = "DX_ADVISORY_BASE", "<url>", "Mirror for advisory downloads. See [Advisory data](cli/commands/audit.md#advisory-data).";
    GITLEAKS_BIN = "DX_GITLEAKS_BIN", "<path>", "Your own gitleaks for `dx security`.";
    TRIVY_BIN = "DX_TRIVY_BIN", "<path>", "Your own trivy for `dx security`.";
    UV_BIN = "DX_UV_BIN", "<path>", "Your own uv for the Python dependency commands.";
    UV_PYTHON = "DX_UV_PYTHON", "<path>", "The Python that uv resolves with.";
    CARGO_BIN = "DX_CARGO_BIN", "<path>", "Your own cargo for the Rust dependency commands.";
    RUSTC_BIN = "DX_RUSTC_BIN", "<path>", "The rustc that cargo uses.";
    VERSION = "DX_VERSION", "<semver>", "Shim only: run this dx version instead of the one in `MODULE.bazel`. Needs `DX_SHA256`.";
    SHA256 = "DX_SHA256", "<sha256>", "Shim only: sha256 of the dx binary (not the archive), from `dx-sha256sums.txt`.";
    RELEASE_BASE_URL = "DX_RELEASE_BASE_URL", "<url>", "Download dx releases from a mirror: `https://`, or `http://` to localhost.";
    NO_COLOR = "NO_COLOR", "<non-empty>", "No color in `auto` mode.";
    BUILD_WORKSPACE_DIRECTORY = "BUILD_WORKSPACE_DIRECTORY", "<dir>", "Where dx looks for the workspace under `bazel run`.";
    BUILD_WORKING_DIRECTORY = "BUILD_WORKING_DIRECTORY", "<dir>", "Your current directory under `bazel run`.";
}
