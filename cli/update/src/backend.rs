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

pub use cargo::{CargoRun, cargo_workspace_update};
use dx_adopt::dependency_sets::HexBackend;
use dx_adopt::dependency_sets::NpmBackend;
use dx_adopt::dependency_sets::{self, DependencySetsError, Ecosystem, ResolvedSet, Selection};
use dx_adopt::lock_hubs;
use dx_atomic_fs::path_io::PathIoError;
use dx_error::code::ErrorCode;
use dx_error::{DxError, Location};
use dx_path::host::Os;
use dx_process::rc;
use dx_process::root_lock;
use dx_process_core::shell;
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

pub const UV_BIN_VAR: &str = "DX_UV_BIN";

pub const UV_PYTHON_VAR: &str = "DX_UV_PYTHON";

pub const UV_LABEL: &str = "@dx_tools//:uv";

pub const CARGO_BIN_VAR: &str = "DX_CARGO_BIN";

pub const RUSTC_BIN_VAR: &str = "DX_RUSTC_BIN";

const CARGO_BIN_WHAT: &str = "the hermetic cargo from the rules_dx toolchain";

const RUSTC_BIN_WHAT: &str = "the hermetic rustc from the rules_dx toolchain";

pub const UV_VERSION_LINE: &str = concat!("uv ", env!("DX_UV_VERSION"));

const UV_BIN_WHAT: &str = concat!(
    "the pinned uv ",
    env!("DX_UV_VERSION"),
    " from @dx_tools//:uv"
);

const UV_PYTHON_WHAT: &str = "a pinned Python interpreter";

pub const YARN_BIN_VAR: &str = "DX_YARN_BIN";

pub const NPM_BIN_VAR: &str = "DX_NPM_BIN";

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
    "the crate extension checks the whole lock file; select the set without a package";

const SWIFT_SCRIPT: &str = r#"dir=$1; apply=$2; shift 2; tmp=$(mktemp -d) || exit 1; cp -R "$dir"/. "$tmp"; (cd "$tmp" && "$@"); code=$?; if [ $code -eq 0 ] && ! cmp -s "$tmp/$state" "$dir/$state"; then if [ "$apply" = apply ]; then cp "$tmp/$state" "$dir/$state"; code=$?; else echo "$state is out of date; run dx update" >&2; code=1; fi; fi; rm -rf "$tmp"; exit $code"#;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BackendPlan {
    Noop,
    Run {
        argv: Vec<String>,
        env: Vec<(String, String)>,
    },
    Sequence(Vec<Run>),
    Staged(StagedRun),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Run {
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StagedTool {
    GoModDownload,
    MixDeps,
    Rebar3,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StagedRun {
    pub argv_head: Vec<String>,
    pub env: Vec<(String, String)>,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub refresh: Vec<Run>,
    pub tool: StagedTool,
}

impl StagedRun {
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
    #[inline]
    pub fn inputs_dir(&self, scratch: &Path) -> PathBuf {
        scratch.join("out")
    }

    #[must_use]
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
pub enum BackendError {
    #[error("cannot run {tool} for {set}: set {var} to the absolute path of {what}; PATH is never searched{}", resolution_suffix(.detail.as_ref()))]
    BackendUnavailable {
        set: String,
        tool: &'static str,
        var: &'static str,
        what: &'static str,
        detail: Option<String>,
    },
    #[error(
        "cannot change {set} resolution while frozen (re-run without --frozen to allow resolver changes)"
    )]
    FrozenLocked { set: String },
    #[error("{detail}")]
    Hubs { detail: DxError },
    #[error(
        "cannot run {tool} for {set}: set XDG_CACHE_HOME, HOME or LOCALAPPDATA to give it a cache directory"
    )]
    NoCacheDir { set: String, tool: &'static str },
    #[error("cannot update {set}: {path} is not valid UTF-8")]
    NonUtf8Path { set: String, path: String },
    #[error("cannot update {set} without network (re-run without --offline once connected)")]
    OfflineRequired { set: String },
    #[error("{detail}")]
    Read { detail: DxError },
    #[error("unsupported selective update for {set}: {reason}")]
    Unsupported { set: String, reason: &'static str },
}

impl BackendError {
    #[must_use]
    #[inline]
    pub const fn code(&self) -> ErrorCode {
        match *self {
            Self::Unsupported { .. } => ErrorCode::UpdateSetUnsupported,
            Self::OfflineRequired { .. } => ErrorCode::OfflineRequired,
            Self::FrozenLocked { .. } => ErrorCode::FrozenLocked,
            Self::NonUtf8Path { .. } => ErrorCode::InvalidPath,
            Self::BackendUnavailable { .. } => ErrorCode::BackendUnavailable,
            Self::NoCacheDir { .. } => ErrorCode::NoCacheDir,
            Self::Hubs { .. } => ErrorCode::SetupHubs,
            Self::Read { .. } => ErrorCode::IoFailed,
        }
    }

    #[must_use]
    #[inline]
    pub const fn location(&self) -> Option<&Location> {
        match *self {
            Self::Hubs { ref detail } | Self::Read { ref detail } => detail.location(),
            Self::BackendUnavailable { .. }
            | Self::FrozenLocked { .. }
            | Self::NoCacheDir { .. }
            | Self::NonUtf8Path { .. }
            | Self::OfflineRequired { .. }
            | Self::Unsupported { .. } => None,
        }
    }

    #[must_use]
    #[inline]
    pub fn coded(&self) -> String {
        match *self {
            // Why: their messages already name the failure, so a code prefix would only repeat it.
            Self::Hubs { .. } | Self::Read { .. } | Self::Unsupported { .. } => self.to_string(),
            Self::OfflineRequired { .. }
            | Self::FrozenLocked { .. }
            | Self::NonUtf8Path { .. }
            | Self::BackendUnavailable { .. }
            | Self::NoCacheDir { .. } => format!("{}: {self}", self.code().name()),
        }
    }
}

impl From<BackendError> for DxError {
    #[inline]
    fn from(error: BackendError) -> Self {
        match error {
            BackendError::Hubs { detail } | BackendError::Read { detail } => detail,
            BackendError::BackendUnavailable { .. } | BackendError::NoCacheDir { .. } => {
                Self::infra(error.coded())
            }
            BackendError::Unsupported { .. }
            | BackendError::OfflineRequired { .. }
            | BackendError::FrozenLocked { .. }
            | BackendError::NonUtf8Path { .. } => Self::failure(error.coded()),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UvClosure {
    pub cargo: Option<String>,
    pub cargo_detail: Option<String>,
    pub rustc: Option<String>,
    pub npm: Option<String>,
    pub python: Option<String>,
    pub python_detail: Option<String>,
    pub uv: Option<String>,
    pub uv_detail: Option<String>,
    pub yarn: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CheckPlan {
    Pinned,
    Run {
        argv: Vec<String>,
        env: Vec<(String, String)>,
    },
    Sequence(Vec<Run>),
    Staged(StagedRun),
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirRun {
    pub argv: Vec<String>,
    pub dir: String,
    pub env: Vec<(String, String)>,
}

impl From<dx_adopt::AdoptError> for BackendError {
    #[inline]
    fn from(error: dx_adopt::AdoptError) -> Self {
        DependencySetsError::from(error).into()
    }
}

impl From<DependencySetsError> for BackendError {
    #[inline]
    fn from(error: DependencySetsError) -> Self {
        let detail = DxError::from(&error);
        if error.is_read() {
            Self::Read { detail }
        } else {
            Self::Hubs { detail }
        }
    }
}

fn resolution_suffix(detail: Option<&String>) -> String {
    detail
        .map(|reason| format!("; Bazel resolution failed: {reason}"))
        .unwrap_or_default()
}

#[must_use]
#[inline]
pub fn uv_python_label() -> Option<&'static str> {
    dx_families::command("python", "python_interpreter")
}

fn node_tool(
    set: &ResolvedSet,
    path: Option<&String>,
    tool: &'static str,
    var: &'static str,
    what: &'static str,
) -> Result<String, BackendError> {
    match path {
        Some(absolute) if Path::new(absolute).is_absolute() => Ok(absolute.clone()),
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
                closure.yarn.as_ref(),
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
            let npm = node_tool(
                set,
                closure.npm.as_ref(),
                "npm",
                NPM_BIN_VAR,
                "an npm executable",
            )?;
            let mut argv = vec![npm, "--prefix".to_owned(), dir];
            argv.extend(command.iter().cloned());
            Ok(Some(argv))
        }
        _ => Ok(None),
    }
}

#[must_use]
#[inline]
pub const fn null_device(os: Os) -> &'static str {
    match os {
        Os::Windows => "NUL",
        _ => "/dev/null",
    }
}

fn npm_env() -> Vec<(String, String)> {
    NPM_CONFIG_ENV
        .iter()
        .map(|key| ((*key).to_owned(), null_device(Os::host()).to_owned()))
        .collect()
}

#[must_use]
#[inline]
pub fn cargo_binary_label(repo: &str) -> String {
    format!("@{repo}//rust:cargo_binary")
}

#[inline]
pub fn cargo_tool_labels(workspace: &Path) -> Result<(String, String), PathIoError> {
    let repo = dx_module_bazel::rules_dx_repo(workspace)?;
    Ok((cargo_binary_label(&repo), rustc_binary_label(&repo)))
}

#[must_use]
#[inline]
pub fn rustc_binary_label(repo: &str) -> String {
    format!("@{repo}//rust:rustc_binary")
}

#[must_use]
#[inline]
pub fn cargo_label(repo: &str) -> String {
    format!("@{repo}//rust:cargo")
}

#[must_use]
#[inline]
pub fn cargo_run_argv(
    head: &dx_process::BazelHead,
    repo: &str,
    manifest: &str,
    command: &[&str],
) -> Vec<String> {
    let label = cargo_label(repo);
    let mut args = vec![label.as_str(), "--"];
    args.extend_from_slice(command);
    args.extend(["--manifest-path", manifest]);
    bazel(head, "run", &args)
}

#[must_use]
#[inline]
pub fn maven_env(apply: bool) -> Vec<(String, String)> {
    if apply {
        vec![("RULES_JVM_EXTERNAL_REPIN".to_owned(), "1".to_owned())]
    } else {
        Vec::new()
    }
}

#[must_use]
#[inline]
pub fn maven_pin_argv(head: &dx_process::BazelHead, repository: &str) -> Vec<String> {
    let pin_head = head.clone().with_settings(Vec::new());
    bazel(&pin_head, "run", &[&format!("@{repository}//:pin")])
}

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

pub(crate) fn cargo_tools(
    name: &str,
    closure: &UvClosure,
) -> Result<(String, String), BackendError> {
    let cargo = closure_path(
        name,
        closure.cargo.as_ref(),
        closure.cargo_detail.as_ref(),
        CARGO_BIN_VAR,
        CARGO_BIN_WHAT,
        "cargo",
    )?;
    let rustc = closure_path(
        name,
        closure.rustc.as_ref(),
        closure.cargo_detail.as_ref(),
        RUSTC_BIN_VAR,
        RUSTC_BIN_WHAT,
        "cargo",
    )?;
    Ok((cargo, rustc))
}

fn cargo_repository(set: &ResolvedSet) -> Result<&str, BackendError> {
    set_repository(
        set,
        "cargo sets must name their crate repository hub in MODULE.bazel",
    )
}

fn maven_repository(set: &ResolvedSet) -> Result<&str, BackendError> {
    set_repository(
        set,
        "maven sets must name their rules_jvm_external repository hub in MODULE.bazel",
    )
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
#[inline]
pub fn pnpm_label() -> String {
    let hub = dx_families::hub("pnpm").map_or("", |hub| hub.hub.as_str());
    format!("@{hub}//:pnpm")
}

#[must_use]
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
#[inline]
pub fn resolver_build_argv(head: &dx_process::BazelHead, resolvers: &[&str]) -> Vec<String> {
    bazel(head, "build", resolvers)
}

#[must_use]
#[inline]
pub fn resolver_run_argv(head: &dx_process::BazelHead, resolver: &str, dir: &str) -> Vec<String> {
    bazel(head, "run", &[resolver, "--", "--dir", dir])
}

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
            dir: ".".to_owned(),
            env: Vec::new(),
        });
    }
    let tail = strings(&["deps", "--lockfile_mode=update"]);
    let mut argv = dx_process::settingless_argv(
        dx_process::SettinglessVerb::Mod,
        &strings(&["--max_idle_secs=15"]),
    );
    argv.extend(tail);
    Ok(DirRun {
        argv,
        dir: set.dir.clone(),
        env: Vec::new(),
    })
}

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
        dir: set.dir.clone(),
        env: resolver_env(workspace, head),
    })
}

#[must_use]
#[inline]
pub fn downloader_config(workspace: &Path, head: &dx_process::BazelHead) -> Option<PathBuf> {
    use std::env;
    rc::downloader_config(
        &|name| env::var(name).ok(),
        workspace,
        &rc::read_file,
        rc::current().read_user_rc,
        &head.startup,
        &head.options,
    )
}

#[must_use]
#[inline]
pub fn resolver_env(workspace: &Path, head: &dx_process::BazelHead) -> Vec<(String, String)> {
    downloader_config(workspace, head)
        .map(|path| {
            vec![(
                dx_process_core::DOWNLOADER_CONFIG_ENV.to_owned(),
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
        BackendPlan::Run { ref mut env, .. } => with_env(env, extra),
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
        CheckPlan::Run { ref mut env, .. } => with_env(env, extra),
        CheckPlan::Staged(ref mut run) => with_env(&mut run.env, extra),
        CheckPlan::Sequence(ref mut runs) => runs
            .iter_mut()
            .for_each(|run| with_env(&mut run.env, extra)),
        CheckPlan::Pinned | CheckPlan::Unavailable => {}
    }
    plan
}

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
    match backend_of(workspace, set, set.ecosystem.plan_backend())? {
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
    match backend_of(workspace, set, set.ecosystem.check_backend())? {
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

fn backend_of(
    workspace: &Path,
    set: &ResolvedSet,
    column: &'static str,
) -> Result<&'static str, BackendError> {
    let flutter = dependency_sets::flutter_pub_set(workspace, set.ecosystem, &set.manifests)?;
    Ok(if flutter {
        "pub_dev"
    } else if dependency_sets::maven_resolver_set(workspace, set) {
        "resolver"
    } else {
        column
    })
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
        "a hex set must list {} or {} in locks",
        dependency_sets::mix_lock()?,
        dependency_sets::REBAR_LOCK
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
        dependency_sets::mix_lock()?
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
        "go sums cover the whole module graph; edit the require in {} and run `dx update --apply <set>`",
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
    let pin_head = head.clone().with_settings(Vec::new());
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
        argv_head: bazel(&pin_head, "run", &[lang_command(set, "go", "go")?, "--"]),
        env: Vec::new(),
        inputs,
        outputs: vec![sum],
        refresh: Vec::new(),
        tool: StagedTool::GoModDownload,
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
    let pin_head = head.clone().with_settings(Vec::new());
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
        argv_head,
        env: Vec::new(),
        inputs,
        outputs: vec![lock],
        refresh: Vec::new(),
        tool: StagedTool::MixDeps,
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
    let pin_head = head.clone().with_settings(Vec::new());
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
        argv_head,
        env: Vec::new(),
        inputs,
        outputs: vec![lock],
        refresh: Vec::new(),
        tool: StagedTool::Rebar3,
    })
}

fn closure_path(
    name: &str,
    path: Option<&String>,
    detail: Option<&String>,
    var: &'static str,
    what: &'static str,
    tool: &'static str,
) -> Result<String, BackendError> {
    match path {
        Some(absolute) if Path::new(absolute).is_absolute() => Ok(absolute.clone()),
        _ => Err(BackendError::BackendUnavailable {
            set: name.to_owned(),
            tool,
            var,
            what,
            detail: detail.cloned(),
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
        closure.uv.as_ref(),
        closure.uv_detail.as_ref(),
        UV_BIN_VAR,
        UV_BIN_WHAT,
        "uv",
    )?;
    let python = closure_path(
        name,
        closure.python.as_ref(),
        closure.python_detail.as_ref(),
        UV_PYTHON_VAR,
        UV_PYTHON_WHAT,
        "uv",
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
#[inline]
pub fn runs_bazel(argv: &[String]) -> bool {
    argv.first()
        .is_some_and(|program| program == dx_process_core::launcher_argv0())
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
            tool_cache(&set.name, "composer", "home")?,
        ),
        (
            "COMPOSER_CACHE_DIR".to_owned(),
            tool_cache(&set.name, "composer", "cache")?,
        ),
    ])
}

fn tool_cache(set: &str, tool: &'static str, name: &str) -> Result<String, BackendError> {
    use std::env;
    let cache =
        rc::user_cache_dir(&|var| env::var(var).ok()).ok_or_else(|| BackendError::NoCacheDir {
            set: set.to_owned(),
            tool,
        })?;
    let path = cache.join("dx").join("update").join(tool).join(name);
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| BackendError::NonUtf8Path {
            set: set.to_owned(),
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
        tool_cache(&set.name, "carton", "local")?,
    )])
}

fn julia_env(set: &ResolvedSet) -> Result<Vec<(String, String)>, BackendError> {
    Ok(vec![(
        "JULIA_DEPOT_PATH".to_owned(),
        tool_cache(&set.name, "julia", "depot")?,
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
        tool_cache(&set.name, "opam", "root")?,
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
        tool_cache(&set.name, "pub", "cache")?,
    )])
}

fn bazel(head: &dx_process::BazelHead, verb: &str, args: &[&str]) -> Vec<String> {
    let mut command_line = head.argv(verb);
    command_line.extend(strings(args));
    command_line
}

#[cfg(test)]
#[path = "backend_tests/mod.rs"]
mod tests;
