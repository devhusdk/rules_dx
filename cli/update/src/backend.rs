mod bazel;
mod cabal;
mod cargo;
mod composer;
mod cpan;
mod go;
mod hex;
mod julia;
mod maven;
mod npm;
mod opam;
mod pub_dev;
mod resolver;
mod ruby;
mod swiftpm;
mod uv;

use dx_adopt::dependency_sets::HexBackend;
use dx_adopt::dependency_sets::NpmBackend;
use dx_adopt::dependency_sets::{self, Ecosystem, ResolvedSet, Selection};
use dx_adopt::lock_hubs;
use dx_error::DxError;
use dx_process::rc;
use dx_process::root_lock;
use dx_process::shell;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

const GO_HOST_ENV: [&str; 9] = [
    "GOPROXY",
    "GOPRIVATE",
    "GONOPROXY",
    "GONOSUMDB",
    "GONOSUMCHECK",
    "GOSUMDB",
    "GOINSECURE",
    "GOVCS",
    "GOAUTH",
];

const UV_HOST_ENV: [&str; 11] = [
    "UV_INDEX_URL",
    "UV_EXTRA_INDEX_URL",
    "UV_DEFAULT_INDEX",
    "UV_INDEX",
    "UV_FIND_LINKS",
    "UV_NO_INDEX",
    "UV_INDEX_STRATEGY",
    "UV_CONFIG_FILE",
    "UV_EXCLUDE_NEWER",
    "UV_INSECURE_HOST",
    "UV_NO_BUILD_ISOLATION",
];

const UV_HOST_ENV_REASON: &str = "unset UV_INDEX_URL, UV_EXTRA_INDEX_URL, UV_DEFAULT_INDEX, UV_INDEX, UV_FIND_LINKS, UV_NO_INDEX, UV_INDEX_STRATEGY, UV_CONFIG_FILE, UV_EXCLUDE_NEWER, UV_INSECURE_HOST and UV_NO_BUILD_ISOLATION: uv reads them from the environment even with --no-config, and they change which packages resolve";

/// The uv bin var constant.
pub const UV_BIN_VAR: &str = "DX_UV_BIN";

/// The uv python var constant.
pub const UV_PYTHON_VAR: &str = "DX_UV_PYTHON";

/// The uv label constant.
pub const UV_LABEL: &str = "@dx_tools//:uv";

/// The uv version line constant.
pub const UV_VERSION_LINE: &str = "uv 0.13.7";

const UV_BIN_WHAT: &str = "the pinned uv 0.13.7 from @dx_tools//:uv";

const UV_PYTHON_WHAT: &str = "a pinned Python interpreter";

/// The yarn bin var constant.
pub const YARN_BIN_VAR: &str = "DX_YARN_BIN";

/// The npm bin var constant.
pub const NPM_BIN_VAR: &str = "DX_NPM_BIN";

/// The npm config env constant.
pub const NPM_CONFIG_ENV: [&str; 2] = ["npm_config_globalconfig", "npm_config_userconfig"];

const MAVEN_REPIN_ENV: [&str; 2] = ["REPIN", "RULES_JVM_EXTERNAL_REPIN"];

const MAVEN_COURSIER_ENV: [&str; 5] = [
    "COURSIER_MIRRORS",
    "COURSIER_REPOSITORIES",
    "COURSIER_CREDENTIALS",
    "COURSIER_CONFIG_DIR",
    "SCALA_CLI_CONFIG",
];

const GO_HOST_ENV_REASON: &str = "unset GOPROXY, GOPRIVATE, GONOPROXY, GONOSUMDB, GONOSUMCHECK, GOSUMDB, GOINSECURE, GOVCS and GOAUTH: go sets always use the default public proxy and checksum database, dx does not read go_deps.config(go_env=...), and private modules are not supported; host values can also weaken checksum verification";

const MAVEN_ONE_PACKAGE: &str =
    "maven pins are exact in MODULE.bazel; select the set without a package";

const CARGO_CHECK_SELECTIVE: &str =
    "crate_universe checks the whole lock file; select the set without a package";

const CARGO_ONE_PACKAGE: &str = "crate_universe repins one crate per run; select one package per cargo set, or the set without a package";

const CARGO_RESERVED: &str =
    "crate_universe reads this crate name as a repin mode; select the set without a package";

/// The downloader config env constant.
pub const DOWNLOADER_CONFIG_ENV: &str = "DX_DOWNLOADER_CONFIG";

const SWIFT_SCRIPT: &str = r#"dir=$1; apply=$2; shift 2; tmp=$(mktemp -d) || exit 1; cp -R "$dir"/. "$tmp"; (cd "$tmp" && "$@"); code=$?; if [ $code -eq 0 ] && ! cmp -s "$tmp/$state" "$dir/$state"; then if [ "$apply" = apply ]; then cp "$tmp/$state" "$dir/$state"; code=$?; else echo "$state is out of date; run dx update" >&2; code=1; fi; fi; rm -rf "$tmp"; exit $code"#;

#[derive(Clone, Debug, Eq, PartialEq)]
/// The backend plan type.
pub enum BackendPlan {
    /// The noop case.
    Noop,
    /// The run case.
    Run {
        /// The argv field.
        argv: Vec<String>,
        /// The env field.
        env: Vec<(String, String)>,
    },
    /// The sequence case.
    Sequence(Vec<Run>),
    /// The staged case.
    Staged(StagedRun),
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The run type.
pub struct Run {
    /// The argv field.
    pub argv: Vec<String>,
    /// The env field.
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// The staged tool type.
pub enum StagedTool {
    /// The go mod download case.
    GoModDownload,
    /// The mix deps case.
    MixDeps,
    /// The rebar3 case.
    Rebar3,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The staged run type.
pub struct StagedRun {
    /// The argv head field.
    pub argv_head: Vec<String>,
    /// The env field.
    pub env: Vec<(String, String)>,
    /// The inputs field.
    pub inputs: Vec<String>,
    /// The outputs field.
    pub outputs: Vec<String>,
    /// The tool field.
    pub tool: StagedTool,
}

impl StagedRun {
    /// Argv.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn argv(&self, scratch: &Path) -> Result<Vec<String>, BackendError> {
        let mut argv = self.argv_head.clone();
        match self.tool {
            StagedTool::GoModDownload => {
                argv.push("-C".to_owned());
                argv.push(scratch.join("out").to_string_lossy().into_owned());
                argv.extend(["mod", "download", "all"].map(str::to_owned));
            }
            StagedTool::MixDeps | StagedTool::Rebar3 => {
                let target = argv
                    .iter()
                    .position(|arg| arg == "--")
                    .map_or(0, |at| at - 1);
                let dir = scratch.join("out").to_string_lossy().into_owned();
                let under = format!("--run_under=cd {} &&", shell::quote(&dir));
                argv.insert(target, under);
            }
        }
        Ok(argv)
    }

    #[must_use]
    /// Env.
    #[inline]
    pub fn env(&self, scratch: &Path) -> Vec<(String, String)> {
        let mut env = self.env.clone();
        if self.tool == StagedTool::GoModDownload {
            let under = |name: &str| scratch.join(name).to_string_lossy().into_owned();
            env.extend([
                ("GOENV".to_owned(), "off".to_owned()),
                ("GOWORK".to_owned(), "off".to_owned()),
                ("GOTOOLCHAIN".to_owned(), "local".to_owned()),
                ("GOFLAGS".to_owned(), "-modcacherw".to_owned()),
                ("GOMODCACHE".to_owned(), under("gomodcache")),
                ("GOPATH".to_owned(), under("gopath")),
                ("GOCACHE".to_owned(), under("gocache")),
            ]);
        }
        if self.tool == StagedTool::MixDeps {
            let under = |name: &str| scratch.join(name).to_string_lossy().into_owned();
            env.extend([
                ("MIX_HOME".to_owned(), under("mix_home")),
                ("HEX_HOME".to_owned(), under("hex_home")),
                ("MIX_DEPS_PATH".to_owned(), under("deps")),
                ("MIX_BUILD_PATH".to_owned(), under("build")),
            ]);
        }
        if self.tool == StagedTool::Rebar3 {
            let under = |name: &str| scratch.join(name).to_string_lossy().into_owned();
            env.extend([
                ("REBAR_CACHE_DIR".to_owned(), under("rebar_cache")),
                ("REBAR_GLOBAL_CONFIG_DIR".to_owned(), under("rebar_config")),
                ("REBAR_BASE_DIR".to_owned(), under("rebar_base")),
                ("HEX_HOME".to_owned(), under("hex_home")),
            ]);
        }
        env
    }

    #[must_use]
    /// Inputs dir.
    #[inline]
    pub fn inputs_dir(&self, scratch: &Path) -> PathBuf {
        scratch.join("out")
    }

    #[must_use]
    /// Tool name.
    #[inline]
    pub const fn tool_name(&self) -> &'static str {
        match self.tool {
            StagedTool::GoModDownload => "go",
            StagedTool::MixDeps => "mix",
            StagedTool::Rebar3 => "rebar3",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// The backend error type.
pub enum BackendError {
    #[error("backend_unavailable: cannot run {tool} for {set}: set {var} to the absolute path of {what}; PATH is never searched{}", resolution_suffix(.detail))]
    /// The backend unavailable case.
    BackendUnavailable {
        /// The set field.
        set: String,
        /// The tool field.
        tool: &'static str,
        /// The var field.
        var: &'static str,
        /// The what field.
        what: &'static str,
        /// The detail field.
        detail: Option<String>,
    },
    #[error(
        "frozen_locked: cannot change {set} resolution while frozen (re-run without --frozen to allow resolver changes)"
    )]
    /// The frozen locked case.
    FrozenLocked {
        /// The set field.
        set: String,
    },
    #[error("{detail}")]
    /// The hubs case.
    Hubs {
        /// The detail field.
        detail: String,
    },
    #[error(
        "no_cache_dir: cannot run {tool} for {set}: set XDG_CACHE_HOME, HOME or LOCALAPPDATA to give it a cache directory"
    )]
    /// The no cache dir case.
    NoCacheDir {
        /// The set field.
        set: String,
        /// The tool field.
        tool: &'static str,
    },
    #[error("invalid_path: cannot update {set}: {path} is not valid UTF-8")]
    /// The non utf8 path case.
    NonUtf8Path {
        /// The set field.
        set: String,
        /// The path field.
        path: String,
    },
    #[error(
        "offline_required: cannot update {set} without network (re-run without --offline once connected)"
    )]
    /// The offline required case.
    OfflineRequired {
        /// The set field.
        set: String,
    },
    #[error("unsupported selective update for {set}: {reason}")]
    /// The unsupported case.
    Unsupported {
        /// The set field.
        set: String,
        /// The reason field.
        reason: &'static str,
    },
}

impl BackendError {
    #[must_use]
    /// Code.
    #[inline]
    pub const fn code(&self) -> &'static str {
        match *self {
            Self::Unsupported { set: _, reason: _ } => "unsupported",
            Self::OfflineRequired { set: _ } => "offline_required",
            Self::FrozenLocked { set: _ } => "frozen_locked",
            Self::NonUtf8Path { set: _, path: _ } => "invalid_path",
            Self::BackendUnavailable {
                set: _,
                tool: _,
                var: _,
                what: _,
                detail: _,
            } => "backend_unavailable",
            Self::NoCacheDir { set: _, tool: _ } => "no_cache_dir",
            Self::Hubs { detail: _ } => "setup_hubs",
        }
    }
}

impl From<BackendError> for DxError {
    #[inline]
    fn from(error: BackendError) -> Self {
        match error {
            BackendError::BackendUnavailable {
                set: _,
                tool: _,
                var: _,
                what: _,
                detail: _,
            }
            | BackendError::NoCacheDir { set: _, tool: _ } => Self::infra(error.to_string()),
            BackendError::Hubs { detail: _ }
            | BackendError::Unsupported { set: _, reason: _ }
            | BackendError::OfflineRequired { set: _ }
            | BackendError::FrozenLocked { set: _ }
            | BackendError::NonUtf8Path { set: _, path: _ } => Self::failure(error.to_string()),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
/// The uv closure type.
pub struct UvClosure {
    /// The npm field.
    pub npm: Option<String>,
    /// The python field.
    pub python: Option<String>,
    /// The python detail field.
    pub python_detail: Option<String>,
    /// The uv field.
    pub uv: Option<String>,
    /// The uv detail field.
    pub uv_detail: Option<String>,
    /// The yarn field.
    pub yarn: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The check plan type.
pub enum CheckPlan {
    /// The pinned case.
    Pinned,
    /// The run case.
    Run {
        /// The argv field.
        argv: Vec<String>,
        /// The env field.
        env: Vec<(String, String)>,
    },
    /// The sequence case.
    Sequence(Vec<Run>),
    /// The staged case.
    Staged(StagedRun),
    /// The unavailable case.
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// The dir run type.
pub struct DirRun {
    /// The argv field.
    pub argv: Vec<String>,
    /// The dir field.
    pub dir: String,
    /// The env field.
    pub env: Vec<(String, String)>,
}

impl From<dx_adopt::AdoptError> for BackendError {
    #[inline]
    fn from(error: dx_adopt::AdoptError) -> Self {
        Self::Hubs {
            detail: error.to_string(),
        }
    }
}

fn resolution_suffix(detail: &Option<String>) -> String {
    detail
        .as_ref()
        .map(|reason| format!("; Bazel resolution failed: {reason}"))
        .unwrap_or_default()
}

#[must_use]
/// Uv python label.
#[inline]
pub fn uv_python_label() -> Option<&'static str> {
    dx_families::command("python", "python_interpreter")
}

fn node_tool(
    set: &ResolvedSet,
    path: &Option<String>,
    tool: &'static str,
    var: &'static str,
    what: &'static str,
) -> Result<String, BackendError> {
    match *path {
        Some(ref absolute) if Path::new(absolute).is_absolute() => Ok(absolute.clone()),
        _ => Err(BackendError::BackendUnavailable {
            set: set.name.clone(),
            tool,
            var,
            what,
            detail: None,
        }),
    }
}

pub(crate) fn lang_command(
    set: &ResolvedSet,
    lang: &str,
    tool: &str,
) -> Result<&'static str, BackendError> {
    dx_families::command(lang, tool).ok_or_else(|| BackendError::Unsupported {
        set: set.name.clone(),
        reason: "the lang.json of this ecosystem names no command for its tool",
    })
}

fn set_dir(workspace: &Path, set: &ResolvedSet) -> Result<String, BackendError> {
    let path = match set.dir.as_str() {
        "." => workspace.to_path_buf(),
        dir => workspace.join(dir),
    };
    path.to_str().map_or_else(
        || {
            Err(BackendError::NonUtf8Path {
                set: set.name.clone(),
                path: path.display().to_string(),
            })
        },
        |dir| Ok(dir.to_owned()),
    )
}

fn configured_node_argv(
    workspace: &Path,
    set: &ResolvedSet,
    closure: &UvClosure,
    command: &[String],
) -> Result<Option<Vec<String>>, BackendError> {
    let dir = set_dir(workspace, set)?;
    match dependency_sets::npm_backend(set)? {
        Some(NpmBackend::Yarn) => {
            let yarn = node_tool(
                set,
                &closure.yarn,
                "yarn",
                YARN_BIN_VAR,
                "a yarn 2+ (berry) executable",
            )?;
            let mut argv = strings(&["sh", "-c", "cd \"$0\" && exec \"$@\""]);
            argv.push(dir);
            argv.push(yarn);
            argv.extend(command.iter().cloned());
            Ok(Some(argv))
        }
        Some(NpmBackend::Npm) => {
            let npm = node_tool(set, &closure.npm, "npm", NPM_BIN_VAR, "an npm executable")?;
            let mut argv = vec![npm, "--prefix".to_owned(), dir];
            argv.extend(command.iter().cloned());
            Ok(Some(argv))
        }
        _ => Ok(None),
    }
}

#[must_use]
/// Null device.
#[inline]
pub const fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn npm_env() -> Vec<(String, String)> {
    NPM_CONFIG_ENV
        .iter()
        .map(|key| ((*key).to_owned(), null_device().to_owned()))
        .collect()
}

#[must_use]
/// Cargo env.
#[inline]
pub fn cargo_env(repin: &str, repository: &str) -> Vec<(String, String)> {
    let isolated = ("CARGO_BAZEL_ISOLATED".to_owned(), "true".to_owned());
    if repin == "false" {
        return vec![
            isolated,
            ("CARGO_BAZEL_DIGEST_CHECK".to_owned(), "1".to_owned()),
        ];
    }
    vec![
        isolated,
        ("CARGO_BAZEL_REPIN".to_owned(), repin.to_owned()),
        ("CARGO_BAZEL_REPIN_ONLY".to_owned(), repository.to_owned()),
        ("REPIN".to_owned(), repin.to_owned()),
    ]
}

#[must_use]
/// Maven env.
#[inline]
pub fn maven_env(apply: bool) -> Vec<(String, String)> {
    if apply {
        vec![("RULES_JVM_EXTERNAL_REPIN".to_owned(), "1".to_owned())]
    } else {
        Vec::new()
    }
}

#[must_use]
/// Maven pin argv.
#[inline]
pub fn maven_pin_argv(head: &dx_process::BazelHead, repository: &str) -> Vec<String> {
    let pin_head = dx_process::BazelHead {
        settings: Vec::new(),
        ..head.clone()
    };
    bazel(&pin_head, "run", &[&format!("@{repository}//:pin")])
}

/// Host env refusal.
#[inline]
pub fn host_env_refusal(
    set: &ResolvedSet,
    check: bool,
    lookup: &dyn Fn(&str) -> bool,
) -> Option<BackendError> {
    match set.ecosystem {
        Ecosystem::Go => go::host_env_refusal(set, lookup),
        Ecosystem::Uv => uv::host_env_refusal(set, lookup),
        Ecosystem::Maven => maven::host_env_refusal(set, check, lookup),
        Ecosystem::Npm
        | Ecosystem::Bazel
        | Ecosystem::Ruby
        | Ecosystem::PowerShell
        | Ecosystem::Cargo
        | Ecosystem::Nuget
        | Ecosystem::Cpan
        | Ecosystem::Pub
        | Ecosystem::Julia
        | Ecosystem::Hex
        | Ecosystem::Composer
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Zig
        | Ecosystem::LuaRocks
        | Ecosystem::Opam
        | Ecosystem::SwiftPm
        | Ecosystem::Cabal
        | Ecosystem::Ansible
        | Ecosystem::Bicep => None,
    }
}

#[must_use]
/// Configured fetch argv.
#[inline]
pub fn configured_fetch_argv(
    head: &dx_process::BazelHead,
    repository: &str,
    offline: bool,
) -> Vec<String> {
    let repo = format!("--repo=@{repository}");
    let mut args = Vec::new();
    if offline {
        args.push("--repository_disable_download");
    }
    args.push(&repo);
    bazel(head, "fetch", &args)
}

fn set_repository<'input>(
    set: &'input ResolvedSet,
    reason: &'static str,
) -> Result<&'input str, BackendError> {
    set.repository
        .as_deref()
        .ok_or_else(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason,
        })
}

fn cargo_repository(set: &ResolvedSet) -> Result<&str, BackendError> {
    set_repository(
        set,
        "cargo sets must name their crate_universe repository hub in MODULE.bazel",
    )
}

fn maven_repository(set: &ResolvedSet) -> Result<&str, BackendError> {
    set_repository(
        set,
        "maven sets must name their rules_jvm_external repository hub in MODULE.bazel",
    )
}

#[must_use]
/// Cargo reserved repin.
#[inline]
pub fn cargo_reserved_repin(name: &str) -> bool {
    const WORDS: [&str; 13] = [
        "eager",
        "full",
        "all",
        "1",
        "yes",
        "true",
        "on",
        "workspace",
        "minimal",
        "false",
        "no",
        "0",
        "off",
    ];
    WORDS.iter().any(|word| word.eq_ignore_ascii_case(name))
}

fn configured_pnpm_argv(
    workspace: &Path,
    head: &dx_process::BazelHead,
    set: &ResolvedSet,
    offline: bool,
    command: &[String],
) -> Result<Vec<String>, BackendError> {
    let dir = set_dir(workspace, set)?;
    let ignore = dependency_sets::npm_ignore_workspace(workspace, set)?;
    Ok(pnpm_run_argv(head, offline, &dir, ignore, command))
}

#[must_use]
/// Pnpm label.
#[inline]
pub fn pnpm_label() -> String {
    let hub = dx_families::hub("pnpm").map_or("", |hub| hub.hub.as_str());
    format!("@{hub}//:pnpm")
}

#[must_use]
/// Pnpm run argv.
#[inline]
pub fn pnpm_run_argv(
    head: &dx_process::BazelHead,
    offline: bool,
    dir: &str,
    ignore_workspace: bool,
    command: &[String],
) -> Vec<String> {
    let mut run = Vec::new();
    if offline {
        run.push("--repository_disable_download");
    }
    let pnpm = pnpm_label();
    run.extend([pnpm.as_str(), "--", "--dir"]);
    let ignore = if ignore_workspace {
        vec!["--ignore-workspace".to_owned()]
    } else {
        Vec::new()
    };
    [
        bazel(head, "run", &run),
        vec![dir.to_owned()],
        ignore,
        command.to_vec(),
    ]
    .concat()
}

#[must_use]
/// Resolver build argv.
#[inline]
pub fn resolver_build_argv(head: &dx_process::BazelHead, resolvers: &[&str]) -> Vec<String> {
    bazel(head, "build", resolvers)
}

#[must_use]
/// Resolver run argv.
#[inline]
pub fn resolver_run_argv(head: &dx_process::BazelHead, resolver: &str, dir: &str) -> Vec<String> {
    bazel(head, "run", &[resolver, "--", "--dir", dir])
}

/// Plan configured bazel lock.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn plan_configured_bazel_lock(
    set: &ResolvedSet,
    offline: bool,
    frozen: bool,
    head: &dx_process::BazelHead,
) -> Result<DirRun, BackendError> {
    if frozen {
        return Err(BackendError::FrozenLocked {
            set: set.name.clone(),
        });
    }
    if offline {
        return Err(BackendError::OfflineRequired {
            set: set.name.clone(),
        });
    }
    let expected = match set.dir.as_str() {
        "." => "MODULE.bazel.lock".to_owned(),
        dir => format!("{dir}/MODULE.bazel.lock"),
    };
    if set.locks != [expected] {
        return Err(BackendError::Unsupported {
            set: set.name.clone(),
            reason: "bazel-modules locks must be exactly the MODULE.bazel.lock beside the manifest",
        });
    }
    if set.dir == "." {
        return Ok(DirRun {
            argv: root_lock::argv(head),
            env: Vec::new(),
            dir: ".".to_owned(),
        });
    }
    let tail = strings(&["deps", "--lockfile_mode=update"]);
    #[expect(
        clippy::disallowed_methods,
        reason = "the argv carries no build settings"
    )]
    let mut argv = dx_process::startup_argv(&strings(&["--max_idle_secs=15"]));
    argv.push("mod".to_owned());
    argv.extend(tail);
    Ok(DirRun {
        argv,
        env: Vec::new(),
        dir: set.dir.clone(),
    })
}

/// Plan ruby lock.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn plan_ruby_lock(
    workspace: &Path,
    set: &ResolvedSet,
    gem: &str,
    offline: bool,
    frozen: bool,
    head: &dx_process::BazelHead,
) -> Result<DirRun, BackendError> {
    if frozen {
        return Err(BackendError::FrozenLocked {
            set: set.name.clone(),
        });
    }
    if offline {
        return Err(BackendError::OfflineRequired {
            set: set.name.clone(),
        });
    }
    let resolver = dx_families::hub("ruby")
        .and_then(|hub| hub.resolver.as_deref())
        .ok_or_else(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason: "the ruby registry entry names no resolver",
        })?;
    let dir = workspace.join(&set.dir);
    let mut argv = resolver_run_argv(head, resolver, &dir.to_string_lossy());
    argv.extend(strings(&["--upgrade", gem]));
    Ok(DirRun {
        argv,
        env: resolver_env(workspace, head),
        dir: set.dir.clone(),
    })
}

#[must_use]
/// Resolver env.
#[inline]
pub fn resolver_env(workspace: &Path, head: &dx_process::BazelHead) -> Vec<(String, String)> {
    dx_process::downloader_config(
        &|name| std::env::var(name).ok(),
        workspace,
        &rc::read_file,
        dx_process::current().read_user_rc,
        &head.startup,
        &head.options,
    )
    .map(|path| {
        vec![(
            DOWNLOADER_CONFIG_ENV.to_owned(),
            path.to_string_lossy().into_owned(),
        )]
    })
    .unwrap_or_default()
}

fn with_env(env: &mut Vec<(String, String)>, extra: &[(String, String)]) {
    env.extend(extra.iter().cloned());
}

fn plan_with_env(mut plan: BackendPlan, extra: &[(String, String)]) -> BackendPlan {
    match plan {
        BackendPlan::Run {
            ref mut env,
            argv: _,
        } => with_env(env, extra),
        BackendPlan::Staged(ref mut run) => with_env(&mut run.env, extra),
        BackendPlan::Sequence(ref mut runs) => runs
            .iter_mut()
            .for_each(|run| with_env(&mut run.env, extra)),
        BackendPlan::Noop => {}
    }
    plan
}

fn check_with_env(mut plan: CheckPlan, extra: &[(String, String)]) -> CheckPlan {
    match plan {
        CheckPlan::Run {
            ref mut env,
            argv: _,
        } => with_env(env, extra),
        CheckPlan::Staged(ref mut run) => with_env(&mut run.env, extra),
        CheckPlan::Sequence(ref mut runs) => runs
            .iter_mut()
            .for_each(|run| with_env(&mut run.env, extra)),
        CheckPlan::Pinned | CheckPlan::Unavailable => {}
    }
    plan
}

/// Plan configured.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn plan_configured(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    frozen: bool,
    head: &dx_process::BazelHead,
    closure: &UvClosure,
) -> Result<BackendPlan, BackendError> {
    let plan = plan_backend(workspace, set, request, offline, frozen, head, closure)?;
    Ok(plan_with_env(plan, &resolver_env(workspace, head)))
}

fn plan_backend(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    frozen: bool,
    head: &dx_process::BazelHead,
    closure: &UvClosure,
) -> Result<BackendPlan, BackendError> {
    match backend_of(workspace, set, set.ecosystem.plan_backend()) {
        "uv" => uv::plan(workspace, set, request, offline, frozen, head, closure),
        "npm" => npm::plan(workspace, set, request, offline, frozen, head, closure),
        "bazel" => bazel::plan(workspace, set, request, offline, frozen, head, closure),
        "cargo" => cargo::plan(workspace, set, request, offline, frozen, head, closure),
        "maven" => maven::plan(workspace, set, request, offline, frozen, head, closure),
        "go" => go::plan(workspace, set, request, offline, frozen, head, closure),
        "cpan" => cpan::plan(workspace, set, request, offline, frozen, head, closure),
        "pub_dev" => pub_dev::plan(workspace, set, request, offline, frozen, head, closure),
        "julia" => julia::plan(workspace, set, request, offline, frozen, head, closure),
        "hex" => hex::plan(workspace, set, request, offline, frozen, head, closure),
        "composer" => composer::plan(workspace, set, request, offline, frozen, head, closure),
        "opam" => opam::plan(workspace, set, request, offline, frozen, head, closure),
        "swiftpm" => swiftpm::plan(workspace, set, request, offline, frozen, head, closure),
        "cabal" => cabal::plan(workspace, set, request, offline, frozen, head, closure),
        "ruby" => ruby::plan(workspace, set, request, offline, frozen, head, closure),
        "resolver" => resolver::plan(workspace, set, request, offline, frozen, head),
        _ => Err(no_backend(set)),
    }
}

/// Check configured.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_configured(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    _frozen: bool,
    head: &dx_process::BazelHead,
    closure: &UvClosure,
) -> Result<CheckPlan, BackendError> {
    let plan = check_backend(workspace, set, request, offline, head, closure)?;
    Ok(check_with_env(plan, &resolver_env(workspace, head)))
}

fn check_backend(
    workspace: &Path,
    set: &ResolvedSet,
    request: &Selection,
    offline: bool,
    head: &dx_process::BazelHead,
    closure: &UvClosure,
) -> Result<CheckPlan, BackendError> {
    match backend_of(workspace, set, set.ecosystem.check_backend()) {
        "uv" => uv::check(workspace, set, request, offline, head, closure),
        "npm" => npm::check(workspace, set, request, offline, head, closure),
        "bazel" => bazel::check(workspace, set, request, offline, head, closure),
        "cargo" => cargo::check(workspace, set, request, offline, head, closure),
        "maven" => maven::check(workspace, set, request, offline, head, closure),
        "go" => go::check(workspace, set, request, offline, head, closure),
        "cpan" => cpan::check(workspace, set, request, offline, head, closure),
        "pub_dev" => pub_dev::check(workspace, set, request, offline, head, closure),
        "julia" => julia::check(workspace, set, request, offline, head, closure),
        "hex" => hex::check(workspace, set, request, offline, head, closure),
        "composer" => composer::check(workspace, set, request, offline, head, closure),
        "opam" => opam::check(workspace, set, request, offline, head, closure),
        "swiftpm" => swiftpm::check(workspace, set, request, offline, head, closure),
        "cabal" => cabal::check(workspace, set, request, offline, head, closure),
        "ruby" => ruby::check(workspace, set, request, offline, head, closure),
        "resolver" => resolver::check(workspace, set, request, offline, head),
        _ => Err(no_backend(set)),
    }
}

fn backend_of(workspace: &Path, set: &ResolvedSet, column: &'static str) -> &'static str {
    if dependency_sets::flutter_pub_set(workspace, set.ecosystem, &set.manifests) {
        "pub_dev"
    } else if dependency_sets::maven_resolver_set(workspace, set) {
        "resolver"
    } else {
        column
    }
}

fn no_backend(set: &ResolvedSet) -> BackendError {
    BackendError::Unsupported {
        set: set.name.clone(),
        reason: "the ecosystems.json row of this ecosystem names no update backend",
    }
}

fn hex_lock_missing() -> Result<&'static str, BackendError> {
    static TEXT: OnceLock<String> = OnceLock::new();
    if let Some(text) = TEXT.get() {
        return Ok(text);
    }
    let text = format!(
        "a hex set must list {} in locks; rebar.lock sets are not refreshed",
        lock_hubs::lock_of("hex")?
    );
    Ok(TEXT.get_or_init(|| text))
}

fn hex_whole_lock() -> Result<&'static str, BackendError> {
    static TEXT: OnceLock<String> = OnceLock::new();
    if let Some(text) = TEXT.get() {
        return Ok(text);
    }
    let text = format!(
        "mix deps.get checks the whole {}; select the set without a package",
        lock_hubs::lock_of("hex")?
    );
    Ok(TEXT.get_or_init(|| text))
}

fn go_sum_missing() -> Result<&'static str, BackendError> {
    static TEXT: OnceLock<String> = OnceLock::new();
    if let Some(text) = TEXT.get() {
        return Ok(text);
    }
    let text = format!("a go set must list {} in locks", lock_hubs::lock_of("go")?);
    Ok(TEXT.get_or_init(|| text))
}

fn go_whole_graph() -> Result<&'static str, BackendError> {
    static TEXT: OnceLock<String> = OnceLock::new();
    if let Some(text) = TEXT.get() {
        return Ok(text);
    }
    let text = format!(
        "go sums cover the whole module graph; edit the require in {} and run `dx update <set>`",
        lock_hubs::manifest_of("go")?
    );
    Ok(TEXT.get_or_init(|| text))
}

fn go_staged(
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    offline: bool,
) -> Result<StagedRun, BackendError> {
    if offline {
        return Err(BackendError::OfflineRequired {
            set: set.name.clone(),
        });
    }
    let pin_head = dx_process::BazelHead {
        settings: Vec::new(),
        ..head.clone()
    };
    let go_sum = lock_hubs::lock_of("go")?;
    let sum_missing = go_sum_missing()?;
    let sum = set
        .locks
        .iter()
        .find(|lock| lock.rsplit('/').next() == Some(go_sum))
        .cloned()
        .ok_or_else(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason: sum_missing,
        })?;
    let mut inputs = set.manifests.clone();
    inputs.push(sum.clone());
    Ok(StagedRun {
        tool: StagedTool::GoModDownload,
        argv_head: bazel(&pin_head, "run", &[lang_command(set, "go", "go")?, "--"]),
        env: Vec::new(),
        inputs,
        outputs: vec![sum],
    })
}

fn is_rebar(set: &ResolvedSet) -> Result<bool, BackendError> {
    Ok(dependency_sets::hex_backend(set)? == Some(HexBackend::Rebar3))
}

fn hex_staged(
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    offline: bool,
    command: &str,
    packages: &[String],
) -> Result<StagedRun, BackendError> {
    if offline {
        return Err(BackendError::OfflineRequired {
            set: set.name.clone(),
        });
    }
    let pin_head = dx_process::BazelHead {
        settings: Vec::new(),
        ..head.clone()
    };
    let mix_lock = dependency_sets::mix_lock()?;
    let lock_missing = hex_lock_missing()?;
    let lock = set
        .locks
        .iter()
        .find(|lock| lock.rsplit('/').next() == Some(mix_lock))
        .cloned()
        .ok_or_else(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason: lock_missing,
        })?;
    let mut inputs = set.manifests.clone();
    inputs.push(lock.clone());
    let mut argv_head = bazel(
        &pin_head,
        "run",
        &[lang_command(set, "elixir", "mix")?, "--", command],
    );
    argv_head.extend(packages.iter().cloned());
    Ok(StagedRun {
        tool: StagedTool::MixDeps,
        argv_head,
        env: Vec::new(),
        inputs,
        outputs: vec![lock],
    })
}

fn rebar_staged(
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    offline: bool,
    args: &[String],
) -> Result<StagedRun, BackendError> {
    if offline {
        return Err(BackendError::OfflineRequired {
            set: set.name.clone(),
        });
    }
    let pin_head = dx_process::BazelHead {
        settings: Vec::new(),
        ..head.clone()
    };
    let lock = set
        .locks
        .iter()
        .find(|lock| lock.rsplit('/').next() == Some(dependency_sets::REBAR_LOCK))
        .cloned()
        .ok_or_else(|| BackendError::Unsupported {
            set: set.name.clone(),
            reason: "a rebar set must list rebar.lock in locks",
        })?;
    let mut inputs = set.manifests.clone();
    inputs.push(lock.clone());
    let mut argv_head = bazel(
        &pin_head,
        "run",
        &[lang_command(set, "erlang", "rebar3")?, "--"],
    );
    argv_head.extend(args.iter().cloned());
    Ok(StagedRun {
        tool: StagedTool::Rebar3,
        argv_head,
        env: Vec::new(),
        inputs,
        outputs: vec![lock],
    })
}

fn closure_path(
    name: &str,
    path: &Option<String>,
    detail: &Option<String>,
    var: &'static str,
    what: &'static str,
) -> Result<String, BackendError> {
    match *path {
        Some(ref absolute) if Path::new(absolute).is_absolute() => Ok(absolute.clone()),
        _ => Err(BackendError::BackendUnavailable {
            set: name.to_owned(),
            tool: "uv",
            var,
            what,
            detail: detail.clone(),
        }),
    }
}

fn configured_uv_argv(
    set: &ResolvedSet,
    closure: &UvClosure,
    check: bool,
    offline: bool,
) -> Result<Vec<String>, BackendError> {
    uv_lock_argv(&set.name, &set.dir, closure, check, offline)
}

/// Uv lock argv.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn uv_lock_argv(
    name: &str,
    dir: &str,
    closure: &UvClosure,
    check: bool,
    offline: bool,
) -> Result<Vec<String>, BackendError> {
    let uv = closure_path(
        name,
        &closure.uv,
        &closure.uv_detail,
        UV_BIN_VAR,
        UV_BIN_WHAT,
    )?;
    let python = closure_path(
        name,
        &closure.python,
        &closure.python_detail,
        UV_PYTHON_VAR,
        UV_PYTHON_WHAT,
    )?;
    let mut argv = vec![uv, "lock".to_owned()];
    if check {
        argv.push("--check".to_owned());
    }
    argv.extend(strings(&[
        "--directory",
        dir,
        "--no-config",
        "--no-cache",
        "--no-python-downloads",
        "--python",
        &python,
    ]));
    if offline {
        argv.push("--offline".to_owned());
    }
    Ok(argv)
}

#[must_use]
/// Runs bazel.
#[inline]
pub fn runs_bazel(argv: &[String]) -> bool {
    argv.first()
        .is_some_and(|program| program == dx_process::launcher_argv0())
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn carton_argv(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    command: &[&str],
) -> Result<Vec<String>, BackendError> {
    let dir = set_dir(workspace, set)?;
    let under = format!("--run_under=cd {} &&", shell::quote(&dir));
    let mut argv = bazel(
        head,
        "run",
        &[&under, lang_command(set, "perl", "carton")?, "--"],
    );
    argv.extend(strings(command));
    Ok(argv)
}

fn composer_argv(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    label: &str,
    command: &[&str],
) -> Result<Vec<String>, BackendError> {
    let dir = set_dir(workspace, set)?;
    let under = format!("--run_under=cd {} &&", shell::quote(&dir));
    let mut argv = bazel(head, "run", &[&under, label, "--"]);
    argv.extend(strings(command));
    Ok(argv)
}

fn composer_env(set: &ResolvedSet) -> Result<Vec<(String, String)>, BackendError> {
    Ok(vec![
        (
            "COMPOSER_HOME".to_owned(),
            tool_cache(set, "composer", "home")?,
        ),
        (
            "COMPOSER_CACHE_DIR".to_owned(),
            tool_cache(set, "composer", "cache")?,
        ),
    ])
}

fn tool_cache(set: &ResolvedSet, tool: &'static str, name: &str) -> Result<String, BackendError> {
    let cache = rc::user_cache_dir(&|var| std::env::var(var).ok()).ok_or_else(|| {
        BackendError::NoCacheDir {
            set: set.name.clone(),
            tool,
        }
    })?;
    let path = cache.join("dx").join("update").join(tool).join(name);
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| BackendError::NonUtf8Path {
            set: set.name.clone(),
            path: path.to_string_lossy().into_owned(),
        })
}

fn swift_identity(name: &str) -> String {
    name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase()
}

fn swift_argv(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    apply: bool,
    command: &[String],
) -> Result<Vec<String>, BackendError> {
    let dir = set_dir(workspace, set)?;
    let mode = if apply { "apply" } else { "check" };
    let under = format!(
        "--run_under=sh -c 'state={}; {SWIFT_SCRIPT}' sh {} {mode}",
        lock_hubs::state_of("swiftpm")?,
        shell::quote(&dir)
    );
    let mut argv = bazel(
        head,
        "run",
        &[&under, lang_command(set, "swift", "swift")?, "--"],
    );
    argv.extend(command.iter().cloned());
    Ok(argv)
}

fn carton_env(set: &ResolvedSet) -> Result<Vec<(String, String)>, BackendError> {
    Ok(vec![(
        "PERL_CARTON_PATH".to_owned(),
        tool_cache(set, "carton", "local")?,
    )])
}

fn julia_env(set: &ResolvedSet) -> Result<Vec<(String, String)>, BackendError> {
    Ok(vec![(
        "JULIA_DEPOT_PATH".to_owned(),
        tool_cache(set, "julia", "depot")?,
    )])
}

fn opam_argv(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    command: &[&str],
) -> Result<Vec<String>, BackendError> {
    let dir = set_dir(workspace, set)?;
    let under = format!("--run_under=cd {} &&", shell::quote(&dir));
    let mut argv = bazel(
        head,
        "run",
        &[&under, lang_command(set, "ocaml", "opam")?, "--"],
    );
    argv.extend(strings(command));
    Ok(argv)
}

fn opam_env(set: &ResolvedSet) -> Result<Vec<(String, String)>, BackendError> {
    Ok(vec![(
        "OPAMROOT".to_owned(),
        tool_cache(set, "opam", "root")?,
    )])
}

fn pub_argv(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    command: &[&str],
) -> Result<Vec<String>, BackendError> {
    let dir = set_dir(workspace, set)?;
    let mut argv = bazel(head, "run", &["@rules_flutter//flutter/pub", "--"]);
    argv.extend(strings(command));
    argv.extend(["--directory".to_owned(), dir]);
    Ok(argv)
}

fn pub_env(set: &ResolvedSet) -> Result<Vec<(String, String)>, BackendError> {
    Ok(vec![(
        "PUB_CACHE".to_owned(),
        tool_cache(set, "pub", "cache")?,
    )])
}

fn bazel(head: &dx_process::BazelHead, verb: &str, args: &[&str]) -> Vec<String> {
    let mut argv = head.argv(verb);
    argv.extend(strings(args));
    argv
}

#[cfg(test)]
#[path = "backend_tests.rs"]
mod tests;
