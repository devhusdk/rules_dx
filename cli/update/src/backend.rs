mod apt;
mod bazel;
mod cargo;
mod composer;
pub(crate) mod cpan;
mod go;
mod hex;
mod maven;
mod npm;
mod pub_dev;
mod resolver;
mod ruby;
mod swiftpm;
mod uv;

pub use cargo::{CargoRun, cargo_workspace_update};
use dx_adopt::dependency_sets::{self, DependencySetsError, Ecosystem, ResolvedSet, Selection};
use dx_adopt::lock_hubs;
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

const CARGO_BIN_WHAT: &str = "the hermetic cargo from the rules_dx toolchain";

const RUSTC_BIN_WHAT: &str = "the hermetic rustc from the rules_dx toolchain";

pub const UV_VERSION_LINE: &str = concat!("uv ", env!("DX_UV_VERSION"));

const UV_BIN_WHAT: &str = concat!("the pinned uv ", env!("DX_UV_VERSION"), " of rules_dx");

const UV_PYTHON_WHAT: &str = "a pinned Python interpreter";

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
    "the maven lock step resolves the whole set; select the set without a package";

const CARGO_CHECK_SELECTIVE: &str =
    "the crate extension checks the whole lock file; select the set without a package";

const SWIFT_SCRIPT: &str = r#"dir=$1; apply=$2; shift 2; tmp=$(mktemp -d) || exit 1; cp -R "$dir"/. "$tmp" || { rm -rf "$tmp"; exit 1; }; (cd "$tmp" && "$@"); code=$?; if [ $code -eq 0 ] && [ -e "$tmp/$state" ] && ! cmp -s "$tmp/$state" "$dir/$state"; then if [ "$apply" = apply ]; then cp "$tmp/$state" "$dir/$state"; code=$?; else echo "$state is out of date; run dx update" >&2; code=1; fi; fi; rm -rf "$tmp"; exit $code"#;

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
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StagedRun {
    pub added: Option<String>,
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
            StagedTool::MixDeps => {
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
    pub fn get_argv(&self, scratch: &Path, module: &str, version: &str) -> Vec<String> {
        let mut argv = self.argv_head.clone();
        argv.push("-C".to_owned());
        argv.push(scratch.join("out").to_string_lossy().into_owned());
        argv.push("get".to_owned());
        argv.push(format!("{module}/...@{version}"));
        argv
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
    #[error("{detail}")]
    Graph { detail: DxError },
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
    #[error(
        "cannot update {set}: {manifest} names the local package `{path}` outside its folder, and swift runs on a copy of that folder; move the package inside it"
    )]
    OutsidePath {
        set: String,
        manifest: String,
        path: String,
    },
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
            Self::NonUtf8Path { .. } | Self::OutsidePath { .. } => ErrorCode::InvalidPath,
            Self::BackendUnavailable { .. } => ErrorCode::BackendUnavailable,
            Self::NoCacheDir { .. } => ErrorCode::NoCacheDir,
            Self::Graph { .. } => ErrorCode::QueryFailed,
            Self::Hubs { .. } => ErrorCode::SetupHubs,
            Self::Read { .. } => ErrorCode::IoFailed,
        }
    }

    #[must_use]
    #[inline]
    pub const fn location(&self) -> Option<&Location> {
        match *self {
            Self::Graph { ref detail } | Self::Hubs { ref detail } | Self::Read { ref detail } => {
                detail.location()
            }
            Self::BackendUnavailable { .. }
            | Self::NoCacheDir { .. }
            | Self::NonUtf8Path { .. }
            | Self::OfflineRequired { .. }
            | Self::OutsidePath { .. }
            | Self::Unsupported { .. } => None,
        }
    }

    #[must_use]
    #[inline]
    pub fn coded(&self) -> String {
        match *self {
            // Why: their messages already name the failure, so a code prefix would only repeat it.
            Self::Graph { .. }
            | Self::Hubs { .. }
            | Self::Read { .. }
            | Self::Unsupported { .. } => self.to_string(),
            Self::OfflineRequired { .. }
            | Self::NonUtf8Path { .. }
            | Self::OutsidePath { .. }
            | Self::BackendUnavailable { .. }
            | Self::NoCacheDir { .. } => format!("{}: {self}", self.code().name()),
        }
    }
}

impl From<BackendError> for DxError {
    #[inline]
    fn from(error: BackendError) -> Self {
        match error {
            BackendError::Graph { detail }
            | BackendError::Hubs { detail }
            | BackendError::Read { detail } => detail,
            BackendError::BackendUnavailable { .. } | BackendError::NoCacheDir { .. } => {
                Self::infra(error.coded())
            }
            BackendError::Unsupported { .. }
            | BackendError::OfflineRequired { .. }
            | BackendError::NonUtf8Path { .. }
            | BackendError::OutsidePath { .. } => Self::failure(error.coded()),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UvClosure {
    pub cargo: Option<String>,
    pub cargo_detail: Option<String>,
    pub rustc: Option<String>,
    pub python: Option<String>,
    pub python_detail: Option<String>,
    pub uv: Option<String>,
    pub uv_detail: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct Request<'input> {
    pub workspace: &'input Path,
    pub set: &'input ResolvedSet,
    pub selection: &'input Selection,
    pub offline: bool,
    pub head: &'input dx_process::BazelHead,
    pub closure: &'input UvClosure,
}

impl Request<'_> {
    fn online(&self) -> Result<(), BackendError> {
        online(self.set, self.offline)
    }
}

fn online(set: &ResolvedSet, offline: bool) -> Result<(), BackendError> {
    if offline {
        return Err(BackendError::OfflineRequired {
            set: set.name.clone(),
        });
    }
    Ok(())
}

type PlanFn = fn(&Request<'_>) -> Result<BackendPlan, BackendError>;

type CheckFn = fn(&Request<'_>) -> Result<CheckPlan, BackendError>;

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

#[inline]
pub fn uv_label(workspace: &Path) -> Result<String, DxError> {
    dx_module_bazel::workspace_label(workspace, dx_families::UV)
}

#[inline]
pub fn uv_python_label(workspace: &Path) -> Result<Option<String>, DxError> {
    dx_families::command("python", "python_interpreter")
        .map(|label| dx_module_bazel::workspace_label(workspace, label))
        .transpose()
}

pub(crate) fn lang_command(
    workspace: &Path,
    set: &ResolvedSet,
    lang: &str,
    tool: &str,
) -> Result<String, BackendError> {
    let label = dx_families::command(lang, tool).ok_or_else(|| BackendError::Unsupported {
        set: set.name.clone(),
        reason: "the lang.json of this ecosystem names no command for its tool",
    })?;
    workspace_label(workspace, label)
}

fn workspace_label(workspace: &Path, label: &str) -> Result<String, BackendError> {
    dx_module_bazel::workspace_label(workspace, label)
        .map_err(|detail| BackendError::Read { detail })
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
        .map(|key| (*key, null_device(Os::host())))
        .chain(PNPM_ENV)
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

#[must_use]
#[inline]
pub fn cargo_binary_label(repo: &str) -> String {
    format!("@{repo}//rust:cargo_binary")
}

#[inline]
pub fn cargo_tool_labels(workspace: &Path) -> Result<(String, String), DxError> {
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
        | Ecosystem::Apt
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
        | Ecosystem::Bicep
        | Ecosystem::Terraform => None,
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
        dx_env_vars::CARGO_BIN,
        CARGO_BIN_WHAT,
        "cargo",
    )?;
    let rustc = closure_path(
        name,
        closure.rustc.as_ref(),
        closure.cargo_detail.as_ref(),
        dx_env_vars::RUSTC_BIN,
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

const PNPM_TRUSTS_SYSTEM_CA: &str = "--node_options=--use-system-ca";

// Why: the flag above reaches one node process. A pnpm that switches to the `packageManager` version runs as a child of it, which only inherits the environment.
pub const PNPM_ENV: [(&str, &str); 1] = [("NODE_USE_SYSTEM_CA", "1")];

#[inline]
pub fn npm_repeer(
    workspace: &Path,
    head: &dx_process::BazelHead,
    set: &ResolvedSet,
) -> Result<Vec<Run>, BackendError> {
    ["false", "true"]
        .iter()
        .map(|auto| {
            let flag = format!("--config.auto-install-peers={auto}");
            let command = strings(&["install", "--lockfile-only", &flag]);
            Ok(Run {
                argv: configured_pnpm_argv(workspace, head, set, false, &command)?,
                env: npm_env(),
            })
        })
        .collect()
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
    run.extend([pnpm.as_str(), "--", PNPM_TRUSTS_SYSTEM_CA, "--dir"]);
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
    let args = [&[dx_process::DOWNLOAD_TOPLEVEL_FLAG], resolvers].concat();
    bazel(head, "build", &args)
}

#[must_use]
#[inline]
pub fn resolver_run_argv(
    head: &dx_process::BazelHead,
    resolver: &str,
    args: &[&str],
) -> Vec<String> {
    bazel(head, "run", &[&[resolver, "--"], args].concat())
}

#[inline]
pub fn plan_configured_bazel_lock(
    set: &ResolvedSet,
    offline: bool,
    head: &dx_process::BazelHead,
) -> Result<DirRun, BackendError> {
    online(set, offline)?;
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
    gem: Option<&str>,
    offline: bool,
    head: &dx_process::BazelHead,
) -> Result<DirRun, BackendError> {
    online(set, offline)?;
    let resolver = resolver::resolver(workspace, set)?;
    let dir = workspace.join(&set.dir);
    let mut argv = resolver_run_argv(head, &resolver, &["--dir", &dir.to_string_lossy()]);
    if let Some(name) = gem {
        argv.extend(strings(&["--upgrade", name]));
    }
    Ok(DirRun {
        argv,
        dir: set.dir.clone(),
        env: resolver_env(workspace, head),
    })
}

#[inline]
pub fn plan_flutter_lock(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
) -> Result<DirRun, BackendError> {
    Ok(DirRun {
        argv: pub_argv(workspace, set, head, &["get"])?,
        dir: set.dir.clone(),
        env: pub_env(set)?,
    })
}

#[inline]
pub fn plan_swift_state(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
) -> Result<DirRun, BackendError> {
    Ok(DirRun {
        argv: swift_argv(
            workspace,
            set,
            head,
            true,
            &strings(&["package", "resolve"]),
        )?,
        dir: set.dir.clone(),
        env: Vec::new(),
    })
}

#[inline]
pub fn plan_cpan_state(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
) -> Result<DirRun, BackendError> {
    Ok(DirRun {
        argv: carton_argv(workspace, set, head, cpan::EMPTY_INSTALL_DIR, &["install"])?,
        dir: set.dir.clone(),
        env: carton_env(set)?,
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

fn credential_helpers(
    workspace: &Path,
    head: &dx_process::BazelHead,
) -> Option<dx_http::credential_helper::CredentialHelpers> {
    rc::credential_helpers(
        &|name| std::env::var(name).ok(),
        workspace,
        &rc::read_file,
        rc::current().read_user_rc,
        &head.startup,
        &head.options,
    )
}

#[inline]
pub fn download_client(
    workspace: &Path,
    head: &dx_process::BazelHead,
    settings: dx_http::Settings,
) -> Result<dx_http::Client, dx_http::Error> {
    let config = downloader_config(workspace, head);
    let client = dx_http::Client::for_downloads(settings, config.as_deref())?
        .with_netrc(|name| std::env::var(name).ok())?;
    Ok(client.with_credential_helpers(credential_helpers(workspace, head)))
}

#[must_use]
#[inline]
pub fn resolver_env(workspace: &Path, head: &dx_process::BazelHead) -> Vec<(String, String)> {
    let config = downloader_config(workspace, head).map(|path| {
        (
            dx_process_core::DOWNLOADER_CONFIG_ENV.to_owned(),
            path.to_string_lossy().into_owned(),
        )
    });
    let helpers = credential_helpers(workspace, head).map(|helpers| {
        (
            dx_process_core::CREDENTIAL_HELPERS_ENV.to_owned(),
            helpers.encode(),
        )
    });
    config.into_iter().chain(helpers).collect()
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
pub fn plan_configured(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let (plan, _) = backend_of(request, request.set.ecosystem.plan_backend())?;
    let planned = plan(request)?;
    let extra = resolver_env(request.workspace, request.head);
    Ok(plan_with_env(planned, &extra))
}

#[inline]
pub fn plan_configured_edit(request: &Request<'_>) -> Result<BackendPlan, BackendError> {
    let plan = match request.set.ecosystem {
        Ecosystem::Cargo => cargo::plan_edit,
        Ecosystem::Uv => uv::plan_edit,
        Ecosystem::Cpan => cpan::plan_edit,
        _ => return plan_configured(request),
    };
    let planned = plan(request)?;
    let extra = resolver_env(request.workspace, request.head);
    Ok(plan_with_env(planned, &extra))
}

#[inline]
pub fn check_configured(request: &Request<'_>) -> Result<CheckPlan, BackendError> {
    let (_, check) = backend_of(request, request.set.ecosystem.check_backend())?;
    let planned = check(request)?;
    let extra = resolver_env(request.workspace, request.head);
    Ok(check_with_env(planned, &extra))
}

fn backend(name: &str) -> Option<(PlanFn, CheckFn)> {
    Some(match name {
        "apt" => (apt::plan, apt::check),
        "bazel" => (bazel::plan, bazel::check),
        "cargo" => (cargo::plan, cargo::check),
        "composer" => (composer::plan, composer::check),
        "cpan" => (cpan::plan, cpan::check),
        "go" => (go::plan, go::check),
        "hex" => (hex::plan, hex::check),
        "maven" => (maven::plan, maven::check),
        "npm" => (npm::plan, npm::check),
        "pub_dev" => (pub_dev::plan, pub_dev::check),
        "resolver" => (resolver::plan, resolver::check),
        "ruby" => (ruby::plan, ruby::check),
        "swiftpm" => (swiftpm::plan, swiftpm::check),
        "uv" => (uv::plan, uv::check),
        _ => return None,
    })
}

fn backend_of(
    request: &Request<'_>,
    column: &'static str,
) -> Result<(PlanFn, CheckFn), BackendError> {
    let Request { workspace, set, .. } = *request;
    let flutter = dependency_sets::flutter_pub_set(workspace, set.ecosystem, &set.manifests)?;
    let name = if flutter {
        "pub_dev"
    } else if dependency_sets::maven_resolver_set(workspace, set) {
        "resolver"
    } else {
        column
    };
    backend(name).ok_or_else(|| BackendError::Unsupported {
        set: set.name.clone(),
        reason: "the ecosystems.json row of this ecosystem names no update backend",
    })
}

fn hex_lock_missing() -> Result<&'static str, BackendError> {
    static TEXT: OnceLock<String> = OnceLock::new();
    if let Some(text) = TEXT.get() {
        return Ok(text);
    }
    let text = format!(
        "a hex set must list {} in locks",
        dependency_sets::mix_lock()?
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

fn go_staged(request: &Request<'_>) -> Result<StagedRun, BackendError> {
    let Request {
        workspace,
        set,
        head,
        ..
    } = *request;
    request.online()?;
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
        added: None,
        argv_head: bazel(
            &pin_head,
            "run",
            &[&lang_command(workspace, set, "go", "go")?, "--"],
        ),
        env: Vec::new(),
        inputs,
        outputs: vec![sum],
        refresh: Vec::new(),
        tool: StagedTool::GoModDownload,
    })
}

fn hex_staged(
    request: &Request<'_>,
    command: &str,
    packages: &[String],
) -> Result<StagedRun, BackendError> {
    let Request {
        workspace,
        set,
        head,
        ..
    } = *request;
    request.online()?;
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
        &[
            &lang_command(workspace, set, "elixir", "mix")?,
            "--",
            command,
        ],
    );
    argv_head.extend(packages.iter().cloned());
    Ok(StagedRun {
        added: None,
        argv_head,
        env: Vec::new(),
        inputs,
        outputs: vec![lock],
        refresh: Vec::new(),
        tool: StagedTool::MixDeps,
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
    request: &Request<'_>,
    check: bool,
    offline: bool,
) -> Result<Vec<String>, BackendError> {
    let set = request.set;
    let mut argv = uv_lock_argv(&set.name, &set.dir, request.closure, check, offline)?;
    argv.extend(dependency_sets::uv_package_flags(request.workspace, set)?);
    Ok(argv)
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
        dx_env_vars::UV_BIN,
        UV_BIN_WHAT,
        "uv",
    )?;
    let python = closure_path(
        name,
        closure.python.as_ref(),
        closure.python_detail.as_ref(),
        dx_env_vars::UV_PYTHON,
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
        "--system-certs",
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
    setup: &str,
    command: &[&str],
) -> Result<Vec<String>, BackendError> {
    let dir = set_dir(workspace, set)?;
    let under = format!("--run_under=cd {} &&{setup}", shell::quote(&dir));
    let mut argv = bazel(
        head,
        "run",
        &[
            &under,
            &lang_command(workspace, set, "perl", "carton")?,
            "--",
        ],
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
    refuse_outside_packages(workspace, set)?;
    let mode = if apply { "apply" } else { "check" };
    let under = format!(
        "--run_under=sh -c 'state={}; {SWIFT_SCRIPT}' sh {} {mode}",
        lock_hubs::state_of("swiftpm")?,
        shell::quote(&dir)
    );
    let mut argv = bazel(
        head,
        "run",
        &[
            &under,
            &lang_command(workspace, set, "swift", "swift")?,
            "--",
        ],
    );
    argv.extend(command.iter().cloned());
    Ok(argv)
}

fn refuse_outside_packages(workspace: &Path, set: &ResolvedSet) -> Result<(), BackendError> {
    for manifest in &set.manifests {
        let text = dx_atomic_fs::path_io::read_to_string_if_exists(&workspace.join(manifest))
            .map_err(|error| BackendError::Read {
                detail: DxError::failure(error.to_string()),
            })?;
        let Some(Ok(contents)) = text.as_deref().map(dx_package_swift::parse) else {
            continue;
        };
        if let Some(package) = contents
            .packages
            .iter()
            .find(|package| package.is_local() && leaves_folder(&package.location))
        {
            return Err(BackendError::OutsidePath {
                set: set.name.clone(),
                manifest: manifest.clone(),
                path: package.location.clone(),
            });
        }
    }
    Ok(())
}

fn leaves_folder(path: &str) -> bool {
    use std::path::Component;
    let path = Path::new(path);
    path.is_relative()
        && path
            .components()
            .try_fold(0usize, |depth, component| match component {
                Component::ParentDir => depth.checked_sub(1),
                Component::Normal(_) => Some(depth + 1),
                _ => Some(depth),
            })
            .is_none()
}

fn carton_env(set: &ResolvedSet) -> Result<Vec<(String, String)>, BackendError> {
    Ok(vec![(
        "PERL_CARTON_PATH".to_owned(),
        tool_cache(&set.name, "carton", &cpan::install_dir_name(set)?)?,
    )])
}

fn pub_argv(
    workspace: &Path,
    set: &ResolvedSet,
    head: &dx_process::BazelHead,
    command: &[&str],
) -> Result<Vec<String>, BackendError> {
    let dir = set_dir(workspace, set)?;
    let mut argv = bazel(
        head,
        "run",
        &[&lang_command(workspace, set, "flutter", "pub")?, "--"],
    );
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
