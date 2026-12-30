use super::chosen::choose_beside_builtins;
use super::dep_edit::configured_kind;
use super::guard::package_manifests;
use super::update_graph::Graph;
use super::update_unused::{self, Findings as DepFindings, Missing};
use alloc::collections::BTreeMap;
use core::slice;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use dx_adopt::dependency_sets::{self, DependencySetsError, Ecosystem, Selection};
use dx_adopt::includes::included_module_files;
use dx_atomic_fs::path_io::{if_exists, list_reason, read_reason};
use dx_audit::locks;
use dx_ecosystems::UpdateSet;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::{DxError, Location};
use dx_exec_audit::package_origins;
use dx_exec_core::common::{Env, check_stdout_write, emit_built, operational, report_dx_error};
use dx_exec_core::failure::{report_failure, report_problems};
use dx_lockfiles::opam::LOCKED_SUFFIX;
use dx_module_bazel::{ModuleError, ModuleFile, workspace_label};
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, command_finished, command_started, located_event,
    notice_event,
};
use dx_path_resolve::workspace;
use dx_plan::args::{Invocation, is_version};
use dx_plan::resolve::QueryRunner;
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use dx_process_core::capture::RunOptions;
use dx_process_core::interrupted;
use dx_update::backend;
use dx_update::discover::LookupError;
use dx_update::discover::Overridden;
use dx_update::discover::ParseFault;
use dx_update::discover::locked::{self, Source};
use dx_update::discover::{
    Candidate, Fetch, Findings, Origins, Registry, Scope, bcr, cabal, cargo, composer, containers,
    cpan, dub, github, go, hex, julia, luarocks, maven, npm, nuget, opam, pub_dev, pypi, ruby,
    swiftpm,
};
use dx_update::edit::UpdateRequest;
use dx_update::edit::gha;
use dx_update::pins;
use std::env;
use std::fs;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::thread;

const OPAM_SNAPSHOT_ENV: &str = "DX_OPAM_SNAPSHOT_DIR";

const ACTIONS_SELECTOR: &str = github::ACTIONS_SET;
const BAZELVERSION_SELECTOR: &str = "bazel:.bazelversion";
const CONTAINERS_SELECTOR: &str = containers::SET;
const MODULES_SELECTOR: &str = bcr::SET;
const PINS_SELECTOR: &str = pins::SET;
const BCR_NEWEST_SELECTOR: &str = "bcr:newest";
const MODULE_BAZEL: &str = "MODULE.bazel";
const BCR_NEWEST_FILE: &str = "core/modules/bcr_newest.json";

const BAZEL_TIMEOUT: Duration = Duration::from_mins(30);

const MANIFEST_ACCEPT: &str = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";

const ARCHIVE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;

const DOCUMENT_LIMIT: u64 = 10 * 1024 * 1024;

const UNPACKED_LIMIT: u64 = 64 * 1024 * 1024;

const COMMAND_MODE: &str = "default";

const LOOKUP_WORKERS: usize = 8;

#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Builtins {
    actions: Option<Vec<String>>,
    bazelversion: bool,
    bcr_newest: bool,
    containers: Option<Vec<String>>,
    modules: Option<Vec<String>>,
    pins: Option<Vec<String>>,
}

impl Builtins {
    pub(super) fn full_sets(&self) -> Vec<String> {
        self.sets_where(Vec::is_empty)
    }

    pub(super) fn leave_modules(&mut self) {
        self.modules = None;
    }

    pub(super) fn package_sets(&self) -> Vec<String> {
        self.sets_where(|packages| !packages.is_empty())
    }

    fn sets_where(&self, keep: fn(&Vec<String>) -> bool) -> Vec<String> {
        [
            (ACTIONS_SELECTOR, &self.actions),
            (CONTAINERS_SELECTOR, &self.containers),
            (MODULES_SELECTOR, &self.modules),
            (PINS_SELECTOR, &self.pins),
        ]
        .into_iter()
        .filter(|&(_, picked)| picked.as_ref().is_some_and(keep))
        .map(|(set, _)| set.to_owned())
        .collect()
    }
}

pub(super) struct Collected {
    pub ecosystems: BTreeMap<String, Ecosystem>,
    pub found: Findings,
    pub registries: BTreeMap<String, Registry>,
    pub unsupported: Vec<String>,
}

#[derive(Default)]
struct Acc {
    ecosystems: BTreeMap<String, Ecosystem>,
    found: Findings,
    reads: Findings,
    registries: BTreeMap<String, Registry>,
    unsupported: Vec<String>,
}

#[derive(Clone, Copy)]
struct Ctx<'src> {
    fetch: &'src (dyn Fetch + Sync),
    name: &'src str,
    only: &'src [String],
    origins: &'src Origins,
    prereleases: bool,
    startup: &'src [String],
    target: &'src dependency_sets::ResolvedTarget,
    workspace: &'src Path,
}

struct HttpFetch(Result<dx_http::Client, dx_http::Error>);

impl<'src> Ctx<'src> {
    const fn scope(&self) -> Scope<'src> {
        Scope {
            only: self.only,
            origins: self.origins,
        }
    }
}

impl HttpFetch {
    fn client(&self) -> Result<&dx_http::Client, DxError> {
        self.0.as_ref().map_err(|error| http_error(error.clone()))
    }

    fn new(workspace: &Path, head: &dx_process::BazelHead) -> Self {
        Self(
            backend::download_client(workspace, head, http_settings())
                .map(|client| client.with_github_token(dx_process::github_token)),
        )
    }
}

impl Fetch for HttpFetch {
    fn digest(&self, url: &str) -> Result<String, DxError> {
        let headers = self
            .client()?
            .head(url, &[("Accept", MANIFEST_ACCEPT)])
            .map_err(http_error)?;
        headers
            .get("docker-content-digest")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
            .ok_or_else(|| DxError::failure("no Docker-Content-Digest header"))
    }

    fn download_sha256(&self, url: &str) -> Result<String, DxError> {
        self.client()?
            .sha256(url, &[], ARCHIVE_LIMIT)
            .map_err(|error| match error {
                dx_http::Error::Status {
                    code,
                    url: url_next,
                } => DxError::failure(format!("HTTP {code} for {url_next}")),
                other @ (dx_http::Error::Config(_)
                | dx_http::Error::Blocked(_)
                | dx_http::Error::Transport { .. }
                | dx_http::Error::TooLarge { .. }
                | dx_http::Error::Tried(_)
                | dx_http::Error::Write { .. }) => http_error(other),
            })
    }

    fn get(&self, url: &str) -> Result<String, DxError> {
        self.client()?
            .text(url, &[], DOCUMENT_LIMIT)
            .map_err(http_error)
    }

    fn get_gzip(&self, url: &str) -> Result<String, DxError> {
        let packed = self
            .client()?
            .bytes(url, &[], DOCUMENT_LIMIT)
            .map_err(http_error)?;
        let text = dx_archive::gunzip(packed.as_slice(), UNPACKED_LIMIT)
            .map_err(|error| DxError::failure(format!("cannot unpack {url}: {error}")))?;
        String::from_utf8(text)
            .map_err(|error| DxError::failure(format!("{url} is not UTF-8: {error}")))
    }
}

fn pick(picked: &mut Option<Vec<String>>, selector: &str, target: &str) -> bool {
    let Some(rest) = target.strip_prefix(selector) else {
        return false;
    };
    if rest.is_empty() {
        *picked = Some(Vec::new());
        return true;
    }
    let Some(package) = rest.strip_prefix(':') else {
        return false;
    };
    match *picked {
        Some(ref packages) if packages.is_empty() => {}
        Some(ref mut packages) => packages.push(package.to_owned()),
        None => *picked = Some(vec![package.to_owned()]),
    }
    true
}

pub(super) fn split_builtin(targets: &[String]) -> (Builtins, Vec<String>) {
    let mut builtins = Builtins::default();
    let mut rest = Vec::new();
    if targets.is_empty() {
        builtins.actions = Some(Vec::new());
        builtins.bazelversion = true;
        builtins.containers = Some(Vec::new());
        builtins.modules = Some(Vec::new());
        builtins.pins = Some(Vec::new());
        return (builtins, rest);
    }
    for target in targets {
        if target == BAZELVERSION_SELECTOR {
            builtins.bazelversion = true;
        } else if target == BCR_NEWEST_SELECTOR {
            builtins.bcr_newest = true;
        } else if pick(&mut builtins.modules, MODULES_SELECTOR, target) {
            builtins.bazelversion |= target == MODULES_SELECTOR;
        } else if !(pick(&mut builtins.actions, ACTIONS_SELECTOR, target)
            || pick(&mut builtins.containers, CONTAINERS_SELECTOR, target)
            || pick(&mut builtins.pins, PINS_SELECTOR, target))
        {
            rest.push(target.clone());
        }
    }
    (builtins, rest)
}

fn http_settings() -> dx_http::Settings {
    dx_http::Settings {
        user_agent: format!("rules_dx/{}", dx_adopt::DX_VERSION),
        ..dx_http::Settings::default()
    }
}

#[inline]
#[must_use]
pub fn registry_fetch(workspace: &Path, head: &dx_process::BazelHead) -> impl Fetch + Sync + use<> {
    HttpFetch::new(workspace, head)
}

#[inline]
pub fn release_fetch(
    workspace: &Path,
    head: &dx_process::BazelHead,
    url: &str,
) -> Result<Option<String>, DxError> {
    let settings = dx_http::Settings {
        https_only: !dx_module_bazel::is_loopback_http(url),
        ..http_settings()
    };
    let text = backend::download_client(workspace, head, settings).and_then(|client| {
        client
            .with_github_token(dx_process::github_token)
            .text(url, &[], DOCUMENT_LIMIT)
    });
    match text {
        Ok(text) => Ok(Some(text)),
        Err(dx_http::Error::Status { code: 404, .. }) => Ok(None),
        Err(error) => Err(http_error(error)),
    }
}

pub(crate) fn execute_update_outdated(invocation: &Invocation, env: Env<'_>) -> i32 {
    let fetch = registry_fetch(env.workspace, &invocation.bazel_head());
    run(invocation, env, &fetch)
}

fn run(invocation: &Invocation, env: Env<'_>, fetch: &(dyn Fetch + Sync)) -> i32 {
    let Env {
        workspace,
        query_runner,
        tree,
        out,
        err,
        ..
    } = env;
    if invocation.offline {
        return operational(
            invocation,
            out,
            err,
            ErrorCode::OfflineRequired,
            "dx update --outdated reads package registries; drop --offline",
        );
    }
    let (builtins, selectors) = split_builtin(&invocation.targets);
    let chosen = match choose_beside_builtins(invocation, tree, query_runner, &selectors) {
        Ok(chosen) => chosen,
        Err(failure) => return report_failure(invocation.output, out, err, &failure),
    };
    let resolved = &chosen.targets;
    let json = invocation.output == OutputMode::Json;
    if json && let Err(exit) = emit_built(out, command_started("update", COMMAND_MODE)) {
        return exit;
    }
    if let Err(exit) = chosen.emit_gaps(invocation.output, out) {
        return exit;
    }
    let Collected {
        found,
        unsupported,
        ecosystems,
        ..
    } = collect(
        workspace,
        &invocation.bazel_startup_options,
        resolved,
        &builtins,
        false,
        fetch,
    );
    let startup = &invocation.bazel_startup_options;
    let compared = Compared::read(workspace, resolved, query_runner, startup);
    if let Some(ref error) = compared.unread
        && interrupted().is_some()
    {
        return report_dx_error(invocation.output, out, err, ErrorCode::UpdateFailed, error);
    }
    let findings_fail =
        dx_output::meets_threshold(dx_output::Severity::Warning, invocation.fail_on)
            && !(compared.unused.unused.is_empty() && compared.missing.is_empty());
    let unread_exit = compared
        .unread
        .as_ref()
        .map_or(dx_error::EXIT_SUCCESS, DxError::exit_code);
    let exit = if found.io_failed {
        dx_error::EXIT_INFRA
    } else {
        unread_exit.max(i32::from(!found.errors.is_empty() || findings_fail))
    };
    if let Err(code) = if json {
        emit_json(out, &found, &unsupported, &ecosystems, &compared, exit)
    } else {
        emit_text(out, &found, &unsupported, &ecosystems, &compared)
    } {
        return code;
    }
    report_lookups(err, ErrorCode::UpdateOutdatedLookupFailed, &found.errors);
    if let Some(ref error) = compared.unread {
        report_problems(err, ErrorCode::UpdateFailed, &[error.message().to_owned()]);
    }
    exit
}

#[derive(Default)]
struct Compared {
    missing: Vec<Missing>,
    unread: Option<DxError>,
    unused: DepFindings,
}

impl Compared {
    fn read(
        workspace: &Path,
        resolved: &[dependency_sets::ResolvedTarget],
        query: &dyn QueryRunner,
        startup: &[String],
    ) -> Self {
        let graph = Graph::new(workspace, query, startup, resolved);
        let mut compared = Self::default();
        let read = update_unused::find(&graph, resolved).and_then(|unused| {
            compared.unused = unused;
            update_unused::find_missing(&graph, resolved)
        });
        match read {
            Ok(missing) => compared.missing = missing,
            Err(error) => compared.unread = Some(error),
        }
        compared
    }
}

pub(crate) fn report_lookups(err: &mut dyn Write, code: ErrorCode, errors: &[LookupError]) {
    let problems: Vec<String> = errors
        .iter()
        .map(|error| format!("{}:{} ({})", error.set, error.package, error.reason))
        .collect();
    report_problems(err, code, &problems);
}

fn opam_snapshot_argv(workspace: &Path, startup: &[String]) -> Result<Vec<String>, DxError> {
    let opam = dx_families::command("ocaml", "opam")
        .ok_or_else(|| DxError::infra("ocaml/lang.json names no opam command".to_owned()))?;
    let label = workspace_label(workspace, opam)?;
    let mut argv = dx_process::BazelHead::default()
        .with_startup(startup.to_vec())
        .argv("run");
    argv.extend([label.as_str(), "--", "snapshot-dir"].map(str::to_owned));
    Ok(argv)
}

pub(super) fn opam_snapshot_dir(workspace: &Path, startup: &[String]) -> Result<PathBuf, DxError> {
    if let Some(dir) = env::var_os(OPAM_SNAPSHOT_ENV) {
        return Ok(PathBuf::from(dir));
    }
    let argv = opam_snapshot_argv(workspace, startup)?;
    let Some((program, tail)) = argv.split_first() else {
        return Err(DxError::infra("bazel run has no program".to_owned()));
    };
    let output = capture::run_checked_with(
        Command::new(program).args(tail).current_dir(workspace),
        BAZEL_TIMEOUT,
        RunOptions::default().with_foreground(),
    )
    .map_err(snapshot_error)?;
    let text = output.stdout_text();
    match text
        .lines()
        .last()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => Err(DxError::failure(
            "the opam wrapper printed no snapshot directory",
        )),
    }
}

fn snapshot_error(error: RunError) -> DxError {
    match error {
        RunError::Spawn { source, .. } => DxError::from_io(
            format!("cannot run bazel for the opam snapshot: {source}"),
            &source,
        ),
        RunError::Failed { .. }
        | RunError::OutputTooLarge { .. }
        | RunError::TimedOut { .. }
        | _ => DxError::failure("bazel could not provide the opam-repository snapshot"),
    }
}

fn hub_name(
    lookup: Result<&'static str, dx_adopt::AdoptError>,
    set: &str,
    reads: &mut Findings,
) -> Option<&'static str> {
    match lookup {
        Ok(name) => Some(name),
        Err(error) => {
            reads.fail(set, "", &DxError::from(&DependencySetsError::from(error)));
            None
        }
    }
}

pub(super) fn collect(
    workspace: &Path,
    startup: &[String],
    resolved: &[dependency_sets::ResolvedTarget],
    builtins: &Builtins,
    prereleases: bool,
    fetch: &(dyn Fetch + Sync),
) -> Collected {
    let mut acc = Acc::default();
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    thread::scope(|scope| {
        let _builtins = scope.spawn(|| {
            let mut found = Findings::default();
            run_builtins(builtins, workspace, prereleases, fetch, &mut found);
            if let Ok(mut all) = done.lock() {
                all.push((
                    0,
                    Acc {
                        found,
                        ..Acc::default()
                    },
                ));
            }
        });
        for _ in 0..resolved.len().min(LOOKUP_WORKERS) {
            let _worker = scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(target) = resolved.get(index) else {
                        return;
                    };
                    let part = collect_target(workspace, startup, target, prereleases, fetch);
                    if let Ok(mut all) = done.lock() {
                        all.push((index + 1, part));
                    }
                }
            });
        }
    });
    let mut parts = done.into_inner().unwrap_or_default();
    parts.sort_by_key(|&(index, _)| index);
    for (_, part) in parts {
        acc.ecosystems.extend(part.ecosystems);
        acc.registries.extend(part.registries);
        acc.reads.merge(part.reads);
        acc.unsupported.extend(part.unsupported);
        acc.found.merge(part.found);
    }
    let Acc {
        mut found,
        reads,
        unsupported,
        registries,
        ecosystems,
    } = acc;
    found.merge(reads);
    found.candidates.sort_by(|left, right| {
        (&left.set, &left.package, &left.current).cmp(&(&right.set, &right.package, &right.current))
    });
    found.candidates.dedup();
    Collected {
        ecosystems,
        found,
        registries,
        unsupported,
    }
}

fn collect_target(
    workspace: &Path,
    startup: &[String],
    target: &dependency_sets::ResolvedTarget,
    prereleases: bool,
    fetch: &(dyn Fetch + Sync),
) -> Acc {
    let mut acc = Acc::default();
    let only: &[String] = match target.request {
        Selection::Full => &[],
        Selection::Packages(ref names) => names,
    };
    let name = target.set.name.as_str();
    let _unused1 = acc.ecosystems.insert(name.to_owned(), target.set.ecosystem);
    let unread = target
        .set
        .unread
        .clone()
        .or_else(|| read_failure(workspace, &target.set));
    if let Some(error) = unread {
        acc.reads.fail(name, "", &DxError::from(&error));
        return acc;
    }
    let (origins, failure) = match package_origins(workspace, &target.set) {
        Ok(found) => (found, None),
        Err(error) => (Origins::Unreadable, Some(DxError::from(&error))),
    };
    let cx = Ctx {
        fetch,
        name,
        only,
        origins: &origins,
        prereleases,
        startup,
        target,
        workspace,
    };
    collect_set(&mut acc, &cx);
    if let Some(error) = failure
        && acc.found.errors.is_empty()
        && acc.reads.errors.is_empty()
    {
        acc.reads.fail(name, "", &error);
    }
    acc
}

fn read_failure(
    workspace: &Path,
    set: &dependency_sets::ResolvedSet,
) -> Option<DependencySetsError> {
    dependency_sets::check_files(workspace, set, false)
        .and_then(|()| dependency_sets::check_backend_settings(workspace, set))
        .err()
        .filter(|error| match *error {
            DependencySetsError::OutsideWorkspace { .. } | DependencySetsError::Read { .. } => true,
            DependencySetsError::MissingFile { .. } if set.manifests.is_empty() => true,
            DependencySetsError::MissingPinnedLock { .. } => matches!(
                set.ecosystem,
                Ecosystem::Go | Ecosystem::LuaRocks | Ecosystem::Opam
            ),
            _ => set.ecosystem == Ecosystem::Go,
        })
}

fn collect_set(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        only,
        name,
        prereleases,
        fetch,
        ..
    } = *cx;
    match target.set.ecosystem {
        Ecosystem::Cargo => {
            let _unused2 = acc.registries.insert(name.to_owned(), Registry::Crates);
            let manifests = read_files(
                workspace,
                name,
                &target.set.manifests,
                &mut acc.reads,
                cargo::manifest,
            );
            acc.found.merge(cargo::outdated(
                name,
                &manifests,
                cx.scope(),
                prereleases,
                cargo::DEFAULT_BASE,
                cargo::API_BASE,
                fetch,
            ));
        }
        Ecosystem::Go => {
            let _unused3 = acc.registries.insert(name.to_owned(), Registry::Go);
            let manifests = read_files(
                workspace,
                name,
                &target.set.manifests,
                &mut acc.reads,
                go::manifest,
            );
            acc.found.merge(go::outdated(
                name,
                &manifests,
                cx.scope(),
                prereleases,
                go::DEFAULT_BASE,
                fetch,
            ));
        }
        Ecosystem::Nuget => {
            let _unused4 = acc.registries.insert(name.to_owned(), Registry::Nuget);
            let props = read_files(
                workspace,
                name,
                &target.set.manifests,
                &mut acc.reads,
                dx_lockfiles::packages_props::parse,
            );
            acc.found.merge(nuget::outdated(
                name,
                &props,
                cx.scope(),
                prereleases,
                nuget::DEFAULT_BASE,
                fetch,
            ));
        }
        Ecosystem::Ruby => {
            let _unused5 = acc.registries.insert(name.to_owned(), Registry::Rubygems);
            let gemfiles = read_files(
                workspace,
                name,
                &target.set.manifests,
                &mut acc.reads,
                |text| dx_gemfile::parse(text).map(|contents| contents.gems),
            );
            acc.found.merge(ruby::outdated(
                name,
                &gemfiles,
                cx.scope(),
                prereleases,
                ruby::DEFAULT_BASE,
                fetch,
            ));
        }
        Ecosystem::Cpan => {
            let _unused6 = acc.registries.insert(name.to_owned(), Registry::Metacpan);
            let cpanfiles = read_files(
                workspace,
                name,
                &target.set.manifests,
                &mut acc.reads,
                |text| dx_cpanfile::parse(text).map(|contents| contents.modules),
            );
            acc.found.merge(cpan::outdated(
                name,
                &cpanfiles,
                only,
                prereleases,
                cpan::DEFAULT_BASE,
                fetch,
            ));
        }
        Ecosystem::Npm => {
            let _unused7 = acc.registries.insert(name.to_owned(), Registry::Npm);
            let manifests = read_files(
                workspace,
                name,
                &target.set.manifests,
                &mut acc.reads,
                npm::manifest,
            );
            acc.found.merge(npm::outdated(
                name,
                &manifests,
                cx.scope(),
                prereleases,
                npm::DEFAULT_BASE,
                fetch,
            ));
        }
        Ecosystem::Uv => {
            let _unused8 = acc.registries.insert(name.to_owned(), Registry::Pypi);
            let manifests = read_files(
                workspace,
                name,
                &target.set.manifests,
                &mut acc.reads,
                pypi::manifest,
            );
            acc.found.merge(pypi::outdated(
                name,
                &manifests,
                cx.scope(),
                prereleases,
                pypi::DEFAULT_BASE,
                fetch,
            ));
        }
        Ecosystem::Maven => collect_maven(acc, cx),
        Ecosystem::Composer => collect_composer(acc, cx),
        Ecosystem::Cabal => collect_cabal(acc, cx),
        Ecosystem::SwiftPm => collect_swiftpm(acc, cx),
        Ecosystem::Opam => collect_opam(acc, cx),
        Ecosystem::Julia => collect_julia(acc, cx),
        Ecosystem::Dub => collect_dub(acc, cx),
        Ecosystem::LuaRocks => collect_luarocks(acc, cx),
        Ecosystem::Pub => collect_pub_dev(acc, cx),
        Ecosystem::Hex => collect_hex(acc, cx),
        Ecosystem::Ansible => collect_locked(acc, cx, Source::AnsibleGalaxy, Registry::Galaxy),
        Ecosystem::Bicep => collect_locked(acc, cx, Source::Mcr, Registry::Mcr),
        Ecosystem::Fpm | Ecosystem::Zig => {
            collect_locked(acc, cx, Source::GitHubTags, Registry::Forge);
        }
        Ecosystem::PowerShell => collect_locked(
            acc,
            cx,
            Source::PowerShellGallery,
            Registry::PowerShellGallery,
        ),
        Ecosystem::Terraform => collect_locked(
            acc,
            cx,
            Source::TerraformRegistry,
            Registry::TerraformRegistry,
        ),
        Ecosystem::Apt | Ecosystem::Bazel | Ecosystem::Deno => {
            acc.unsupported.push(name.to_owned());
        }
    }
}

fn collect_maven(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        name,
        prereleases,
        fetch,
        ..
    } = *cx;
    let _unused10 = acc.registries.insert(name.to_owned(), Registry::Maven);
    let resolved: BTreeMap<String, String> = read_files(
        workspace,
        name,
        &target.set.locks,
        &mut acc.reads,
        locks::parse_maven_install,
    )
    .into_iter()
    .flatten()
    .map(|package| (package.name, package.version))
    .collect();
    for coordinates in read_files(
        workspace,
        name,
        &target.set.manifests,
        &mut acc.reads,
        maven::catalog_coordinates,
    ) {
        acc.found.merge(maven::outdated_coordinates(
            name,
            &coordinates,
            &resolved,
            cx.scope(),
            prereleases,
            maven::DEFAULT_BASE,
            fetch,
        ));
    }
}

fn collect_composer(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        name,
        prereleases,
        fetch,
        ..
    } = *cx;
    let _unused11 = acc.registries.insert(name.to_owned(), Registry::Packagist);
    let manifests = read_files(
        workspace,
        name,
        &target.set.manifests,
        &mut acc.reads,
        dx_lockfiles::composer::requirements,
    );
    let Some(lock_name) = hub_name(dependency_sets::composer_lock(), name, &mut acc.reads) else {
        return;
    };
    let locks: Vec<String> = target
        .set
        .locks
        .iter()
        .filter(|lock| lock.ends_with(lock_name))
        .cloned()
        .collect();
    acc.found.merge(composer::outdated(
        name,
        &manifests,
        &read_files(
            workspace,
            name,
            &locks,
            &mut acc.reads,
            dx_lockfiles::composer::packages,
        ),
        cx.scope(),
        prereleases,
        composer::DEFAULT_BASE,
        fetch,
    ));
}

fn collect_cabal(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        only,
        name,
        fetch,
        ..
    } = *cx;
    let _unused12 = acc.registries.insert(name.to_owned(), Registry::Hackage);
    let cabal_files =
        match package_manifests(workspace, target.set.ecosystem, &target.set.manifests) {
            Ok(files) => files,
            Err(error) => {
                acc.reads.fail(name, name, &error);
                return;
            }
        };
    let freezes: Vec<String> = target
        .set
        .locks
        .iter()
        .filter(|lock| lock.ends_with(Ecosystem::Cabal.lockfile()))
        .cloned()
        .collect();
    acc.found.merge(cabal::outdated(
        name,
        &read_files(
            workspace,
            name,
            &cabal_files,
            &mut acc.reads,
            dx_lockfiles::cabal::package,
        ),
        &read_files(
            workspace,
            name,
            &freezes,
            &mut acc.reads,
            dx_lockfiles::cabal_freeze::pins,
        ),
        only,
        cabal::DEFAULT_BASE,
        fetch,
    ));
}

fn collect_swiftpm(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        only,
        name,
        prereleases,
        fetch,
        ..
    } = *cx;
    let _unused13 = acc.registries.insert(name.to_owned(), Registry::SwiftUrl);
    let Some(lock_name) = hub_name(dependency_sets::package_resolved(), name, &mut acc.reads)
    else {
        return;
    };
    let resolved: Vec<String> = target
        .set
        .locks
        .iter()
        .filter(|lock| lock.rsplit('/').next() == Some(lock_name))
        .cloned()
        .collect();
    let pins = read_files(
        workspace,
        name,
        &resolved,
        &mut acc.reads,
        dx_lockfiles::package_resolved::pins,
    )
    .concat();
    acc.found.merge(swiftpm::outdated(
        name,
        &pins,
        only,
        prereleases,
        swiftpm::DEFAULT_BASE,
        fetch,
    ));
}

fn collect_opam(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        only,
        name,
        prereleases,
        startup,
        ..
    } = *cx;
    let _unused14 = acc.registries.insert(name.to_owned(), Registry::Opam);
    let locks: Vec<String> = target
        .set
        .locks
        .iter()
        .filter(|lock| lock.ends_with(LOCKED_SUFFIX))
        .cloned()
        .collect();
    let pins: Vec<(String, String)> = read_files(
        workspace,
        name,
        &locks,
        &mut acc.reads,
        dx_lockfiles::opam::pins,
    )
    .into_iter()
    .flatten()
    .map(|(package, pin)| (package, pin.version))
    .collect();
    if pins.is_empty() {
        return;
    }
    match opam_snapshot_dir(workspace, startup) {
        Ok(snapshot) => acc
            .found
            .merge(opam::outdated(name, &pins, only, prereleases, &snapshot)),
        Err(error) => acc.found.fail(name, "", &error),
    }
}

fn collect_julia(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        name,
        prereleases,
        fetch,
        ..
    } = *cx;
    let _unused15 = acc
        .registries
        .insert(name.to_owned(), Registry::JuliaGeneral);
    let manifests: Vec<String> = target
        .set
        .locks
        .iter()
        .filter(|lock| lock.ends_with(Ecosystem::Julia.lockfile()))
        .cloned()
        .collect();
    acc.found.merge(julia::outdated(
        name,
        &read_files(
            workspace,
            name,
            &target.set.manifests,
            &mut acc.reads,
            dx_lockfiles::julia::project,
        ),
        &read_files(
            workspace,
            name,
            &manifests,
            &mut acc.reads,
            dx_lockfiles::julia::packages,
        ),
        cx.scope(),
        prereleases,
        julia::DEFAULT_BASE,
        fetch,
    ));
}

fn collect_dub(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        only,
        name,
        prereleases,
        fetch,
        ..
    } = *cx;
    let _unused16 = acc.registries.insert(name.to_owned(), Registry::CodeDlang);
    let Some(lock_name) = hub_name(dependency_sets::dub_selections(), name, &mut acc.reads) else {
        return;
    };
    let locks: Vec<String> = target
        .set
        .locks
        .iter()
        .filter(|lock| lock.ends_with(lock_name))
        .cloned()
        .collect();
    let selections = read_files(
        workspace,
        name,
        &locks,
        &mut acc.reads,
        dx_lockfiles::dub::selections,
    );
    acc.found.merge(dub::outdated(
        name,
        &selections,
        only,
        prereleases,
        dub::DEFAULT_BASE,
        fetch,
    ));
}

fn collect_luarocks(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        only,
        name,
        prereleases,
        fetch,
        ..
    } = *cx;
    let _unused17 = acc
        .registries
        .insert(name.to_owned(), Registry::LuaRocksOrg);
    let Some(lock_name) = hub_name(dependency_sets::luarocks_lock(), name, &mut acc.reads) else {
        return;
    };
    let locks: Vec<String> = target
        .set
        .locks
        .iter()
        .filter(|lock| lock.ends_with(lock_name))
        .cloned()
        .collect();
    let pins = hub_pins(workspace, name, &locks, &mut acc.reads);
    acc.found.merge(luarocks::outdated(
        name,
        &pins,
        only,
        prereleases,
        luarocks::DEFAULT_BASE,
        fetch,
    ));
}

fn collect_pub_dev(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        name,
        prereleases,
        fetch,
        ..
    } = *cx;
    let _unused18 = acc.registries.insert(name.to_owned(), Registry::PubDev);
    let locks = read_files(
        workspace,
        name,
        &target.set.locks,
        &mut acc.reads,
        dx_lockfiles::pubspec_lock::packages,
    );
    acc.found.merge(pub_dev::outdated(
        name,
        &locks,
        cx.scope(),
        prereleases,
        pub_dev::DEFAULT_BASE,
        fetch,
    ));
}

fn collect_hex(acc: &mut Acc, cx: &Ctx<'_>) {
    let Ctx {
        workspace,
        target,
        name,
        prereleases,
        fetch,
        ..
    } = *cx;
    let _unused19 = acc.registries.insert(name.to_owned(), Registry::Hex);
    let locks: Vec<String> = dependency_sets::json_locks(&target.set).cloned().collect();
    let pins = hub_pins(workspace, name, &locks, &mut acc.reads);
    acc.found.merge(hex::outdated(
        name,
        &pins,
        cx.scope(),
        prereleases,
        hex::DEFAULT_BASE,
        fetch,
    ));
}

fn collect_locked(acc: &mut Acc, cx: &Ctx<'_>, source: Source, registry: Registry) {
    let Ctx {
        workspace,
        target,
        name,
        prereleases,
        fetch,
        ..
    } = *cx;
    let _unused20 = acc.registries.insert(name.to_owned(), registry);
    let locks: Vec<String> = dependency_sets::json_locks(&target.set).cloned().collect();
    let packages = read_files(
        workspace,
        name,
        &locks,
        &mut acc.reads,
        dx_lockfiles::hub::packages,
    )
    .concat();
    acc.found.merge(locked::outdated(
        source,
        name,
        &packages,
        cx.scope(),
        prereleases,
        fetch,
    ));
}

pub(super) fn builtin_registry(candidate: &Candidate) -> Option<Registry> {
    match candidate.set.as_str() {
        ACTIONS_SELECTOR | PINS_SELECTOR => Some(Registry::GitHub),
        CONTAINERS_SELECTOR => Some(Registry::Image),
        MODULES_SELECTOR if candidate.package == github::BAZELVERSION_PACKAGE => {
            Some(Registry::BazelReleases)
        }
        MODULES_SELECTOR => Some(Registry::Bcr),
        _ => None,
    }
}

pub(super) fn registry_for(
    registries: &BTreeMap<String, Registry>,
    candidate: &Candidate,
) -> Option<Registry> {
    builtin_registry(candidate).or_else(|| registries.get(&candidate.set).copied())
}

fn read_texts(
    workspace: &Path,
    set: &str,
    manifests: &[String],
    reads: &mut Findings,
) -> Vec<String> {
    let mut texts = Vec::new();
    for manifest in manifests {
        let read = workspace::resolve_in_workspace(workspace, manifest)
            .and_then(dx_conflict::read_to_string);
        match read {
            Ok(text) => texts.push(text),
            Err(error) => reads.fail(set, manifest, &unreadable(workspace, manifest, &error)),
        }
    }
    texts
}

fn hub_pins(
    workspace: &Path,
    set: &str,
    locks: &[String],
    reads: &mut Findings,
) -> Vec<(String, String)> {
    read_files(workspace, set, locks, reads, dx_lockfiles::hub::packages)
        .into_iter()
        .flatten()
        .map(|package| (package.name, package.version))
        .collect()
}

fn read_files<T, E: Into<ParseFault>>(
    workspace: &Path,
    set: &str,
    files: &[String],
    reads: &mut Findings,
    parse: fn(&str) -> Result<T, E>,
) -> Vec<T> {
    let mut parsed = Vec::new();
    for file in files {
        for text in read_texts(workspace, set, slice::from_ref(file), reads) {
            match parse(&text) {
                Ok(value) => parsed.push(value),
                Err(error) => {
                    let ParseFault { line, message } = error.into();
                    reads.fail(
                        set,
                        file,
                        &DxError::failure(format!("cannot read {file}: {message}"))
                            .with_location(Some(Location::new(file.as_str()).with_line(line))),
                    );
                }
            }
        }
    }
    parsed
}

fn unreadable(workspace: &Path, path: &str, error: &io::Error) -> DxError {
    read_fault(path, &read_reason(&workspace.join(path), error), error)
}

fn read_fault(path: &str, reason: &str, error: &io::Error) -> DxError {
    DxError::from_io(format!("cannot read {path}: {reason}"), error)
        .with_location(Some(Location::new(path)))
}

pub(crate) fn invalid_module(path: &str, error: &ModuleError) -> DxError {
    DxError::failure(error.to_string())
        .with_location(Some(Location::new(path).with_line(error.line())))
}

fn optional<T>(
    set: &str,
    path: &str,
    read: io::Result<T>,
    reads: &mut Findings,
    fault: impl Fn(&io::Error) -> DxError,
) -> Option<T> {
    match if_exists(read) {
        Ok(value) => value,
        Err(error) => {
            reads.fail(set, path, &fault(&error));
            None
        }
    }
}

fn root_module(workspace: &Path) -> Result<String, DxError> {
    dx_module_bazel::read_module(&workspace.join(MODULE_BAZEL)).map_err(|error| {
        DxError::infra(error.to_string())
            .with_location(Some(Location::within(workspace, error.path())))
    })
}

pub(crate) fn module_files(workspace: &Path) -> Result<Vec<ModuleFile>, DxError> {
    Ok(named_module_files(workspace)?
        .into_iter()
        .map(|(_, module)| module)
        .collect())
}

pub(crate) fn named_module_files(workspace: &Path) -> Result<Vec<(String, ModuleFile)>, DxError> {
    let text = root_module(workspace)?;
    included_module_files(workspace, &text)
        .map_err(|error| DxError::from(&DependencySetsError::from(error)))
}

fn run_builtins(
    builtins: &Builtins,
    workspace: &Path,
    prereleases: bool,
    fetch: &dyn Fetch,
    found: &mut Findings,
) {
    if let Some(ref only) = builtins.actions {
        let set = github::ACTIONS_SET;
        let listed = gha::list_workflows(workspace);
        let paths = optional(set, gha::WORKFLOW_DIR, listed, found, |error| {
            read_fault(gha::WORKFLOW_DIR, &list_reason(error), error)
        });
        let mut flows = Vec::new();
        for path in paths.unwrap_or_default() {
            let read = dx_conflict::read_to_string(workspace.join(&path));
            let fault = |error: &io::Error| unreadable(workspace, &path, error);
            if let Some(text) = optional(set, &path, read, found, fault) {
                flows.push((path, text));
            }
        }
        found.merge(github::actions(&flows, only, github::DEFAULT_BASE, fetch));
    }
    if let Some(ref only) = builtins.containers {
        let parsed = root_module(workspace).and_then(|text| {
            ModuleFile::parse(&text).map_err(|error| invalid_module(MODULE_BAZEL, &error))
        });
        match parsed {
            Ok(module) => found.merge(containers::outdated(&module, only, fetch)),
            Err(error) => found.fail(containers::SET, MODULE_BAZEL, &error),
        }
    }
    if let Some(ref only) = builtins.modules {
        match module_files(workspace) {
            Ok(files) => found.merge(bcr::outdated(
                &files,
                only,
                prereleases,
                bcr::DEFAULT_BASE,
                fetch,
            )),
            Err(error) => found.fail(bcr::SET, MODULE_BAZEL, &error),
        }
    }
    if let Some(ref only) = builtins.pins {
        let paths: Vec<String> = if only.is_empty() {
            let listed = pins::listed(workspace);
            for error in &listed.errors {
                let file = error.location().map_or(".", Location::file);
                found.fail(pins::SET, file, error);
            }
            listed.paths
        } else {
            only.clone()
        };
        for path in paths {
            let read = workspace::resolve_in_workspace(workspace, &path)
                .and_then(dx_conflict::read_to_string);
            match read {
                Ok(text) => found.merge(pins::outdated(
                    &path,
                    &text,
                    github::DEFAULT_BASE,
                    ruby::DEFAULT_BASE,
                    fetch,
                )),
                Err(error) => found.fail(pins::SET, &path, &unreadable(workspace, &path, &error)),
            }
        }
    }
    if builtins.bcr_newest {
        write_bcr_newest(workspace, fetch, found);
    }
    if builtins.bazelversion {
        let path = ".bazelversion";
        let read = fs::read_to_string(workspace.join(path));
        let fault = |error: &io::Error| unreadable(workspace, path, error);
        if let Some(text) = optional("bazel", path, read, found, fault) {
            found.merge(github::bazelversion(&text, github::DEFAULT_BASE, fetch));
        }
    }
}

fn write_bcr_newest(workspace: &Path, fetch: &dyn Fetch, found: &mut Findings) {
    let mut fail = |error: &DxError| found.fail("bcr", "newest", error);
    let text = match fs::read_to_string(workspace.join(MODULE_BAZEL)) {
        Ok(text) => text,
        Err(error) => return fail(&unreadable(workspace, MODULE_BAZEL, &error)),
    };
    let module = match ModuleFile::parse(&text) {
        Ok(module) => module,
        Err(error) => return fail(&invalid_module(MODULE_BAZEL, &error)),
    };
    match bcr::newest_snapshot(&module, bcr::DEFAULT_BASE, fetch) {
        Ok(snapshot) => {
            if let Err(error) =
                dx_atomic_fs::write_user_file(&workspace.join(BCR_NEWEST_FILE), snapshot.as_bytes())
            {
                fail(
                    &DxError::from_io(format!("cannot write {BCR_NEWEST_FILE}: {error}"), &error)
                        .with_location(Some(Location::new(BCR_NEWEST_FILE))),
                );
            }
        }
        Err(error) => fail(&DxError::failure(error.to_string())),
    }
}

fn command_for(candidate: &Candidate, ecosystem: Ecosystem) -> Option<String> {
    let Candidate {
        ref set,
        ref package,
        ref latest,
        ..
    } = *candidate;
    let selector = format!("{set}:{package}");
    let request = if UpdateSet::builtin_names().contains(&set.as_str()) {
        UpdateRequest::parse(&selector, latest)
    } else {
        let kind = configured_kind(ecosystem, true)?;
        UpdateRequest::parse_configured_set(kind, set, &[], None, &selector, latest)
    };
    (is_version(latest) && request.is_ok()).then(|| format!("dx update {selector} {latest}"))
}

fn ecosystem_of(ecosystems: &BTreeMap<String, Ecosystem>, candidate: &Candidate) -> Ecosystem {
    ecosystems
        .get(&candidate.set)
        .copied()
        .unwrap_or(Ecosystem::Bazel)
}

pub(crate) fn emit_unknown(
    out: &mut dyn Write,
    skipped: &[LookupError],
    json: bool,
) -> Result<(), i32> {
    for unknown in skipped {
        let scope = format!("{}:{}", unknown.set, unknown.package);
        if json {
            emit_built(
                out,
                notice_event(&NoticeEvent {
                    scope: Some(vec![scope]),
                    ..NoticeEvent::warning(
                        NoticeCode::UpdateOutdatedUnknown,
                        format!("{}: {}", unknown.package, unknown.reason),
                    )
                }),
            )?;
        } else {
            check_stdout_write(writeln!(out, "{scope}: unknown ({})", unknown.reason))?;
        }
    }
    Ok(())
}

fn emit_json(
    out: &mut dyn Write,
    found: &Findings,
    unsupported: &[String],
    ecosystems: &BTreeMap<String, Ecosystem>,
    compared: &Compared,
    exit: i32,
) -> Result<(), i32> {
    for candidate in &found.candidates {
        let scope = format!("{}:{}", candidate.set, candidate.package);
        let published = candidate
            .published
            .as_ref()
            .map(|time| format!(", published {time}"))
            .unwrap_or_default();
        emit_built(
            out,
            notice_event(&NoticeEvent {
                related_command: command_for(candidate, ecosystem_of(ecosystems, candidate)),
                scope: Some(vec![scope]),
                ..NoticeEvent::info(
                    NoticeCode::UpdateOutdated,
                    format!(
                        "{} is at {}, newest is {}{published}",
                        candidate.package, candidate.current, candidate.latest
                    ),
                )
            }),
        )?;
    }
    for set in unsupported {
        emit_built(out, unsupported_notice(set))?;
    }
    emit_unknown(out, &found.unknown, true)?;
    for over in &found.overridden {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![format!("{}:{}", over.set, over.package)]),
                ..NoticeEvent::warning(
                    NoticeCode::UpdateOutdatedOverridden,
                    overridden_message(over),
                )
            }),
        )?;
    }
    for error in &found.errors {
        emit_built(
            out,
            located_event(
                ErrorCode::UpdateOutdatedLookupFailed,
                &format!("{}:{}: {}", error.set, error.package, error.reason),
                error.location.as_ref(),
            ),
        )?;
    }
    if let Some(ref error) = compared.unread {
        emit_built(
            out,
            located_event(ErrorCode::UpdateFailed, error.message(), error.location()),
        )?;
    }
    update_unused::emit_json(out, &compared.unused)?;
    update_unused::emit_missing_json(out, &compared.missing)?;
    emit_built(
        out,
        Ok(command_finished(
            exit,
            &FinishedCounts {
                results_complete: Some(exit == 0),
                ..FinishedCounts::default()
            },
        )),
    )
}
fn overridden_message(over: &Overridden) -> String {
    format!(
        "{} asks for {}, but the lock resolved {}",
        over.package, over.requested, over.resolved
    )
}

fn unsupported_notice(set: &str) -> Result<serde_json::Value, dx_output::OutputError> {
    notice_event(&NoticeEvent {
        related_command: Some("dx update".to_owned()),
        scope: Some(vec![set.to_owned()]),
        ..NoticeEvent::warning(
            NoticeCode::UpdateOutdatedUnsupported,
            format!("--outdated does not cover {set} yet"),
        )
    })
}

fn emit_text(
    out: &mut dyn Write,
    found: &Findings,
    unsupported: &[String],
    ecosystems: &BTreeMap<String, Ecosystem>,
    compared: &Compared,
) -> Result<(), i32> {
    for candidate in &found.candidates {
        let published = candidate
            .published
            .as_ref()
            .map(|time| format!(" (published {time})"))
            .unwrap_or_default();
        check_stdout_write(writeln!(
            out,
            "{}:{} {} -> {}{published}: {}",
            candidate.set,
            candidate.package,
            candidate.current,
            candidate.latest,
            command_for(candidate, ecosystem_of(ecosystems, candidate))
                .unwrap_or_else(|| { outdated_hint(ecosystem_of(ecosystems, candidate)) })
        ))?;
    }
    for set in unsupported {
        check_stdout_write(writeln!(
            out,
            "{set}: --outdated does not cover this set yet"
        ))?;
    }
    emit_unknown(out, &found.unknown, false)?;
    for over in &found.overridden {
        check_stdout_write(writeln!(
            out,
            "{}:{}: overridden ({})",
            over.set,
            over.package,
            overridden_message(over)
        ))?;
    }
    if compared.unread.is_none()
        && found.candidates.is_empty()
        && found.errors.is_empty()
        && found.unknown.is_empty()
        && found.overridden.is_empty()
    {
        check_stdout_write(writeln!(out, "nothing is outdated"))?;
    }
    update_unused::emit_text(out, &compared.unused)?;
    update_unused::emit_missing_text(out, &compared.missing)
}

fn http_error(error: dx_http::Error) -> DxError {
    match error {
        dx_http::Error::Status { code, .. } => DxError::failure(format!("HTTP {code}")),
        dx_http::Error::Config(message) | dx_http::Error::Blocked(message) => {
            DxError::failure(message)
        }
        other @ (dx_http::Error::Transport { .. }
        | dx_http::Error::TooLarge { .. }
        | dx_http::Error::Tried(_)
        | dx_http::Error::Write { .. }) => DxError::infra(other.to_string()),
    }
}

fn outdated_hint(ecosystem: Ecosystem) -> String {
    format!(
        "edit the dependencies in {}, then run dx update",
        ecosystem.manifest_name()
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_env::{
        Content, ExitZero, GraphRules, HUBS, LAUNCH_ERRORS, NoBazel, TestEnv, UNUSABLE_MANIFESTS,
        dispatch,
    };
    use dx_audit::vuln::PackageSource;
    use dx_plan::args;
    use dx_process_core::lifecycle::Exit;
    use dx_testing::cli;
    use std::io::ErrorKind;
    use std::io::Read as _;
    use std::net::TcpListener;
    use std::sync::{Condvar, PoisonError};

    pub(crate) struct DirFetch(pub PathBuf);

    impl Fetch for DirFetch {
        fn digest(&self, url: &str) -> Result<String, DxError> {
            self.get(url).map(|text| text.trim().to_owned())
        }

        fn download_sha256(&self, url: &str) -> Result<String, DxError> {
            let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
            fs::read(self.0.join(rest))
                .map(|bytes| dx_digest::sha256_hex(&bytes))
                .map_err(|error| fixture_error(url, &error))
        }

        fn get(&self, url: &str) -> Result<String, DxError> {
            let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
            let path: &Path = &self.0.join(rest);
            fs::read_to_string(path).map_err(|error| fixture_error(url, &error))
        }
    }

    fn fixture_error(url: &str, error: &io::Error) -> DxError {
        if error.kind() == ErrorKind::NotFound {
            DxError::failure("HTTP 404")
        } else {
            DxError::from_io(format!("cannot read the registry fixture for {url}"), error)
        }
    }

    const NOT_FOUND: &str =
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

    fn serve_once(response: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", listener.local_addr().unwrap());
        let _unused20 = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            drop(stream.read(&mut buf));
            stream.write_all(response.as_bytes()).unwrap();
        });
        url
    }

    #[test]
    fn the_started_event_passes_the_event_validator() {
        let started = command_started("update", COMMAND_MODE).expect("valid started event");
        assert_eq!(started["mode"], "default");
    }

    fn plain_fetch() -> HttpFetch {
        HttpFetch(dx_http::Client::downloads_with(
            test_settings(),
            None,
            |_| None,
        ))
    }

    fn test_settings() -> dx_http::Settings {
        dx_http::Settings {
            attempts: 1,
            https_only: false,
            ..http_settings()
        }
    }

    #[test]
    fn a_lookup_goes_to_the_mirror_the_bazelrc_downloader_config_names() {
        let (mirror, log) = dx_testing::http::serve(|target| {
            (target == "/npm/left-pad").then(|| dx_testing::http::Reply {
                body: br#"{"dist-tags":{"latest":"1.3.0"}}"#.to_vec(),
                content_type: "application/json",
            })
        })
        .expect("mirror");
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        dx_test_scratch::write_file(
            dir.path(),
            "mirrors/downloader.cfg",
            &format!("rewrite registry\\.npmjs\\.org/(.*) {mirror}/npm/$1\n"),
        );
        dx_test_scratch::write_file(
            dir.path(),
            ".bazelrc",
            "common --downloader_config=mirrors/downloader.cfg\n",
        );
        let config = backend::downloader_config(dir.path(), &dx_process::BazelHead::default());
        let fetch = HttpFetch(dx_http::Client::downloads_with(
            test_settings(),
            config.as_deref(),
            |_| None,
        ));
        assert_eq!(
            npm::latest_stable("left-pad", npm::DEFAULT_BASE, &fetch),
            Ok("1.3.0".to_owned())
        );
        assert_eq!(dx_testing::http::requests(&log), ["/npm/left-pad"]);
    }

    #[test]
    fn http_fetch_reports_404_as_http_404() {
        let fetch = plain_fetch();
        assert_eq!(
            fetch.get(&serve_once(NOT_FOUND)),
            Err(DxError::failure("HTTP 404"))
        );
        assert_eq!(
            fetch.digest(&serve_once(NOT_FOUND)),
            Err(DxError::failure("HTTP 404"))
        );
    }

    #[test]
    fn http_fetch_reports_500_as_http_500() {
        let url = serve_once(
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(plain_fetch().get(&url), Err(DxError::failure("HTTP 500")));
    }

    #[test]
    fn http_fetch_unpacks_a_gzip_file() {
        let packed = dx_archive::gzip(b"Package: a\n").unwrap();
        let (base, _) = dx_testing::http::serve(move |target| {
            let body = match target {
                "/packed.gz" => packed.clone(),
                "/plain.gz" => b"Package: a\n".to_vec(),
                _ => return None,
            };
            Some(dx_testing::http::Reply {
                body,
                content_type: "application/x-gzip",
            })
        })
        .unwrap();
        let fetch = plain_fetch();
        assert_eq!(
            fetch.get_gzip(&format!("{base}/packed.gz")),
            Ok("Package: a\n".to_owned())
        );
        drop(
            fetch
                .get_gzip(&format!("{base}/plain.gz"))
                .expect_err("not a gzip file"),
        );
        assert_eq!(
            fetch.get_gzip(&format!("{base}/gone.gz")),
            Err(DxError::failure("HTTP 404"))
        );
    }

    #[test]
    fn http_fetch_digest_reads_header() {
        let url = serve_once(
            "HTTP/1.1 200 OK\r\nDocker-Content-Digest: sha256:abc\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(plain_fetch().digest(&url), Ok("sha256:abc".to_owned()));
    }

    #[derive(Default)]
    struct Overlap {
        changed: Condvar,
        flight: Mutex<(usize, usize)>,
    }

    impl Fetch for Overlap {
        fn get(&self, _url: &str) -> Result<String, DxError> {
            {
                let mut flight = self.flight.lock().unwrap_or_else(PoisonError::into_inner);
                flight.0 += 1;
                flight.1 = flight.1.max(flight.0);
            }
            self.changed.notify_all();
            let (mut settled, _) = self
                .changed
                .wait_timeout_while(
                    self.flight.lock().unwrap_or_else(PoisonError::into_inner),
                    dx_test_wait::time_left(),
                    |state| state.1 < 2,
                )
                .unwrap_or_else(PoisonError::into_inner);
            settled.0 -= 1;
            Err(DxError::failure("HTTP 404"))
        }
    }

    #[test]
    fn sets_are_looked_up_in_parallel_and_reported_in_order() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let manifest = Ecosystem::Npm.manifest_name();
        let resolved: Vec<_> = ["web", "api"]
            .into_iter()
            .map(|set| {
                let path = format!("{set}/{manifest}");
                dx_test_scratch::write_file(
                    dir.path(),
                    &path,
                    "{\"dependencies\": {\"left-pad\": \"1.0.0\"}}",
                );
                let lock = format!("{set}/{}", Ecosystem::Npm.lockfile());
                dx_test_scratch::write_file(
                    dir.path(),
                    &lock,
                    "lockfileVersion: '9.0'\n\npackages:\n\n  left-pad@1.0.0:\n    resolution: {integrity: sha512-x}\n",
                );
                dependency_sets::ResolvedTarget {
                    set: dependency_sets::ResolvedSet {
                        name: set.into(),
                        ecosystem: Ecosystem::Npm,
                        dir: set.into(),
                        manifests: vec![path],
                        locks: vec![lock],
                        repository: None,
                        unread: None,
                    },
                    request: Selection::Full,
                }
            })
            .collect();
        let fetch = Overlap::default();
        let collected = collect(
            dir.path(),
            &[],
            &resolved,
            &Builtins::default(),
            false,
            &fetch,
        );
        assert_eq!(fetch.flight.lock().unwrap().1, 2);
        let sets: Vec<&str> = collected
            .found
            .errors
            .iter()
            .map(|error| error.set.as_str())
            .collect();
        assert_eq!(sets, ["web", "api"]);
    }

    type ProjectFiles = Vec<(&'static str, &'static str)>;

    fn private_locks() -> Vec<(Ecosystem, &'static str, ProjectFiles)> {
        vec![
            (
                Ecosystem::Cargo,
                "https://own.example.com/index/",
                vec![
                    (
                        "Cargo.toml",
                        "[dependencies]\nopen = \"1\"\nhidden = \"1\"\n",
                    ),
                    (
                        "Cargo.lock",
                        "[[package]]\nname = \"open\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n[[package]]\nname = \"hidden\"\nversion = \"1.0.0\"\nsource = \"sparse+https://own.example.com/index/\"\n",
                    ),
                ],
            ),
            (
                Ecosystem::Composer,
                "https://own.example.com/downloads/",
                vec![
                    (
                        "composer.json",
                        r#"{"require": {"o/open": "^1", "o/hidden": "^1"}}"#,
                    ),
                    (
                        "composer.lock",
                        r#"{"packages": [{"name": "o/open", "version": "1.0.0", "notification-url": "https://packagist.org/downloads/"}, {"name": "o/hidden", "version": "1.0.0", "notification-url": "https://own.example.com/downloads/"}]}"#,
                    ),
                ],
            ),
            (
                Ecosystem::Hex,
                "https://own.example.com/tarballs/hidden-1.0.0.tar",
                vec![
                    ("mix.exs", ""),
                    (
                        "hex.lock.json",
                        r#"{"packages": [{"name": "open", "version": "1.0.0", "archives": [{"urls": ["https://repo.hex.pm/tarballs/open-1.0.0.tar"]}]}, {"name": "hidden", "version": "1.0.0", "archives": [{"urls": ["https://own.example.com/tarballs/hidden-1.0.0.tar"]}]}]}"#,
                    ),
                ],
            ),
            (
                Ecosystem::Julia,
                "https://own.example.com/registry.git",
                vec![
                    ("Project.toml", "[deps]\nopen = \"u1\"\nhidden = \"u2\"\n"),
                    (
                        "Manifest.toml",
                        "manifest_format = \"2.1\"\n[[deps.open]]\ngit-tree-sha1 = \"a\"\nregistries = \"General\"\nuuid = \"u1\"\nversion = \"1.0.0\"\n[[deps.hidden]]\ngit-tree-sha1 = \"b\"\nregistries = \"Own\"\nuuid = \"u2\"\nversion = \"1.0.0\"\n[registries.General]\nurl = \"https://github.com/JuliaRegistries/General.git\"\n[registries.Own]\nurl = \"https://own.example.com/registry.git\"\n",
                    ),
                ],
            ),
            (
                Ecosystem::Maven,
                "https://own.example.com/maven/",
                vec![
                    (
                        "libs.toml",
                        "[libraries]\na = \"g:open:1.0\"\nb = \"g:hidden:1.0\"\n",
                    ),
                    (
                        "maven_install.json",
                        r#"{"artifacts": {"g:open": {"version": "1.0"}, "g:hidden": {"version": "1.0"}}, "repositories": {"https://repo1.maven.org/maven2/": ["g:open"], "https://own.example.com/maven/": ["g:open", "g:hidden"]}}"#,
                    ),
                ],
            ),
            (
                Ecosystem::Npm,
                "https://own.example.com/npm/",
                vec![
                    (
                        "package.json",
                        r#"{"dependencies": {"open": "1.0.0", "@own/hidden": "1.0.0"}}"#,
                    ),
                    (".npmrc", "@own:registry=https://own.example.com/npm/\n"),
                    (
                        "pnpm-lock.yaml",
                        "lockfileVersion: '9.0'\n\npackages:\n\n  '@own/hidden@1.0.0':\n    resolution: {integrity: sha512-x}\n\n  open@1.0.0:\n    resolution: {integrity: sha512-y}\n",
                    ),
                ],
            ),
            (
                Ecosystem::Nuget,
                "https://own.example.com/v3-flatcontainer/hidden/1.0.0/hidden.1.0.0.nupkg",
                vec![
                    (
                        "Directory.Packages.props",
                        "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"Open\" Version=\"1.0.0\" />\n    <PackageVersion Include=\"Hidden\" Version=\"1.0.0\" />\n  </ItemGroup>\n</Project>\n",
                    ),
                    (
                        "nuget.lock.json",
                        r#"{"packages": [{"name": "Open", "version": "1.0.0", "archives": [{"urls": ["https://api.nuget.org/v3-flatcontainer/open/1.0.0/open.1.0.0.nupkg"]}]}, {"name": "Hidden", "version": "1.0.0", "archives": [{"urls": ["https://own.example.com/v3-flatcontainer/hidden/1.0.0/hidden.1.0.0.nupkg"]}]}]}"#,
                    ),
                ],
            ),
            (
                Ecosystem::Pub,
                "https://own.example.com",
                vec![
                    ("pubspec.yaml", ""),
                    (
                        "pubspec.lock",
                        "packages:\n  open:\n    dependency: \"direct main\"\n    description:\n      name: open\n      url: \"https://pub.dev\"\n    source: hosted\n    version: \"1.0.0\"\n  hidden:\n    dependency: \"direct main\"\n    description:\n      name: hidden\n      url: \"https://own.example.com\"\n    source: hosted\n    version: \"1.0.0\"\n",
                    ),
                ],
            ),
            (
                Ecosystem::Ruby,
                "https://own.example.com/",
                vec![
                    (
                        "Gemfile",
                        "gem \"open\", \"1.0.0\"\ngem \"hidden\", \"1.0.0\"\n",
                    ),
                    (
                        "Gemfile.lock",
                        "GEM\n  remote: https://rubygems.org/\n  specs:\n    open (1.0.0)\n\nGEM\n  remote: https://own.example.com/\n  remote: https://rubygems.org/\n  specs:\n    hidden (1.0.0)\n",
                    ),
                ],
            ),
            (
                Ecosystem::Uv,
                "https://own.example.com/simple",
                vec![
                    (
                        "pyproject.toml",
                        "[project]\nname = \"p\"\ndependencies = [\"open==1.0.0\", \"hidden==1.0.0\"]\n",
                    ),
                    (
                        "uv.lock",
                        "version = 1\n[[package]]\nname = \"open\"\nversion = \"1.0.0\"\nsource = { registry = \"https://pypi.org/simple\" }\n[[package]]\nname = \"hidden\"\nversion = \"1.0.0\"\nsource = { registry = \"https://own.example.com/simple\" }\n",
                    ),
                ],
            ),
        ]
    }

    fn looked_up(
        root: &Path,
        ecosystem: Ecosystem,
        files: &[(&str, &str)],
    ) -> (Vec<String>, Findings) {
        for &(path, text) in files {
            dx_test_scratch::write_file(root, path, text);
        }
        let named = |index: Option<&(&str, &str)>| vec![index.expect("file").0.to_owned()];
        let target = dependency_sets::ResolvedTarget {
            set: dependency_sets::ResolvedSet {
                name: "deps".into(),
                ecosystem,
                dir: ".".into(),
                manifests: named(files.first()),
                locks: named(files.last()),
                repository: None,
                unread: None,
            },
            request: Selection::Full,
        };
        let urls = Mutex::new(Vec::new());
        let fetch = |url: &str| -> Result<String, DxError> {
            urls.lock().expect("urls").push(url.to_ascii_lowercase());
            Err(DxError::failure("HTTP 503"))
        };
        let found = collect(root, &[], &[target], &Builtins::default(), false, &fetch).found;
        (urls.into_inner().expect("urls"), found)
    }

    #[test]
    fn a_private_package_name_is_never_sent_to_the_public_registry() {
        for (ecosystem, registry, files) in private_locks() {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let (urls, found) = looked_up(dir.path(), ecosystem, &files);
            assert_eq!(urls.len(), 1, "{ecosystem:?}: {urls:?}");
            assert!(urls[0].contains("open"), "{ecosystem:?}: {urls:?}");
            assert_eq!(found.errors.len(), 1, "{ecosystem:?}: {:?}", found.errors);
            let mut out = Vec::new();
            emit_unknown(&mut out, &found.unknown, false).expect("text");
            let text = String::from_utf8(out).expect("UTF-8");
            let source = PackageSource::PrivateRegistry(registry.to_owned());
            assert!(
                text.to_ascii_lowercase().contains(&format!(
                    "hidden: unknown (dx does not look up packages from {source})"
                )),
                "{ecosystem:?}: {text}"
            );
            assert_eq!(text.lines().count(), 1, "{ecosystem:?}: {text}");
        }
    }

    #[test]
    fn a_package_of_a_registry_mirror_is_looked_up() {
        for (ecosystem, _, files) in private_locks() {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            dx_test_scratch::write_file(
                dir.path(),
                "security.toml",
                "registry_mirrors = [\"https://own.example.com\"]\n",
            );
            let (urls, found) = looked_up(dir.path(), ecosystem, &files);
            assert_eq!(urls.len(), 2, "{ecosystem:?}: {urls:?}");
            assert_eq!(found.unknown, [], "{ecosystem:?}");
        }
    }

    #[test]
    fn an_npm_scope_with_a_public_and_a_private_registry_is_not_looked_up() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let files = [
            (
                "package.json",
                r#"{"dependencies": {"@own/hidden": "1.0.0"}}"#,
            ),
            (".npmrc", "@own:registry=https://registry.npmjs.org/\n"),
            (
                "pnpm-workspace.yaml",
                "registries:\n  '@own': https://own.example.com/npm/\n",
            ),
            (
                "pnpm-lock.yaml",
                "lockfileVersion: '9.0'\n\npackages:\n\n  '@own/hidden@1.0.0':\n    resolution: {integrity: sha512-x}\n",
            ),
        ];
        let (urls, found) = looked_up(dir.path(), Ecosystem::Npm, &files);
        assert_eq!(urls, Vec::<String>::new());
        assert_eq!(found.unknown.len(), 1, "{:?}", found.unknown);
    }

    #[test]
    fn a_maven_artifact_is_looked_up_by_its_group_and_name() {
        for (key, version) in [
            ("g:open:aar", "g:open:1.0"),
            ("g:open:aar", "g:open:aar:1.0"),
            ("g:open:jar:linux-x86_64", "g:open:jar:linux-x86_64:1.0"),
            ("g:open:pom", "g:open:pom:1.0"),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let catalog = format!("[libraries]\na = \"{version}\"\nb = \"g:hidden:1.0\"\n");
            let lock = format!(
                r#"{{"artifacts": {{"{key}": {{"version": "2.0"}}, "g:hidden:aar": {{"version": "1.0"}}}}, "repositories": {{"https://maven.google.com/": ["{key}"], "https://own.example.com/maven/": ["g:hidden:aar"]}}}}"#
            );
            let files = [
                ("libs.toml", catalog.as_str()),
                ("maven_install.json", lock.as_str()),
            ];
            let (urls, found) = looked_up(dir.path(), Ecosystem::Maven, &files);
            assert_eq!(
                urls,
                [format!("{}/g/open/maven-metadata.xml", maven::DEFAULT_BASE)],
                "{key}"
            );
            assert_eq!(found.overridden[0].resolved, "2.0", "{key}");
            let unknown: Vec<&str> = found
                .unknown
                .iter()
                .map(|entry| entry.package.as_str())
                .collect();
            assert_eq!(unknown, ["g:hidden"], "{key}");
        }
    }

    #[test]
    fn a_go_module_is_looked_up_only_when_the_project_uses_the_public_proxy() {
        let go_deps = "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n";
        let config = |env: &str| format!("{go_deps}go_deps.config({env})\n");
        let rc = |setting: &str| format!("common --repo_env={setting}\n");
        let public = "GOPROXY=https://proxy.golang.org|https://goproxy.io";
        let own = "GOPROXY=https://own.example.com/go";
        let mirror = "registry_mirrors = [\"https://own.example.com\"]\n";
        for (module, bazelrc, policy, looked, errors, unknown) in [
            (go_deps.to_owned(), String::new(), "", 1, 1, 0),
            (go_deps.to_owned(), rc(public), "", 1, 1, 0),
            (go_deps.to_owned(), rc(own), mirror, 0, 1, 0),
            (go_deps.to_owned(), rc(own), "", 0, 1, 0),
            (
                go_deps.to_owned(),
                rc(&format!("{own},https://proxy.golang.org")),
                "",
                0,
                1,
                0,
            ),
            (go_deps.to_owned(), rc("GOPROXY"), "", 0, 1, 0),
            (
                go_deps.to_owned(),
                rc("GOPRIVATE=other.example.com"),
                "",
                0,
                1,
                0,
            ),
            (
                go_deps.to_owned(),
                rc("GONOPROXY=corp.example.com"),
                "",
                0,
                1,
                0,
            ),
            (
                config("go_env = {\"GOPRIVATE\": \"corp.example.com\"}"),
                String::new(),
                "",
                0,
                1,
                0,
            ),
            (config("go_env = OWN"), String::new(), "", 0, 1, 0),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let files = [
                (
                    "go.mod",
                    "module example.com/app\n\nrequire corp.example.com/own v1.0.0\n",
                ),
                ("MODULE.bazel", module.as_str()),
                (".bazelrc", bazelrc.as_str()),
                ("security.toml", policy),
                (
                    "go.sum",
                    "corp.example.com/own v1.0.0 h1:a=\ncorp.example.com/own v1.0.0/go.mod h1:b=\n",
                ),
            ];
            let (urls, found) = looked_up(dir.path(), Ecosystem::Go, &files);
            let case = format!("{module}{bazelrc}{policy}: {found:?}");
            assert_eq!(urls.len(), looked, "{case}");
            assert_eq!(found.errors.len(), errors, "{case}");
            assert_eq!(found.unknown.len(), unknown, "{case}");
        }
    }

    #[test]
    fn a_package_of_an_unknown_registry_is_not_looked_up() {
        let manifest = ("Cargo.toml", "[dependencies]\nhidden = \"1\"\n");
        for (lock, errors, unknown) in [
            ("[[package]]\nname = \"p\"\nversion = \"0.1.0\"\n", 0, 1),
            ("[[package\n", 1, 0),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let files = [manifest, ("Cargo.lock", lock)];
            let (urls, found) = looked_up(dir.path(), Ecosystem::Cargo, &files);
            assert_eq!(urls, Vec::<String>::new());
            assert_eq!(found.errors.len(), errors, "{:?}", found.errors);
            assert_eq!(found.unknown.len(), unknown, "{:?}", found.unknown);
        }
    }

    #[test]
    fn the_opam_snapshot_comes_from_the_bazel_server_of_the_run() {
        let startup = ["--output_base=/ob".to_owned()];
        for (module, repo) in [
            ("", "@rules_dx//"),
            (
                "bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n",
                "@dx//",
            ),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-opam-");
            fs::write(dir.path().join("MODULE.bazel"), module).expect("module");
            let argv = opam_snapshot_argv(dir.path(), &startup).expect("argv");
            let verb = argv.iter().position(|arg| arg == "run").expect("verb");
            assert!(argv[..verb].contains(&startup[0]), "{argv:?}");
            assert!(argv[verb + 1].starts_with(repo), "{argv:?}");
            assert_eq!(argv.last().map(String::as_str), Some("snapshot-dir"));
        }
    }

    #[test]
    fn a_missing_manifest_is_a_lookup_error() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let gone = format!("gone/{}", Ecosystem::Npm.manifest_name());
        let target = dependency_sets::ResolvedTarget {
            set: dependency_sets::ResolvedSet {
                name: "web".into(),
                ecosystem: Ecosystem::Npm,
                dir: ".".into(),
                manifests: vec![gone.clone()],
                locks: Vec::new(),
                repository: None,
                unread: None,
            },
            request: Selection::Full,
        };
        let collected = collect(
            dir.path(),
            &[],
            &[target],
            &Builtins::default(),
            false,
            &DirFetch(dir.path().to_owned()),
        );
        assert!(
            collected.found.candidates.is_empty(),
            "{:?}",
            collected.found.candidates
        );
        assert_eq!(collected.found.errors.len(), 1);
        assert_eq!(collected.found.errors[0].set, "web");
        assert_eq!(collected.found.errors[0].package, gone);
    }

    #[test]
    fn a_conflicted_manifest_is_a_lookup_error() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let gemfile = Ecosystem::Ruby.manifest_name().to_owned();
        dx_testing::write(
            &dir.path().join(&gemfile),
            "gem \"rack\", \"3.0.0\"\n<<<<<<< HEAD\ngem \"rake\", \"13.0.6\"\n=======\ngem \"rake\", \"13.1.0\"\n>>>>>>> branch\n",
        );
        let target = dependency_sets::ResolvedTarget {
            set: dependency_sets::ResolvedSet {
                name: "gems".into(),
                ecosystem: Ecosystem::Ruby,
                dir: ".".into(),
                manifests: vec![gemfile.clone()],
                locks: Vec::new(),
                repository: None,
                unread: None,
            },
            request: Selection::Full,
        };
        let collected = collect(
            dir.path(),
            &[],
            &[target],
            &Builtins::default(),
            false,
            &DirFetch(dir.path().to_owned()),
        );
        let errors: Vec<_> = collected
            .found
            .errors
            .into_iter()
            .map(|error| (error.set, error.reason))
            .collect();
        assert_eq!(
            errors,
            [(
                "gems".to_owned(),
                format!(
                    "cannot read {gemfile}: merge conflict marker on line 2; resolve the conflict first"
                )
            )]
        );
    }

    #[test]
    fn a_set_dx_could_not_read_is_a_lookup_error_beside_the_others() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let unread = DependencySetsError::InvalidToml {
            detail: "line 1".to_owned(),
            line: Some(1),
            rel: "rs/Cargo.toml".to_owned(),
        };
        let target =
            |name: &str, ecosystem: Ecosystem, error: Option<_>| dependency_sets::ResolvedTarget {
                set: dependency_sets::ResolvedSet {
                    name: name.into(),
                    ecosystem,
                    dir: name.into(),
                    manifests: vec![format!("{name}/{}", ecosystem.manifest_name())],
                    locks: Vec::new(),
                    repository: None,
                    unread: error,
                },
                request: Selection::Full,
            };
        let collected = collect(
            dir.path(),
            &[],
            &[
                target("rs", Ecosystem::Cargo, Some(unread.clone())),
                target("web", Ecosystem::Npm, None),
            ],
            &Builtins::default(),
            false,
            &DirFetch(dir.path().to_owned()),
        );
        let errors: Vec<(&str, bool)> = collected
            .found
            .errors
            .iter()
            .map(|error| (error.set.as_str(), error.reason == unread.to_string()))
            .collect();
        assert_eq!(errors, [("rs", true), ("web", false)]);
        let mut out = Vec::new();
        emit_json(
            &mut out,
            &collected.found,
            &[],
            &BTreeMap::new(),
            &Compared::default(),
            1,
        )
        .expect("json");
        let places: Vec<_> = String::from_utf8(out)
            .expect("UTF-8")
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("event"))
            .filter(|event| event["event"] == "error")
            .map(|event| (event["path"].clone(), event["line"].clone()))
            .collect();
        assert_eq!(
            places,
            [
                ("rs/Cargo.toml".into(), 1i32.into()),
                ("web/package.json".into(), serde_json::Value::Null),
            ]
        );
    }

    #[test]
    fn registry_for_picks_builtins_before_the_set_map() {
        let cand = |set: &str, package: &str| Candidate {
            set: set.into(),
            package: package.into(),
            current: "1".into(),
            latest: "2".into(),
            published: None,
            prerelease: false,
            repo: None,
            tags: None,
        };
        let mut map = BTreeMap::new();
        let _unused21 = map.insert("web".to_owned(), Registry::Npm);
        assert_eq!(
            registry_for(&map, &cand("github-actions", "actions/checkout")),
            Some(Registry::GitHub)
        );
        assert_eq!(
            registry_for(&map, &cand("bazel", ".bazelversion")),
            Some(Registry::BazelReleases)
        );
        assert_eq!(
            registry_for(&map, &cand("bazel", "rules_go")),
            Some(Registry::Bcr)
        );
        assert_eq!(registry_for(&map, &cand("web", "vue")), Some(Registry::Npm));
        assert_eq!(registry_for(&map, &cand("other", "x")), None);
    }

    #[test]
    fn dir_fetch_maps_urls_to_mirrored_files() {
        let scratch = dx_test_scratch::tempdir("dx-outdated");
        let dir = scratch.path().to_path_buf();
        fs::create_dir_all(dir.join("index.crates.io/3/o")).expect("mkdir");
        fs::write(dir.join("index.crates.io/3/o/old"), "body").expect("write");
        let fetch = DirFetch(dir);
        assert_eq!(
            fetch.get("https://index.crates.io/3/o/old"),
            Ok("body".into())
        );
        assert_eq!(
            fetch.get("https://index.crates.io/3/o/none"),
            Err(DxError::failure("HTTP 404"))
        );
    }

    #[test]
    fn dir_fetch_maps_scoped_npm_urls() {
        let scratch = dx_test_scratch::tempdir("dx-outdated-npm");
        let dir = scratch.path().to_path_buf();
        fs::create_dir_all(dir.join("registry.npmjs.org/@scope")).expect("mkdir");
        fs::write(dir.join("registry.npmjs.org/@scope/pkg"), "{}").expect("write");
        let fetch = DirFetch(dir);
        assert_eq!(
            fetch.get("https://registry.npmjs.org/@scope/pkg"),
            Ok("{}".into())
        );
    }

    #[test]
    fn pins_selectors_narrow_to_listed_files() {
        let list = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        let (all, _) = split_builtin(&[]);
        assert!(all.full_sets().contains(&pins::SET.to_owned()));
        let (one, rest) = split_builtin(&list(&["pins:ruby/pins.json"]));
        assert_eq!(one.pins, Some(vec!["ruby/pins.json".to_owned()]));
        assert!(one.full_sets().is_empty() && rest.is_empty());
        assert_eq!(one.package_sets(), [pins::SET]);
        let (whole, _) = split_builtin(&list(&["pins:a/pins.json", "pins"]));
        assert_eq!(whole.full_sets(), [pins::SET]);
    }

    #[test]
    fn download_sha256_reads_the_file_a_dir_fetch_serves() {
        let scratch = dx_test_scratch::tempdir("dx-pins-dl");
        let dir = scratch.path().to_path_buf();
        fs::create_dir_all(dir.join("host/p")).unwrap();
        fs::write(dir.join("host/p/f.tgz"), b"abc").unwrap();
        let fetch = DirFetch(dir);
        assert_eq!(
            fetch.download_sha256("https://host/p/f.tgz").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _failure = fetch
            .download_sha256("https://host/p/none.tgz")
            .expect_err("expected an error");
    }

    struct Listed {
        manifest: &'static str,
        package: &'static str,
        versions: &'static [&'static str],
    }

    fn listed(ecosystem: Ecosystem) -> Option<Listed> {
        let (package, manifest, versions): (_, _, &[_]) = match ecosystem {
            Ecosystem::Uv => (
                "numpy",
                "[project]\ndependencies = [\"numpy>=OLD\"]\n",
                &["1.0.0", "2.0rc1"],
            ),
            Ecosystem::Npm => (
                "@scope/pkg",
                "{\n  \"dependencies\": {\n    \"@scope/pkg\": \"OLD\"\n  }\n}\n",
                &["1.0.0", "2.0.0"],
            ),
            Ecosystem::Bazel => (
                "rules_cc",
                "bazel_dep(name = \"rules_cc\", version = \"OLD\")\n",
                &["1.0.0", "1.18.0.bcr.1"],
            ),
            Ecosystem::Ruby => ("rails", "gem \"rails\", \"OLD\"\n", &["1.0.0", "7.2.1"]),
            Ecosystem::Cargo => (
                "serde",
                "[dependencies]\nserde = \"OLD\"\n",
                &["1.0.0", "2.0.0-rc.1"],
            ),
            Ecosystem::Maven => (
                "junit:junit",
                "[libraries]\njunit = \"junit:junit:OLD\"\n",
                &["1.0.0", "4.13.2"],
            ),
            Ecosystem::Nuget => (
                "Serilog",
                "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"Serilog\" Version=\"OLD\" />\n  </ItemGroup>\n</Project>\n",
                &["1.0.0", "4.0.0.1"],
            ),
            Ecosystem::Go => (
                "github.com/google/go-cmp",
                "module example.com/app\n\nrequire github.com/google/go-cmp vOLD\n",
                &["1.0.0", "1.7.0"],
            ),
            Ecosystem::Cpan => (
                "Try::Tiny",
                "requires 'Try::Tiny', '== OLD';\n",
                &["1.0.0", "v1.0.35", "1.1.2", "1.10"],
            ),
            Ecosystem::Pub => (
                "http",
                "name: app\ndependencies:\n  http: ^OLD\n",
                &["1.0.0", "1.2.0"],
            ),
            Ecosystem::Julia => (
                "JSON",
                "[deps]\nJSON = \"682c06a0\"\n\n[compat]\nJSON = \"=OLD\"\n",
                &["1.0.0", "1.2.0"],
            ),
            Ecosystem::Hex => (
                "jason",
                "defmodule App.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :app, version: \"0.1.0\", deps: deps()]\n  end\n\n  defp deps do\n    [\n      {:jason, \"~> OLD\"}\n    ]\n  end\nend\n",
                &["1.0.0", "1.4.4"],
            ),
            Ecosystem::Composer => (
                "psr/log",
                "{\n    \"require\": {\n        \"psr/log\": \"^OLD\"\n    }\n}\n",
                &["1.0.0", "3.0.2"],
            ),
            Ecosystem::Opam => (
                "fmt",
                "depends: [\n  \"fmt\" {>= \"OLD\"}\n]\n",
                &["1.0.0", "0.9.0+dune", "v0.17.0"],
            ),
            Ecosystem::SwiftPm => (
                "github.com/apple/swift-log",
                "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(\n    name: \"app\",\n    dependencies: [\n        .package(url: \"https://github.com/apple/swift-log.git\", from: \"OLD\"),\n    ]\n)\n",
                &["1.0.0", "1.6.1"],
            ),
            Ecosystem::Cabal => (
                "aeson",
                "name: app\nlibrary\n  build-depends:\n      aeson ==OLD\n",
                &["1.0.0", "2.2.3.0"],
            ),
            Ecosystem::PowerShell
            | Ecosystem::Dub
            | Ecosystem::Fpm
            | Ecosystem::Zig
            | Ecosystem::LuaRocks
            | Ecosystem::Ansible
            | Ecosystem::Bicep
            | Ecosystem::Apt
            | Ecosystem::Deno
            | Ecosystem::Terraform => return None,
        };
        Some(Listed {
            manifest,
            package,
            versions,
        })
    }

    fn printed_command(
        (set, ecosystem): (&str, Ecosystem),
        package: &str,
        latest: &str,
    ) -> Option<String> {
        let candidate = Candidate {
            set: set.into(),
            package: package.into(),
            current: "1".into(),
            latest: latest.into(),
            published: None,
            prerelease: false,
            repo: None,
            tags: None,
        };
        command_for(&candidate, ecosystem)
    }

    fn edit_words(command: Option<String>, listing: &str) -> [String; 2] {
        let command = command.expect(listing);
        let words: Vec<&str> = command.split(' ').skip(1).collect();
        let parsed = args::parse(&cli::strings(&words)).expect(&command);
        assert!(parsed.edits_version(), "{command}");
        parsed.targets.try_into().expect("selector and version")
    }

    #[test]
    fn every_printed_command_edits_its_manifest() {
        let mut failures = Vec::new();
        for ecosystem in Ecosystem::ALL {
            let set = ("deps", ecosystem);
            let Some(Listed {
                manifest,
                package,
                versions,
            }) = listed(ecosystem)
            else {
                failures.extend(printed_command(set, "demo", "1.0.0"));
                continue;
            };
            let kind =
                configured_kind(ecosystem, true).unwrap_or_else(|| panic!("{}", ecosystem.name()));
            let before = manifest.replace("OLD", "0.1.0");
            for version in versions {
                let words = edit_words(printed_command(set, package, version), package);
                let edited = UpdateRequest::parse_configured_as(
                    kind,
                    "deps",
                    ecosystem.manifest_name(),
                    &words[0],
                    &words[1],
                )
                .and_then(|request| request.plan_edit(&before));
                if edited.as_ref() != Ok(&manifest.replace("OLD", version)) {
                    failures.push(format!("{words:?}: {edited:?}"));
                }
            }
        }
        assert_eq!(failures, Vec::<String>::new());
    }

    #[test]
    fn every_printed_builtin_command_is_an_edit_dx_accepts() {
        let digest = format!("sha256:{}", "2".repeat(64));
        let mut names = Vec::new();
        for (set, package, latest) in [
            ("bazel", "rules_cc", "1.18.0.bcr.1"),
            ("bazel", ".bazelversion", "9.0.1"),
            ("containers", "base", &*digest),
            ("github-actions", "actions/checkout", "v5"),
            (
                "pins",
                "core/quality/artifacts/pins.json#ruff",
                "20261221T191031Z",
            ),
        ] {
            let command = printed_command((set, Ecosystem::Bazel), package, latest);
            let [selector, version] = edit_words(command, package);
            let _request = UpdateRequest::parse(&selector, &version).expect(&selector);
            names.push(set);
        }
        names.dedup();
        let mut builtins = UpdateSet::builtin_names();
        builtins.sort_unstable();
        assert_eq!(names, builtins);
    }

    #[test]
    fn a_version_the_edit_refuses_prints_no_command() {
        for (set, ecosystem, package, latest) in [
            ("containers", Ecosystem::Bazel, "base", "sha512:22"),
            (
                "jvm",
                Ecosystem::Maven,
                "org.netbeans.api:org-openide-util",
                "RELEASE230",
            ),
            ("gems", Ecosystem::Ruby, "rails", "8.0.0.rc1"),
            ("ocaml", Ecosystem::Opam, "base-threads", "base"),
        ] {
            assert_eq!(printed_command((set, ecosystem), package, latest), None);
        }
    }

    #[test]
    fn the_printed_container_command_applies_the_new_digest() {
        let [old, new] = ["1", "2"].map(|digit| format!("sha256:{}", digit.repeat(64)));
        let env = TestEnv::new("containers-apply");
        let module = format!(
            "oci.pull(name = \"base\", image = \"gcr.io/distroless/base\", digest = \"{old}\")\n"
        );
        dx_test_scratch::write_file(&env.workspace, MODULE_BAZEL, &module);
        dx_test_scratch::write_file(
            &env.temp,
            "gcr.io/v2/distroless/base/manifests/latest",
            &new,
        );
        let runner = TestEnv::runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let listing =
            args::parse(&cli::strings(&["update", "--outdated", "containers"])).expect("listing");
        let _exit = run(
            &listing,
            env.env(&runner, &mut out, &mut err),
            &DirFetch(env.temp.clone()),
        );
        let listed = String::from_utf8(out).expect("utf8");
        let (_, command) = listed.trim_end().split_once(": dx ").expect(&listed);
        let words: Vec<&str> = command.split(' ').chain(["--apply"]).collect();
        let apply = args::parse(&cli::strings(&words)).expect(command);
        let (mut applied, mut failed) = (Vec::new(), Vec::new());
        let exit = dispatch(&apply, env.env(&runner, &mut applied, &mut failed));
        assert_eq!(exit, 0i32, "{}", String::from_utf8_lossy(&failed));
        assert_eq!(
            fs::read_to_string(env.workspace.join(MODULE_BAZEL)).expect("module"),
            module.replace(&old, &new)
        );
    }

    #[test]
    fn text_output_lists_candidates_or_says_nothing() {
        let mut out = Vec::new();
        emit_text(
            &mut out,
            &Findings::default(),
            &[],
            &BTreeMap::new(),
            &Compared::default(),
        )
        .expect("text");
        assert_eq!(String::from_utf8_lossy(&out), "nothing is outdated\n");
        let found = Findings {
            candidates: vec![Candidate {
                set: "cargo".into(),
                package: "serde".into(),
                current: "1".into(),
                latest: "2.0.0".into(),
                published: Some("2026-01-01T00:00:00Z".into()),
                prerelease: false,
                repo: None,
                tags: None,
            }],
            ..Findings::default()
        };
        let mut out_inner = Vec::new();
        emit_text(
            &mut out_inner,
            &found,
            &["gradle".into()],
            &BTreeMap::new(),
            &Compared::default(),
        )
        .expect("text");
        let text = String::from_utf8_lossy(&out_inner);
        assert!(text.contains(
            "cargo:serde 1 -> 2.0.0 (published 2026-01-01T00:00:00Z): dx update cargo:serde 2.0.0"
        ));
        assert!(text.contains("gradle: --outdated does not cover"));
    }

    #[test]
    fn builtin_selectors_split_from_sets() {
        let list = |items: &[&str]| {
            items
                .iter()
                .map(|item| (*item).to_owned())
                .collect::<Vec<_>>()
        };
        let (all, rest) = split_builtin(&[]);
        assert!(all.actions.is_some() && all.bazelversion && rest.is_empty());
        let (one, rest_inner) = split_builtin(&list(&["github-actions:o/r", "dx_crates"]));
        assert_eq!(one.actions, Some(list(&["o/r"])));
        assert!(!one.bazelversion);
        assert_eq!(rest_inner, list(&["dx_crates"]));
        let (bazel, rest_next) = split_builtin(&list(&["bazel:.bazelversion", "github-actions"]));
        assert!(bazel.bazelversion && rest_next.is_empty());
        assert_eq!(bazel.actions, Some(Vec::new()));
    }

    #[test]
    fn old_bazel_modules_are_listed_without_a_selector() {
        let scratch = dx_test_scratch::tempdir("dx-modules");
        let root = scratch.path().to_path_buf();
        let metadata = root.join("mirror/bcr.bazel.build/modules/rules_cc");
        fs::create_dir_all(&metadata).expect("mirror");
        fs::write(metadata.join("metadata.json"), r#"{"versions": ["0.2.0"]}"#).expect("metadata");
        fs::write(
            root.join("MODULE.bazel"),
            "bazel_dep(name = \"rules_cc\", version = \"0.1.0\")\n",
        )
        .expect("module");
        let fetch = DirFetch(root.join("mirror"));
        for words in ["", "bazel", "bazel:rules_cc"] {
            let targets: Vec<String> = words.split_whitespace().map(str::to_owned).collect();
            let (builtins, rest) = split_builtin(&targets);
            let found = collect(&root, &[], &[], &builtins, false, &fetch).found;
            assert_eq!(found.candidates.len(), 1, "{words:?}: {found:?}");
            assert_eq!(found.candidates[0].latest, "0.2.0");
            assert!(rest.is_empty() && found.errors.is_empty(), "{found:?}");
        }
    }

    #[test]
    fn containers_builtin_reports_a_moved_latest_digest() {
        let old = format!("sha256:{}", "1".repeat(64));
        let new = format!("sha256:{}", "2".repeat(64));
        let scratch = dx_test_scratch::tempdir("dx-containers");
        let root = scratch.path().to_path_buf();
        let manifest = root.join("mirror/gcr.io/v2/distroless/static-debian12/manifests");
        fs::create_dir_all(&manifest).expect("mirror");
        fs::write(manifest.join("latest"), format!("{new}\n")).expect("digest");
        let module = format!(
            "# caf\u{e9}\noci.pull(name = \"distroless_static\", image = \"gcr.io/distroless/static-debian12\", digest = \"{old}\")\n"
        );
        let latin1: Vec<u8> = module
            .chars()
            .map(|ch| u8::try_from(u32::from(ch)).expect("latin-1"))
            .collect();
        fs::write(root.join("MODULE.bazel"), latin1).expect("module");
        let (builtins, rest) = split_builtin(&["containers".to_owned()]);
        assert!(builtins.full_sets() == [containers::SET] && rest.is_empty());
        let fetch = DirFetch(root.join("mirror"));
        let collected = collect(&root, &[], &[], &builtins, false, &fetch);
        let candidate = &collected.found.candidates[0];
        assert_eq!(candidate.set, "containers");
        assert_eq!(candidate.package, "distroless_static");
        assert_eq!((&candidate.current, &candidate.latest), (&old, &new));
        assert!(
            collected.found.errors.is_empty(),
            "{:?}",
            collected.found.errors
        );
    }

    #[test]
    fn a_builtin_file_it_cannot_read_is_a_lookup_error_and_an_absent_one_is_not() {
        let selectors = [
            "github-actions",
            "bazel:.bazelversion",
            "containers",
            "pins",
        ]
        .map(str::to_owned);
        let workflow = ".github/workflows/ci.yml";
        let cases = [
            (None, None),
            (Some(workflow), Some(("github-actions", workflow))),
            (Some(".bazelversion"), Some(("bazel", ".bazelversion"))),
            (Some("php/lang.json"), Some((pins::SET, "php/lang.json"))),
        ];
        for (broken, want) in cases {
            let scratch = dx_test_scratch::tempdir("dx-builtin-unreadable-");
            let root = scratch.path();
            if let Some(path) = broken {
                dx_test_scratch::write(root, path, "").expect("parents");
                fs::write(root.join(path), b"\xff\n").expect("bytes");
            }
            let (builtins, _) = split_builtin(&selectors);
            let mirror = DirFetch(root.join("mirror"));
            let found = collect(root, &[], &[], &builtins, false, &mirror).found;
            let errors: Vec<(&str, &str)> = found
                .errors
                .iter()
                .map(|error| (error.set.as_str(), error.package.as_str()))
                .collect();
            assert_eq!(errors, want.into_iter().collect::<Vec<_>>(), "{broken:?}");
            assert!(
                found
                    .errors
                    .iter()
                    .all(|error| error.reason.starts_with("cannot read ")),
                "{:?}",
                found.errors
            );
        }
    }

    fn pins_errors_and_skips(root: &Path) -> (Vec<String>, Vec<String>) {
        let (builtins, _) = split_builtin(&[pins::SET.to_owned()]);
        let mirror = DirFetch(root.join("mirror"));
        let found = collect(root, &[], &[], &builtins, false, &mirror).found;
        let errors = found.errors.into_iter().map(|error| error.package);
        let skips = found.unknown.into_iter().map(|skip| skip.package);
        (errors.collect(), skips.collect())
    }

    fn write_ruby_pins(root: &Path) {
        let pins = r#"{"archives": {"lib": {"urls": []}}}"#;
        dx_test_scratch::write_file(root, "ruby/pins.json", pins);
        dx_test_scratch::write_file(root, "ruby/lang.json", r#"{"pins": ["pins.json"]}"#);
    }

    #[test]
    fn a_bad_lang_json_is_reported_and_the_pins_of_the_others_are_still_looked_up() {
        let scratch = dx_test_scratch::tempdir("dx-pins-one-bad-");
        let root = scratch.path();
        write_ruby_pins(root);
        dx_test_scratch::write_file(root, "php/lang.json", "{");
        dx_test_scratch::write_file(root, "perl/lang.json/child", "");
        assert_eq!(
            pins_errors_and_skips(root),
            (
                vec!["perl/lang.json".to_owned(), "php/lang.json".to_owned()],
                vec!["ruby/pins.json#lib".to_owned()]
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_it_cannot_enter_does_not_fail_the_pins_lookup() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        dx_test_scratch::obey_permissions();
        let scratch = dx_test_scratch::tempdir("dx-pins-shut-");
        let root = scratch.path();
        write_ruby_pins(root);
        symlink("loop", root.join("loop")).expect("loop");
        let shut = root.join("shut");
        fs::create_dir_all(&shut).expect("folder");
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).expect("deny");
        let seen = pins_errors_and_skips(root);
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o700)).expect("allow");
        assert_eq!(seen, (vec![], vec!["ruby/pins.json#lib".to_owned()]));
    }

    #[test]
    fn a_module_file_it_cannot_read_is_a_lookup_error_of_each_set_that_needs_it() {
        let scratch = dx_test_scratch::tempdir("dx-builtin-module-");
        let root = scratch.path();
        fs::create_dir_all(root.join("MODULE.bazel")).expect("folder");
        let (builtins, _) = split_builtin(&["bazel".to_owned(), "containers".to_owned()]);
        let mirror = DirFetch(root.join("mirror"));
        let found = collect(root, &[], &[], &builtins, false, &mirror).found;
        let errors: Vec<(&str, &str, bool)> = found
            .errors
            .iter()
            .map(|error| {
                let read = error.reason.starts_with("cannot read ");
                (error.set.as_str(), error.package.as_str(), read)
            })
            .collect();
        assert_eq!(
            errors,
            [
                (containers::SET, "MODULE.bazel", true),
                (bcr::SET, "MODULE.bazel", true),
            ],
            "{:?}",
            found.errors
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_workflow_folder_it_cannot_list_is_a_lookup_error() {
        let scratch = dx_test_scratch::tempdir("dx-builtin-unlisted-");
        let root = scratch.path();
        fs::create_dir_all(root.join(".github")).expect("folder");
        std::os::unix::fs::symlink("workflows", root.join(".github/workflows")).expect("loop");
        let (builtins, _) = split_builtin(&["github-actions".to_owned()]);
        let mirror = DirFetch(root.join("mirror"));
        let found = collect(root, &[], &[], &builtins, false, &mirror).found;
        assert_eq!(found.errors.len(), 1, "{:?}", found.errors);
        assert_eq!(found.errors[0].package, ".github/workflows");
    }

    #[test]
    fn bcr_newest_selector_writes_the_snapshot() {
        let scratch = dx_test_scratch::tempdir("dx-bcr-newest");
        let root = scratch.path().to_path_buf();
        let metadata = root.join("mirror/bcr.bazel.build/modules/rules_cc");
        fs::create_dir_all(&metadata).expect("mirror");
        fs::create_dir_all(root.join("core/modules")).expect("out dir");
        fs::write(
            metadata.join("metadata.json"),
            r#"{"versions": ["0.1.0", "0.2.0", "0.3.0-rc1"], "yanked_versions": {}}"#,
        )
        .expect("metadata");
        fs::write(
            root.join("MODULE.bazel"),
            "bazel_dep(name = \"rules_cc\", version = \"0.1.0\")\n",
        )
        .expect("module");
        let (builtins, rest) = split_builtin(&["bcr:newest".to_owned()]);
        assert!(builtins.bcr_newest && rest.is_empty());
        let collected = collect(
            &root,
            &[],
            &[],
            &builtins,
            false,
            &DirFetch(root.join("mirror")),
        );
        let written = fs::read_to_string(root.join(BCR_NEWEST_FILE));
        assert!(
            collected.found.errors.is_empty(),
            "{:?}",
            collected.found.errors
        );
        assert_eq!(
            written.expect("snapshot"),
            "{\n  \"rules_cc\": \"0.2.0\"\n}\n"
        );
        assert!(!split_builtin(&[]).0.bcr_newest);
    }

    #[test]
    fn dir_fetch_maps_github_release_urls() {
        let scratch = dx_test_scratch::tempdir("dx-outdated-gh");
        let dir = scratch.path().to_path_buf();
        fs::create_dir_all(dir.join("api.github.com/repos/o/r/releases")).expect("mkdir");
        fs::write(dir.join("api.github.com/repos/o/r/releases/latest"), "{}").expect("write");
        let fetch = DirFetch(dir);
        assert_eq!(
            fetch.get("https://api.github.com/repos/o/r/releases/latest"),
            Ok("{}".into())
        );
    }

    #[test]
    fn text_output_shows_unknown_pins() {
        let found = Findings {
            unknown: vec![LookupError {
                location: None,
                set: "github-actions".into(),
                package: "o/r".into(),
                reason: "no GitHub release".into(),
            }],
            ..Findings::default()
        };
        let mut out = Vec::new();
        emit_text(
            &mut out,
            &found,
            &[],
            &BTreeMap::new(),
            &Compared::default(),
        )
        .expect("text");
        assert_eq!(
            String::from_utf8_lossy(&out),
            "github-actions:o/r: unknown (no GitHub release)\n"
        );
    }

    #[test]
    fn an_overridden_version_warns_in_text_and_json() {
        let found = Findings {
            overridden: vec![Overridden {
                set: "maven".into(),
                package: "com.google.guava:guava".into(),
                requested: "33.4.0-jre".into(),
                resolved: "33.6.0-android".into(),
            }],
            ..Findings::default()
        };
        let mut out = Vec::new();
        emit_text(
            &mut out,
            &found,
            &[],
            &BTreeMap::new(),
            &Compared::default(),
        )
        .expect("text");
        assert_eq!(
            String::from_utf8_lossy(&out),
            "maven:com.google.guava:guava: overridden (com.google.guava:guava asks for 33.4.0-jre, but the lock resolved 33.6.0-android)\n"
        );
        let mut out_next = Vec::new();
        emit_json(
            &mut out_next,
            &found,
            &[],
            &BTreeMap::new(),
            &Compared::default(),
            0,
        )
        .expect("json");
        let json = String::from_utf8_lossy(&out_next);
        assert!(
            json.contains(NoticeCode::UpdateOutdatedOverridden.name()),
            "{json}"
        );
        assert!(json.contains("\"maven:com.google.guava:guava\""), "{json}");
    }

    fn outdated_json(test: &TestEnv) -> (i32, String) {
        let invocation =
            args::parse(&cli::strings(&["update", "--outdated", "--output=json"])).expect("parse");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(
            &invocation,
            test.env(&ExitZero, &mut out, &mut err),
            &DirFetch(test.temp.clone()),
        );
        (code, String::from_utf8_lossy(&out).into_owned())
    }

    #[test]
    fn a_scope_looks_up_only_the_sets_its_targets_use() {
        let test = TestEnv::new("outdated-scope");
        test.cargo_set(
            &Content::Bytes(
                b"[package]\nname = \"x\"\nversion = \"0.1.0\"\n[dependencies]\nserde = \"1\"\n",
            ),
            "[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
        );
        dx_test_scratch::write_file(
            &test.temp,
            "index.crates.io/se/rd/serde",
            "{\"name\":\"serde\",\"vers\":\"1.0.0\",\"yanked\":false}\n{\"name\":\"serde\",\"vers\":\"2.0.0\",\"yanked\":false}\n",
        );
        let graph = GraphRules {
            rules: &[("//app:app", &["@dx_crates//:serde"]), ("//docs:site", &[])],
        };
        for (scope, is_used) in [("//app:app", true), ("//docs:site", false)] {
            let invocation =
                args::parse(&cli::strings(&["update", "--outdated", scope])).expect("parse");
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let env = Env {
                query_runner: &graph,
                ..test.env(&ExitZero, &mut out, &mut err)
            };
            let _code = run(&invocation, env, &DirFetch(test.temp.clone()));
            let stdout = String::from_utf8_lossy(&out);
            let context = format!("{scope}: {stdout}{}", String::from_utf8_lossy(&err));
            assert_eq!(stdout.contains("dx_crates:serde"), is_used, "{context}");
            assert_eq!(
                stdout.contains("use no lock file of a dependency set: //docs:site"),
                !is_used,
                "{context}"
            );
        }
    }

    #[test]
    fn outdated_reports_what_it_found_when_the_graph_cannot_be_read() {
        let test = TestEnv::new("outdated-graph");
        test.cargo_set(
            &Content::Bytes(
                b"[package]\nname = \"x\"\nversion = \"0.1.0\"\n[dependencies]\nserde = \"1\"\ngone = \"1\"\n",
            ),
            &["gone", "serde"]
                .map(|name| {
                    format!(
                        "[[package]]\nname = \"{name}\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n"
                    )
                })
                .concat(),
        );
        dx_test_scratch::write_file(
            &test.temp,
            "index.crates.io/se/rd/serde",
            "{\"name\":\"serde\",\"vers\":\"1.0.0\",\"yanked\":false}\n{\"name\":\"serde\",\"vers\":\"2.0.0\",\"yanked\":false}\n",
        );
        for output in ["json", "text"] {
            let invocation = args::parse(&cli::strings(&[
                "update",
                "--outdated",
                &format!("--output={output}"),
            ]))
            .expect("parse");
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let env = Env {
                query_runner: &NoBazel,
                ..test.env(&ExitZero, &mut out, &mut err)
            };
            let code = run(&invocation, env, &DirFetch(test.temp.clone()));
            let stdout = String::from_utf8_lossy(&out);
            let stderr = String::from_utf8_lossy(&err);
            assert_eq!(code, dx_error::EXIT_FAILURE, "{stdout}{stderr}");
            assert!(stdout.contains("2.0.0"), "{stdout}{stderr}");
            assert!(stderr.contains("dx_crates:gone"), "{stderr}");
            assert!(stderr.contains("cannot read the build graph"), "{stderr}");
            if output == "text" {
                continue;
            }
            let events: Vec<serde_json::Value> = stdout
                .lines()
                .map(|line| serde_json::from_str(line).expect("event"))
                .collect();
            let codes: Vec<&str> = events
                .iter()
                .filter_map(|event| event["code"].as_str())
                .collect();
            assert_eq!(
                codes,
                [
                    NoticeCode::UpdateOutdated.name(),
                    ErrorCode::UpdateOutdatedLookupFailed.name(),
                    ErrorCode::UpdateFailed.name(),
                ],
                "{stdout}"
            );
            let finished: Vec<_> = events
                .iter()
                .filter(|event| event["event"] == "command_finished")
                .map(|event| event["exit_code"].as_i64())
                .collect();
            assert_eq!(finished, [Some(code.into())], "{stdout}");
        }
    }

    #[test]
    fn a_lock_outdated_cannot_parse_is_a_failed_update_not_bad_usage() {
        let test = TestEnv::new("outdated-lock");
        test.cargo_set(
            &Content::Bytes(b"[package]\nname = \"x\"\nversion = \"0.1.0\"\n"),
            "[[package\n",
        );
        let (code, out) = outdated_json(&test);
        assert_eq!(code, dx_error::EXIT_FAILURE, "{out}");
        assert!(out.contains("\"code\":\"update_failed\""), "{out}");
    }

    #[test]
    fn a_lock_outdated_cannot_parse_is_named_with_its_line() {
        for (ecosystem, lock, broken) in [
            (
                Ecosystem::Composer,
                "app/composer.lock",
                "{\n  \"packages\": [\n",
            ),
            (
                Ecosystem::Dub,
                "app/dub.selections.json",
                "{\n  \"versions\": [\n",
            ),
            (
                Ecosystem::Pub,
                "app/pubspec.lock",
                "packages:\n  a:\n    source: hosted\n    version: \"1.0.0\"\n",
            ),
        ] {
            let hub = HUBS
                .iter()
                .find(|hub| hub.ecosystem == ecosystem)
                .expect("hub");
            let test = TestEnv::new("outdated-broken-lock");
            test.hub_set(hub, &Content::Bytes(b"{}"));
            dx_test_scratch::write_file(&test.workspace, lock, broken);
            let (code, out) = outdated_json(&test);
            assert_eq!(code, dx_error::EXIT_FAILURE, "{out}");
            let places: Vec<_> = out
                .lines()
                .map(|event| serde_json::from_str::<serde_json::Value>(event).expect("event"))
                .filter(|event| event["event"] == "error")
                .map(|event| ["code", "path", "line"].map(|key| event[key].clone()))
                .collect();
            let want: [serde_json::Value; 3] = [
                ErrorCode::UpdateOutdatedLookupFailed.name().into(),
                lock.into(),
                3i32.into(),
            ];
            assert_eq!(places, [want], "{out}");
        }
    }

    const NOT_UTF8: &[u8] = b"\xff\xfe\xe9";

    struct BrokenCase {
        broken: &'static [(&'static str, &'static str)],
        files: &'static [(&'static str, &'static str)],
        module: &'static str,
        unread: &'static [(&'static str, &'static str)],
    }

    fn broken_case(ecosystem: Ecosystem) -> Option<BrokenCase> {
        match ecosystem {
            Ecosystem::Cabal => Some(BrokenCase {
                unread: &[],
                module: "cabal = use_extension(\"//haskell:extensions.bzl\", \"cabal\")\ncabal.lock(name = \"deps\", lock = \"//app:cabal.lock.json\")\n",
                files: &[
                    ("cabal.project", "packages: .\n"),
                    ("cabal.lock.json", "{\"packages\": []}"),
                    ("cabal.project.freeze", "constraints: any.a ==1\n"),
                    ("a.cabal", "name: a\n"),
                ],
                broken: &[
                    (
                        "cabal.project.freeze",
                        "constraints: any.a ==1,\nany.b ==1\n",
                    ),
                    ("a.cabal", "name: a\nlibrary\n  build-depends: a ? b\n"),
                ],
            }),
            Ecosystem::Cargo => Some(BrokenCase {
                unread: &[],
                module: "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"deps\", cargo_lock = \"//app:Cargo.lock\", cargo_toml = \"//app:Cargo.toml\")\n",
                files: &[
                    (
                        "Cargo.lock",
                        "version = 4\n[[package]]\nname = \"x\"\nversion = \"1.0.0\"\n",
                    ),
                    ("Cargo.toml", "[package]\nname = \"x\"\n"),
                ],
                broken: &[("Cargo.lock", "[[package\n"), ("Cargo.toml", "[package\n")],
            }),
            Ecosystem::Composer => Some(BrokenCase {
                unread: &[],
                module: "composer = use_extension(\"@rules_dx//php:extensions.bzl\", \"composer\")\ncomposer.lock(name = \"deps\", lock = \"//app:composer.lock.json\")\n",
                files: &[
                    ("composer.lock.json", "{\"packages\": []}"),
                    ("composer.lock", "{\"packages\": []}"),
                    ("composer.json", "{}"),
                ],
                broken: &[
                    ("composer.lock", "{\n  \"packages\": [\n"),
                    ("composer.json", "{\n  \"packages\": [\n"),
                ],
            }),
            Ecosystem::Cpan => Some(BrokenCase {
                unread: &[(
                    "cpanfile.snapshot",
                    "cpan.lock.json names the same packages",
                )],
                module: "cpan = use_extension(\"@rules_dx//perl:extensions.bzl\", \"cpan\")\ncpan.lock(name = \"deps\", lock = \"//app:cpan.lock.json\")\n",
                files: &[
                    ("cpan.lock.json", "{\"packages\": []}"),
                    (
                        "cpanfile.snapshot",
                        "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n",
                    ),
                    ("cpanfile", ""),
                ],
                broken: &[("cpanfile", "requires 'B;\n")],
            }),
            Ecosystem::Dub => Some(BrokenCase {
                unread: &[],
                module: "dub = use_extension(\"@rules_dx//d:extensions.bzl\", \"dub\")\ndub.lock(name = \"deps\", lock = \"//app:dub.lock.json\")\n",
                files: &[
                    ("dub.lock.json", "{\"packages\": []}"),
                    ("dub.selections.json", "{\"versions\": {}}"),
                    ("dub.json", "{}"),
                ],
                broken: &[
                    ("dub.selections.json", "{\n  \"packages\": [\n"),
                    ("dub.json", "{\n  \"packages\": [\n"),
                ],
            }),
            Ecosystem::Go => Some(BrokenCase {
                unread: &[("go.sum", "it holds hashes; go.mod names the versions")],
                module: "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//app:go.mod\")\n",
                files: &[("go.sum", ""), ("go.mod", "module m\n")],
                broken: &[("go.mod", "module m\nrequire (\n")],
            }),
            Ecosystem::Hex => Some(BrokenCase {
                unread: &[("mix.lock", "hex.lock.json names the same versions")],
                module: "hex = use_extension(\"//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"deps\", lock = \"//app:hex.lock.json\")\n",
                files: &[
                    ("mix.lock", "%{}\n"),
                    ("hex.lock.json", "{\"packages\": []}"),
                    (
                        "mix.exs",
                        "defmodule A.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :a, version: \"0.1.0\", deps: deps()]\n  end\n\n  defp deps do\n    []\n  end\nend\n",
                    ),
                ],
                broken: &[
                    ("hex.lock.json", "{\n  \"packages\": [\n"),
                    (
                        "mix.exs",
                        "defmodule A.MixProject do\n  defp deps do\n    [\n",
                    ),
                ],
            }),
            Ecosystem::Julia => Some(BrokenCase {
                unread: &[],
                module: "pkg = use_extension(\"@rules_julia//julia/pkg:extensions.bzl\", \"pkg\")\npkg.from_manifest(name = \"deps\", lockfile = \"//app:Manifest.bazel.json\")\n",
                files: &[
                    ("Manifest.bazel.json", "{}"),
                    ("Manifest.toml", "manifest_format = \"2.1\"\n[deps]\n"),
                    ("Project.toml", "[deps]\n"),
                ],
                broken: &[("Manifest.toml", "[deps\n"), ("Project.toml", "[deps\n")],
            }),
            Ecosystem::LuaRocks => Some(BrokenCase {
                unread: &[],
                module: "luarocks = use_extension(\"@rules_dx//lua:extensions.bzl\", \"luarocks\")\nluarocks.lock(name = \"deps\", lock = \"//app:luarocks.lock.json\")\n",
                files: &[
                    ("luarocks.lock.json", "{\"packages\": []}"),
                    ("a-1-1.rockspec", "package = \"a\"\n"),
                ],
                broken: &[
                    ("luarocks.lock.json", "{\n  \"packages\": [\n"),
                    (
                        "a-1-1.rockspec",
                        "<<<<<<< HEAD\npackage = \"a\"\n=======\npackage = \"b\"\n>>>>>>> branch\n",
                    ),
                ],
            }),
            Ecosystem::Maven => Some(BrokenCase {
                unread: &[],
                module: "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(name = \"deps\", lock_file = \"//app:maven_install.json\")\nmaven.from_toml(name = \"deps\", libs_versions_toml = \"//app:gradle/libs.versions.toml\")\n",
                files: &[
                    ("maven_install.json", "{\"artifacts\": {}}"),
                    ("gradle/libs.versions.toml", "[libraries]\n"),
                ],
                broken: &[
                    ("maven_install.json", "{\n  \"packages\": [\n"),
                    ("gradle/libs.versions.toml", "[libraries\n"),
                ],
            }),
            Ecosystem::Npm => Some(BrokenCase {
                unread: &[],
                module: "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"deps\", pnpm_lock = \"//app:pnpm-lock.yaml\")\n",
                files: &[
                    ("pnpm-lock.yaml", "lockfileVersion: '9.0'\n"),
                    ("package.json", "{}"),
                ],
                broken: &[
                    ("pnpm-lock.yaml", "lockfileVersion: [\n"),
                    ("package.json", "{\n  \"packages\": [\n"),
                ],
            }),
            Ecosystem::Nuget => Some(BrokenCase {
                unread: &[],
                module: "nuget = use_extension(\"//csharp:extensions.bzl\", \"nuget\")\nnuget.lock(name = \"deps\", lock = \"//app:nuget.lock.json\")\n",
                files: &[
                    ("nuget.lock.json", "{\"packages\": []}"),
                    ("Directory.Packages.props", "<Project></Project>\n"),
                ],
                broken: &[
                    ("nuget.lock.json", "{\n  \"packages\": [\n"),
                    ("Directory.Packages.props", "<<<<<<< HEAD\n"),
                ],
            }),
            Ecosystem::Opam => Some(BrokenCase {
                unread: &[],
                module: "opam = use_extension(\"//ocaml:extensions.bzl\", \"opam\")\nopam.lock(name = \"deps\", lock = \"//app:opam.lock.json\")\n",
                files: &[
                    ("opam.lock.json", "{\"packages\": []}"),
                    ("a.opam.locked", "depends: []\n"),
                    ("a.opam", "depends: []\n"),
                ],
                broken: &[
                    ("a.opam.locked", "depends: [\n"),
                    ("a.opam", "depends: [\n"),
                ],
            }),
            Ecosystem::Pub => Some(BrokenCase {
                unread: &[],
                module: "pub = use_extension(\"@rules_dart//dart/pub:extensions.bzl\", \"pub\")\npub.from_lock(name = \"deps\", lock = \"//app:pubspec.lock\")\n",
                files: &[
                    ("pubspec.lock", "packages: {}\n"),
                    ("pubspec.yaml", "name: a\n"),
                ],
                broken: &[
                    ("pubspec.lock", "packages: [\n"),
                    ("pubspec.yaml", "name: [\n"),
                ],
            }),
            Ecosystem::Ruby => Some(BrokenCase {
                unread: &[],
                module: "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"deps\", lock = \"//app:ruby.lock.json\")\n",
                files: &[
                    ("ruby.lock.json", "{\"packages\": []}"),
                    ("Gemfile.lock", "GEM\n  specs:\n"),
                    ("Gemfile", ""),
                ],
                broken: &[
                    ("Gemfile.lock", "GEM\n  specs:\n    a (\n"),
                    ("Gemfile", "gem \"a\n"),
                ],
            }),
            Ecosystem::SwiftPm => Some(BrokenCase {
                unread: &[],
                module: "swiftpm = use_extension(\"@rules_dx//swift:extensions.bzl\", \"swiftpm\")\nswiftpm.lock(name = \"deps\", lock = \"//app:swiftpm.lock.json\")\n",
                files: &[
                    ("swiftpm.lock.json", "{\"packages\": []}"),
                    ("Package.resolved", "{\"pins\": [], \"version\": 3}"),
                    (
                        "Package.swift",
                        "// swift-tools-version:6.0\nimport PackageDescription\n\nlet package = Package(\n    name: \"a\",\n    dependencies: []\n)\n",
                    ),
                ],
                broken: &[
                    ("swiftpm.lock.json", "{\n  \"packages\": [\n"),
                    ("Package.resolved", "{\n  \"packages\": [\n"),
                    (
                        "Package.swift",
                        "let package = Package(\n    dependencies: [\n",
                    ),
                ],
            }),
            Ecosystem::Uv => Some(BrokenCase {
                unread: &[],
                module: "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"deps\", lock = \"//app:uv.lock\", pyproject = \"//app:pyproject.toml\")\n",
                files: &[
                    (
                        "uv.lock",
                        "version = 1\n[[package]]\nname = \"a\"\nversion = \"1\"\nsource = { virtual = \".\" }\n",
                    ),
                    ("pyproject.toml", "[project]\nname = \"a\"\n"),
                ],
                broken: &[("uv.lock", "[[package\n"), ("pyproject.toml", "[project\n")],
            }),
            Ecosystem::Ansible => Some(BrokenCase {
                unread: &[],
                module: "ansible = use_extension(\"@rules_dx//ansible:extensions.bzl\", \"ansible\")\nansible.lock(name = \"deps\", lock = \"//app:ansible.lock.json\")\n",
                files: &[
                    ("ansible.lock.json", "{\"packages\": []}"),
                    ("requirements.yml", "collections: []\n"),
                ],
                broken: &[
                    ("ansible.lock.json", "{\n"),
                    ("requirements.yml", "collections: [\n"),
                ],
            }),
            Ecosystem::Bicep => Some(BrokenCase {
                unread: &[("main.bicep", "--outdated reads the Bicep lock")],
                module: "bicep = use_extension(\"@rules_dx//bicep:extensions.bzl\", \"bicep\")\nbicep.lock(name = \"deps\", lock = \"//app:bicep.lock.json\")\n",
                files: &[
                    ("bicep.lock.json", "{\"packages\": []}"),
                    ("main.bicep", ""),
                ],
                broken: &[("bicep.lock.json", "{\n")],
            }),
            Ecosystem::Terraform => Some(BrokenCase {
                unread: &[("main.tf", "--outdated reads the Terraform lock")],
                module: "terraform = use_extension(\"@rules_dx//terraform:extensions.bzl\", \"terraform\")\nterraform.lock(name = \"deps\", lock = \"//app:terraform.lock.json\")\n",
                files: &[
                    ("terraform.lock.json", "{\"packages\": []}"),
                    ("main.tf", ""),
                ],
                broken: &[("terraform.lock.json", "{\n")],
            }),
            Ecosystem::Apt => Some(BrokenCase {
                unread: &[("sysroot.lock.json", "--outdated does not cover apt")],
                module: "apt = use_extension(\"@bazel_linux_packages//apt:extensions.bzl\", \"apt\")\napt.ubuntu(name = \"deps\", lockfile = \"//app:sysroot.lock.json\")\n",
                files: &[("sysroot.lock.json", "{\"packages\": []}")],
                broken: &[],
            }),
            Ecosystem::Fpm => Some(BrokenCase {
                unread: &[],
                module: "fpm = use_extension(\"@rules_dx//fortran:extensions.bzl\", \"fpm\")\nfpm.lock(name = \"deps\", lock = \"//app:fpm.lock.json\")\n",
                files: &[
                    ("fpm.lock.json", "{\"packages\": []}"),
                    ("fpm.toml", "name = \"a\"\n"),
                ],
                broken: &[("fpm.lock.json", "{\n"), ("fpm.toml", "[dependencies\n")],
            }),
            Ecosystem::PowerShell => Some(BrokenCase {
                unread: &[],
                module: "powershell = use_extension(\"@rules_dx//powershell:extensions.bzl\", \"powershell\")\npowershell.lock(name = \"deps\", lock = \"//app:powershell.lock.json\")\n",
                files: &[
                    ("powershell.lock.json", "{\"packages\": []}"),
                    ("PSGallery.requirements.psd1", "@{}\n"),
                ],
                broken: &[
                    ("powershell.lock.json", "{\n"),
                    ("PSGallery.requirements.psd1", "@{\n"),
                ],
            }),
            Ecosystem::Zig => Some(BrokenCase {
                unread: &[],
                module: "zig = use_extension(\"@rules_dx//zig:extensions.bzl\", \"zig\")\nzig.lock(name = \"deps\", lock = \"//app:zig.lock.json\")\n",
                files: &[
                    ("zig.lock.json", "{\"packages\": []}"),
                    ("build.zig.zon", ".{}\n"),
                ],
                broken: &[("zig.lock.json", "{\n"), ("build.zig.zon", ".{\n")],
            }),
            Ecosystem::Bazel | Ecosystem::Deno => None,
        }
    }

    fn errors_at(out: &str, path: &str) -> usize {
        out.lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("JSON"))
            .filter(|event| event["event"] == "error" && event["path"] == path)
            .count()
    }

    fn write_case(test: &TestEnv, case: &BrokenCase) {
        let (extension, _) = case.module.split_once(' ').expect("extension");
        let module = format!("{}use_repo({extension}, \"deps\")\n", case.module);
        dx_test_scratch::write_file(&test.workspace, MODULE_BAZEL, &module);
        for &(name, text) in case.files {
            dx_test_scratch::write_file(&test.workspace, &format!("app/{name}"), text);
        }
    }

    #[test]
    fn a_broken_file_of_every_ecosystem_is_named_and_exits_1() {
        let mut wrong = Vec::new();
        let read_by_outdated = Ecosystem::ALL
            .into_iter()
            .filter(|&ecosystem| ecosystem != Ecosystem::Deno);
        for ecosystem in read_by_outdated {
            let test = TestEnv::new("outdated-broken");
            let Some(case) = broken_case(ecosystem) else {
                assert_eq!(ecosystem, Ecosystem::Bazel);
                dx_test_scratch::write_file(&test.workspace, MODULE_BAZEL, "module(\n");
                let (code, out) = outdated_json(&test);
                assert_eq!(code, dx_error::EXIT_USAGE, "{out}");
                assert_ne!(errors_at(&out, MODULE_BAZEL), 0, "{out}");
                continue;
            };
            write_case(&test, &case);
            let (_, healthy) = outdated_json(&test);
            for &(name, broken) in case.broken {
                let path = format!("app/{name}");
                let valid = case.files.iter().find(|file| file.0 == name).expect(name).1;
                assert_eq!(errors_at(&healthy, &path), 0, "{ecosystem:?} {healthy}");
                dx_test_scratch::write_file(&test.workspace, &path, broken);
                let (code, out) = outdated_json(&test);
                dx_test_scratch::write_file(&test.workspace, &path, valid);
                if code != 1 || errors_at(&out, &path) == 0 {
                    wrong.push(format!("{path} exits {code}: {out}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn an_unreadable_file_of_every_ecosystem_is_named_unless_a_reason_says_it_is_not_read() {
        let mut wrong = Vec::new();
        for ecosystem in Ecosystem::ALL {
            let Some(case) = broken_case(ecosystem) else {
                continue;
            };
            let test = TestEnv::new("outdated-unreadable");
            write_case(&test, &case);
            let healthy = outdated_json(&test);
            for &(name, valid) in case.files {
                let path = format!("app/{name}");
                fs::write(test.workspace.join(&path), NOT_UTF8).expect(name);
                let (code, out) = outdated_json(&test);
                dx_test_scratch::write_file(&test.workspace, &path, valid);
                if let Some(&(_, reason)) = case.unread.iter().find(|file| file.0 == name) {
                    if (code, &out) != (healthy.0, &healthy.1) {
                        wrong.push(format!("{path} is read, but {reason:?}: {out}"));
                    }
                } else if code != 1 || errors_at(&out, &path) == 0 {
                    wrong.push(format!("{path} exits {code}: {out}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn a_set_without_a_file_the_lookup_needs_fails_instead_of_being_skipped() {
        let luarocks = broken_case(Ecosystem::LuaRocks).expect("covered");
        let opam = broken_case(Ecosystem::Opam).expect("covered");
        let bicep = "bicep = use_extension(\"@rules_dx//bicep:extensions.bzl\", \"bicep\")\nbicep.lock(name = \"deps\", lock = \"//app:bicep.lock.json\")\n";
        let misnamed = luarocks.module.replace("luarocks.lock.json", "rocks.json");
        let cases: [(&str, &[&str], &str); 5] = [
            (
                luarocks.module,
                &["luarocks.lock.json"],
                "is missing app/*.rockspec",
            ),
            (
                opam.module,
                &["opam.lock.json", "a.opam.locked"],
                "is missing app/*.opam",
            ),
            (bicep, &["bicep.lock.json"], "is missing app/*.bicep"),
            (
                opam.module,
                &["opam.lock.json", "a.opam"],
                "must declare app/a.opam.locked",
            ),
            (
                &misnamed,
                &["rocks.json", "a-1-1.rockspec"],
                "must declare app/luarocks.lock.json",
            ),
        ];
        for (module, files, want) in cases {
            let test = TestEnv::new("outdated-lacking");
            dx_test_scratch::write_file(&test.workspace, MODULE_BAZEL, module);
            for name in files {
                let content = if name.contains(".opam") {
                    "depends: []\n"
                } else {
                    "{\"packages\": []}"
                };
                dx_test_scratch::write_file(&test.workspace, &format!("app/{name}"), content);
            }
            assert_lookup_fails(&test, want);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_manifest_that_links_out_of_the_workspace_fails_the_lookup_of_every_ecosystem() {
        for ecosystem in Ecosystem::ALL {
            let Some(case) = broken_case(ecosystem) else {
                continue;
            };
            let test = TestEnv::new("outdated-outside");
            write_case(&test, &case);
            let registry = dependency_sets::load(&test.workspace)
                .expect("loads")
                .expect("hubs");
            let manifest = &registry.sets[0].manifests[0];
            let path = test.workspace.join(manifest);
            let outside = test.temp.join("outside");
            fs::rename(&path, &outside).expect("move");
            std::os::unix::fs::symlink(&outside, &path).expect("link");
            assert_lookup_fails(&test, &format!("path {manifest} leaves the workspace"));
        }
    }

    fn assert_lookup_fails(test: &TestEnv, want: &str) {
        let (code, out) = outdated_json(test);
        let named = out
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("JSON"))
            .any(|event| {
                event["code"] == ErrorCode::UpdateOutdatedLookupFailed.name()
                    && event["message"]
                        .as_str()
                        .is_some_and(|message| message.contains(want))
            });
        assert_eq!(
            (code, named),
            (dx_error::EXIT_FAILURE, true),
            "{want}: {out}"
        );
    }

    #[test]
    fn a_broken_maven_lock_is_named_beside_a_broken_catalog() {
        let case = broken_case(Ecosystem::Maven).expect("covered");
        let test = TestEnv::new("outdated-broken-maven");
        dx_test_scratch::write_file(&test.workspace, MODULE_BAZEL, case.module);
        for &(name, text) in case.broken {
            dx_test_scratch::write_file(&test.workspace, &format!("app/{name}"), text);
        }
        let (code, out) = outdated_json(&test);
        let named = case
            .broken
            .iter()
            .map(|file| errors_at(&out, &format!("app/{}", file.0)) > 0);
        assert_eq!(
            (code, named.collect::<Vec<_>>()),
            (1, vec![true, true]),
            "{out}"
        );
    }

    #[test]
    fn a_lookup_names_the_file_it_cannot_parse() {
        for (ecosystem, manifest, lock, file, broken) in [
            (
                Ecosystem::Composer,
                "app/composer.json",
                "app/composer.lock",
                "app/composer.lock",
                "{\n  \"packages\": [\n",
            ),
            (
                Ecosystem::Composer,
                "app/composer.json",
                "app/composer.lock",
                "app/composer.json",
                "{\n  \"require\": {\n",
            ),
            (
                Ecosystem::Cabal,
                "app/cabal.project",
                "app/cabal.project.freeze",
                "app/cabal.project.freeze",
                "constraints: any.a ==1,\n  any.b ==2,\n  any.c\n",
            ),
            (
                Ecosystem::Cpan,
                "app/cpanfile",
                "app/cpanfile.snapshot",
                "app/cpanfile",
                "requires 'A';\n\nrequires 'B;\n",
            ),
            (
                Ecosystem::Dub,
                "app/dub.json",
                "app/dub.selections.json",
                "app/dub.selections.json",
                "{\n  \"versions\": [\n",
            ),
            (
                Ecosystem::Hex,
                "app/mix.exs",
                "app/hex.lock.json",
                "app/hex.lock.json",
                "{\n  \"packages\": [\n",
            ),
            (
                Ecosystem::Opam,
                "app/app.opam",
                "app/app.opam.locked",
                "app/app.opam.locked",
                "depends: [\n  \"fmt\" {= \"1\"}\n=======\n]\n",
            ),
            (
                Ecosystem::SwiftPm,
                "app/Package.swift",
                "app/Package.resolved",
                "app/Package.resolved",
                "{\n  \"pins\": [],\n  \"version\": 4\n}\n",
            ),
            (
                Ecosystem::Julia,
                "app/Project.toml",
                "app/Manifest.toml",
                "app/Manifest.toml",
                "manifest_format = \"2.1\"\n\n[[deps.A]]\nuuid = 1\n",
            ),
            (
                Ecosystem::Julia,
                "app/Project.toml",
                "app/Manifest.toml",
                "app/Project.toml",
                "name = \"P\"\n[deps]\nA = 1\n",
            ),
            (
                Ecosystem::LuaRocks,
                "app/app-1.0-1.rockspec",
                "app/luarocks.lock.json",
                "app/luarocks.lock.json",
                "{\n  \"packages\": [\n",
            ),
            (
                Ecosystem::Pub,
                "app/pubspec.yaml",
                "app/pubspec.lock",
                "app/pubspec.lock",
                "packages:\n  a:\n    source: hosted\n    version: \"1.0.0\"\n",
            ),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let empty = if ecosystem == Ecosystem::Julia {
                "manifest_format = \"2.1\"\n[deps]\n"
            } else {
                "{\"packages\": []}"
            };
            for valid in [manifest, lock] {
                dx_test_scratch::write_file(dir.path(), valid, empty);
            }
            dx_test_scratch::write_file(dir.path(), file, broken);
            let target = dependency_sets::ResolvedTarget {
                set: dependency_sets::ResolvedSet {
                    name: "deps".into(),
                    ecosystem,
                    dir: "app".into(),
                    manifests: vec![manifest.to_owned()],
                    locks: vec![lock.to_owned()],
                    repository: None,
                    unread: None,
                },
                request: Selection::Full,
            };
            let collected = collect(
                dir.path(),
                &[],
                &[target],
                &Builtins::default(),
                false,
                &DirFetch(dir.path().to_owned()),
            );
            let places: Vec<_> = collected
                .found
                .errors
                .into_iter()
                .map(|error| (error.package, error.location))
                .collect();
            assert_eq!(
                places,
                [(
                    file.to_owned(),
                    Some(Location::new(file).with_line(Some(3)))
                )],
                "{file}"
            );
        }
    }

    #[test]
    fn outdated_reads_only_the_native_lock_of_an_opam_set() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let native = "app/app.opam.locked";
        let hub = "app/opam.lock.json";
        dx_test_scratch::write_file(dir.path(), "app/app.opam", "");
        dx_test_scratch::write_file(dir.path(), native, "depends: []\n");
        dx_test_scratch::write_file(dir.path(), hub, "{\"packages\": []}");
        let target = dependency_sets::ResolvedTarget {
            set: dependency_sets::ResolvedSet {
                name: "deps".into(),
                ecosystem: Ecosystem::Opam,
                dir: "app".into(),
                manifests: vec!["app/app.opam".to_owned()],
                locks: vec![hub.to_owned(), native.to_owned()],
                repository: None,
                unread: None,
            },
            request: Selection::Full,
        };
        let collected = collect(
            dir.path(),
            &[],
            &[target],
            &Builtins::default(),
            false,
            &DirFetch(dir.path().to_owned()),
        );
        assert_eq!(collected.found.errors.len(), 0);
    }

    #[test]
    fn outdated_reads_only_the_hub_lock_of_a_hex_set() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let hub = "app/hex.lock.json";
        dx_test_scratch::write_file(dir.path(), "app/mix.exs", "");
        dx_test_scratch::write_file(
            dir.path(),
            "app/mix.lock",
            "%{\n  \"jason\": {:hex, :jason, \"1.4.0\", \"aa\", [:mix], [], \"hexpm\", \"bb\"},\n}\n",
        );
        dx_test_scratch::write_file(dir.path(), hub, "{\"packages\": []}");
        let target = dependency_sets::ResolvedTarget {
            set: dependency_sets::ResolvedSet {
                name: "deps".into(),
                ecosystem: Ecosystem::Hex,
                dir: "app".into(),
                manifests: vec!["app/mix.exs".to_owned()],
                locks: vec!["app/mix.lock".to_owned(), hub.to_owned()],
                repository: None,
                unread: None,
            },
            request: Selection::Full,
        };
        let collected = collect(
            dir.path(),
            &[],
            &[target],
            &Builtins::default(),
            false,
            &DirFetch(dir.path().to_owned()),
        );
        let errors: Vec<_> = collected
            .found
            .errors
            .into_iter()
            .map(|error| (error.package, error.location))
            .collect();
        assert_eq!(errors, []);
    }

    #[test]
    fn a_manifest_outdated_cannot_use_exits_by_cause() {
        for (name, manifest, expected) in UNUSABLE_MANIFESTS {
            let test = TestEnv::new("outdated-manifest");
            test.cargo_set(&manifest, "version = 4\n");
            let (code, out) = outdated_json(&test);
            assert_eq!(code, expected, "{name}: {out}");
            assert!(
                out.contains(&format!("\"exit_code\":{expected}")),
                "{name}: {out}"
            );
        }
    }

    #[test]
    fn outdated_exits_3_for_every_hub_with_a_manifest_it_cannot_read() {
        for hub in HUBS {
            let test = TestEnv::new("outdated-unreadable");
            test.hub_set(hub, &Content::Directory);
            let (code, out) = outdated_json(&test);
            assert_eq!(code, dx_error::EXIT_INFRA, "{:?}: {out}", hub.ecosystem);
        }
        let test = TestEnv::new("outdated-unreadable-parent");
        test.uv_set_below_a_directory_manifest();
        let (code, out) = outdated_json(&test);
        assert_eq!(code, dx_error::EXIT_INFRA, "parent: {out}");
    }

    #[test]
    fn outdated_hint_names_each_ecosystems_own_manifest() {
        for ecosystem in Ecosystem::ALL {
            let manifest = ecosystem.manifest_name();
            assert!(!manifest.is_empty(), "{ecosystem:?}");
            let hint = outdated_hint(ecosystem);
            assert!(hint.contains(manifest), "{ecosystem:?}: {hint}");
        }
        assert_eq!(
            outdated_hint(Ecosystem::Dub),
            "edit the dependencies in dub.json, then run dx update"
        );
        assert_eq!(
            outdated_hint(Ecosystem::LuaRocks),
            "edit the dependencies in *.rockspec, then run dx update"
        );
        assert!(!outdated_hint(Ecosystem::Cargo).contains("dub"));
    }

    #[test]
    fn a_bazel_that_cannot_start_keeps_its_cause() {
        for (kind, expected) in LAUNCH_ERRORS {
            let error = RunError::Spawn {
                command: "bazel".to_owned(),
                source: io::Error::from(kind),
            };
            assert_eq!(snapshot_error(error).exit_code(), expected, "{kind:?}");
        }
        let error = RunError::Failed {
            exit: Exit::Code(3),
            command: "bazel".to_owned(),
            stderr: String::new(),
        };
        assert_eq!(snapshot_error(error).exit_code(), dx_error::EXIT_FAILURE);
    }
}
