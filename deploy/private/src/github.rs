use crate::Env;
use crate::api_compat::{ApiCheckMode, Baseline, Outcome, conclude};
use crate::archive::basename;
use crate::crates;
use crate::go_api;
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, exit_text, placeholder_refusal, run_publish,
    scrubbed_command,
};
use crate::signing::{CosignPin, SignMode, bundle_name, plan_identity, sign_assets};
use crate::stage::{copy_verified, which_on_path};
use core::fmt::Write as _;
use core::num;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_conventional as conventional;
use dx_error::stdio::counted;
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write as _};
use std::path;
use std::path::{Path, PathBuf};

const SIGNER_WORKFLOW: &str = "devhusdk/rules_dx/.github/workflows/reusable-release.yml";

pub(crate) const GITHUB_GATE: OwnerGate = OwnerGate {
    tool: "github_deploy",
    action: "publish",
    credentials: &[],
    approved: "GITHUB_PUBLISH_APPROVED",
};

const BODY_LIMIT: usize = 125_000;

const GH_CHILD_ENV_EXTRA: &[&str] = &[
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GH_HOST",
    "GH_REPO",
    "GH_CONFIG_DIR",
    "GH_PROMPT_DISABLED",
    "XDG_CONFIG_HOME",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
];

const PREVIOUS_RELEASE_JQ: &str =
    r#""tag\t\(.tagName)", (.assets[] | "asset\t\(.name)\t\(.size)")"#;

#[derive(Debug, thiserror::Error)]
pub(crate) enum GithubError {
    #[error("asset {name} size: {source}")]
    AssetSize {
        name: String,
        source: num::ParseIntError,
    },
    #[error("{0}")]
    CrateVersion(#[source] crates::CratesError),
    #[error("{0}")]
    Gh(#[source] RunError),
    #[error("gh release view failed with {0}")]
    GhFailed(String),
    #[error("{0}")]
    Git(#[source] RunError),
    #[error("{} has no file name", .0.display())]
    NoFileName(PathBuf),
    #[error("gh returned no release")]
    NoRelease,
    #[error("tag = \"current\" but no tag points at HEAD")]
    NoTagAtHead,
    #[error("release notes: {0}")]
    Notes(#[source] PathIoError),
    #[error("unexpected gh output: {0}")]
    UnexpectedGhOutput(String),
    #[error("unknown attestation registry '{0}'")]
    UnknownRegistry(String),
    #[error("cannot resolve {0}")]
    Unresolved(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Notes {
    Commits(Vec<String>),
    File(String),
    None,
}

impl Notes {
    pub(crate) fn from_config(mode: &str, rloc: &str, diff: &[String]) -> Self {
        match mode {
            "commits" => Self::Commits(diff.to_vec()),
            "file" => Self::File(rloc.to_owned()),
            _ => Self::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Attestation {
    #[serde(default)]
    pub(crate) attach: bool,
    #[serde(default)]
    pub(crate) crate_name: String,
    pub(crate) registry: String,
    pub(crate) rlocs: Vec<String>,
    #[serde(default)]
    pub(crate) version: String,
}

struct AttachedCrate {
    files: Vec<PathBuf>,
    name: String,
    version: String,
}

pub(crate) struct ReleaseTarget<'src> {
    pub(crate) asset_rlocs: &'src [String],
    pub(crate) deploy_name: &'src str,
    pub(crate) tag: &'src str,
}

pub(crate) struct ReleaseBody<'src> {
    pub(crate) attestations: &'src [Attestation],
    pub(crate) gh_rloc: &'src str,
    pub(crate) notes: &'src Notes,
}

pub(crate) struct GoApi<'src> {
    pub(crate) apidiff_rloc: &'src str,
    pub(crate) baseline: &'src str,
    pub(crate) go_rloc: &'src str,
    pub(crate) mode: &'src str,
    pub(crate) modules: &'src [String],
}

pub(crate) struct Signing<'src> {
    pub(crate) cosign_rloc: &'src str,
    pub(crate) cosign_sha256: &'src str,
    pub(crate) cosign_version: &'src str,
    pub(crate) mode: &'src str,
}

fn attached_crate_lines(crates: &[AttachedCrate]) -> Vec<String> {
    crates
        .iter()
        .map(|attached| {
            format!(
                "  asset: {}-{}.crate (crates.io, after crates_deploy publishes)",
                attached.name, attached.version
            )
        })
        .collect()
}

fn attached_crates(
    attestations: &[Attestation],
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<Vec<AttachedCrate>, GithubError> {
    let mut crates = Vec::new();
    for attestation in attestations
        .iter()
        .filter(|attestation| attestation.attach && attestation.registry == "crates")
    {
        let mut files = Vec::new();
        for rloc in &attestation.rlocs {
            files.push(resolve(rloc).ok_or_else(|| GithubError::Unresolved(rloc.clone()))?);
        }
        let version = crates::crates_version(&files, &attestation.crate_name, &attestation.version)
            .map_err(GithubError::CrateVersion)?;
        crates.push(AttachedCrate {
            name: attestation.crate_name.clone(),
            version,
            files,
        });
    }
    Ok(crates)
}

fn attested_names(
    attestations: &[Attestation],
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<Vec<String>, GithubError> {
    let mut names = Vec::new();
    for attestation in attestations {
        let mut paths = Vec::new();
        for rloc in &attestation.rlocs {
            paths.push(resolve(rloc).ok_or_else(|| GithubError::Unresolved(rloc.clone()))?);
        }
        match attestation.registry.as_str() {
            "crates" => {
                let version =
                    crates::crates_version(&paths, &attestation.crate_name, &attestation.version)
                        .map_err(GithubError::CrateVersion)?;
                names.push(format!("{}-{version}.crate", attestation.crate_name));
            }
            "maven" => {
                for path in &paths {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .ok_or_else(|| GithubError::NoFileName(path.clone()))?;
                    names.push(name);
                }
            }
            other => return Err(GithubError::UnknownRegistry(other.to_owned())),
        }
    }
    Ok(names)
}

pub(crate) fn attestation_section(repo: &str, names: &[String]) -> String {
    let mut text = String::from("## Attestations\n\n```sh\n");
    for name in names {
        writeln!(
            text,
            "gh attestation verify {name} -R {repo} --signer-workflow {SIGNER_WORKFLOW}"
        )
        .unwrap_or_default();
    }
    text.push_str("```\n");
    text
}

fn with_attestations(notes: Option<String>, section: Option<&str>) -> Option<String> {
    match (notes, section) {
        (notes_2, None) => notes_2,
        (None, Some(section_owned)) => Some(section_owned.to_owned()),
        (Some(notes_inner), Some(section_next)) => {
            let notes_trimmed = notes_inner.trim_end();
            if notes_trimmed.is_empty() {
                Some(section_next.to_owned())
            } else {
                Some(format!("{notes_trimmed}\n\n{section_next}"))
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn github_release_command(tag: &str, asset_bases: &[String]) -> String {
    release_command(tag, asset_bases, false)
}

fn release_command(tag: &str, asset_bases: &[String], with_notes: bool) -> String {
    let mut cmd = format!("gh release create {tag}");
    for base in asset_bases {
        cmd.push(' ');
        cmd.push_str(base);
    }
    cmd.push_str(" --draft --verify-tag");
    if with_notes {
        cmd.push_str(" --notes-file notes.md");
    }
    cmd
}

fn git_output(
    env: &Env,
    workspace: Option<&OsString>,
    args: &[&str],
) -> Result<String, GithubError> {
    let dir = workspace.map_or_else(|| PathBuf::from("."), PathBuf::from);
    let mut git = capture::git(&dir);
    if let Some(program) = which_on_path(env, "git") {
        git = std::process::Command::new(program);
        let _: &mut std::process::Command = git.current_dir(&dir);
    }
    if let Some(path) = env.var_os("PATH") {
        let _: &mut std::process::Command = git.env("PATH", path);
    }
    let out =
        capture::run_checked(git.args(args), capture::DEFAULT_TIMEOUT).map_err(GithubError::Git)?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub(crate) fn resolve_tag(
    env: &Env,
    tag: &str,
    workspace: Option<&OsString>,
) -> Result<String, GithubError> {
    if tag != "current" {
        return Ok(tag.to_owned());
    }
    let out = git_output(
        env,
        workspace,
        &["tag", "--points-at", "HEAD", "--sort=-v:refname"],
    )?;
    out.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
        .ok_or(GithubError::NoTagAtHead)
}

pub(crate) fn commit_notes(
    env: &Env,
    tag: &str,
    diff_paths: &[String],
    workspace: Option<&OsString>,
    notes_limit: usize,
) -> Result<String, GithubError> {
    let previous = git_output(
        env,
        workspace,
        &[
            "describe",
            "--tags",
            "--abbrev=0",
            "--match",
            "v[0-9]*",
            &format!("{tag}^"),
        ],
    )
    .ok()
    .map(|out| out.trim().to_owned())
    .filter(|out| !out.is_empty());
    let range = match previous {
        Some(ref previous_inner) => format!("{previous_inner}..{tag}"),
        None => tag.to_owned(),
    };
    let log = git_output(
        env,
        workspace,
        &["log", "--format=%H%x00%s%x00%b%x1e", &range],
    )?;
    let commits = conventional::parse(&log);
    let mut notes = conventional::notes(&commits, conventional::DEFAULT_GROUPS);
    if !diff_paths.is_empty() {
        let base = match previous.as_deref() {
            Some(previous_next) => previous_next.to_owned(),
            None => git_output(env, workspace, &["hash-object", "-t", "tree", "--stdin"])?
                .trim()
                .to_owned(),
        };
        let mut args = vec!["diff", base.as_str(), tag, "--"];
        args.extend(diff_paths.iter().map(String::as_str));
        let diff = git_output(env, workspace, &args)?;
        let section = diff_section(diff_paths, previous.as_deref(), &diff);
        if notes.len() + section.len() <= notes_limit {
            notes.push_str(&section);
        } else {
            let command = diff_command(diff_paths, &base, tag);
            notes = cut_to(&notes, notes_limit.saturating_sub(command.len()), &range);
            notes.push_str(&command);
        }
        return Ok(notes);
    }
    Ok(cut_to(&notes, notes_limit, &range))
}

fn cut_to(notes: &str, notes_limit: usize, range: &str) -> String {
    if notes.len() <= notes_limit {
        return notes.to_owned();
    }
    let tail = format!(
        "\nThe list is too long for the release notes. Run:\n\n```sh\ngit log {range}\n```\n"
    );
    let mut kept = String::new();
    for line in notes.split_inclusive('\n') {
        if kept.len() + line.len() + tail.len() > notes_limit {
            break;
        }
        kept.push_str(line);
    }
    kept.push_str(&tail);
    kept
}

fn changes_heading(paths: &[String]) -> String {
    let names = paths
        .iter()
        .map(|path| format!("`{path}`"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("\n## Changes in {names}\n\n")
}

fn diff_command(paths: &[String], base: &str, tag: &str) -> String {
    format!(
        "{}The diff is too long for the release notes. Run:\n\n```sh\ngit diff {base} {tag} -- {}\n```\n",
        changes_heading(paths),
        paths.join(" ")
    )
}

fn diff_section(paths: &[String], previous: Option<&str>, diff: &str) -> String {
    let mut section = changes_heading(paths);
    if diff.trim().is_empty() {
        let since = previous.unwrap_or("the start");
        writeln!(section, "No changes since {since}.").unwrap_or_default();
        return section;
    }
    match previous {
        Some(previous_owned) => {
            writeln!(section, "Diff since {previous_owned}:\n").unwrap_or_default();
        }
        None => section.push_str("First release: the full content.\n\n"),
    }
    let longest = diff.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    write!(section, "{fence}diff\n{}", diff.trim_end()).unwrap_or_default();
    writeln!(section, "\n{fence}").unwrap_or_default();
    section
}

fn by_asset_name(srcs: &[PathBuf]) -> Vec<&PathBuf> {
    let mut sorted: Vec<&PathBuf> = srcs.iter().collect();
    sorted.sort_by_key(|&src| (src.file_name(), src));
    sorted
}

fn github_asset_bases(srcs: &[&PathBuf]) -> io::Result<Vec<String>> {
    let mut seen: HashMap<String, &Path> = HashMap::new();
    let mut bases = Vec::new();
    for src in srcs {
        let base = basename(src)?;
        if let Some(first) = seen.get(&base) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "assets {} and {} share the asset name '{base}'",
                    first.display(),
                    src.display()
                ),
            ));
        }
        let _unused1 = seen.insert(base.clone(), src.as_path());
        bases.push(base);
    }
    Ok(bases)
}

fn github_asset_lines(sorted: &[&PathBuf], bases: &[String]) -> io::Result<Vec<String>> {
    let mut lines = Vec::new();
    for (src, base) in sorted.iter().zip(bases) {
        lines.push(format!(
            "  asset: {base} sha256:{}",
            dx_digest::sha256_file_hex(src)?
        ));
    }
    Ok(lines)
}

#[cfg(test)]
pub(crate) fn github_build_staging(
    asset_srcs: &[PathBuf],
    outdir: &Path,
    deploy_name: &str,
    tag: &str,
) -> io::Result<PathBuf> {
    github_build_staging_with_notes(asset_srcs, outdir, deploy_name, tag, None)
}

pub(crate) fn github_build_staging_with_notes(
    asset_srcs: &[PathBuf],
    outdir: &Path,
    deploy_name: &str,
    tag: &str,
    notes: Option<&str>,
) -> io::Result<PathBuf> {
    let sorted = by_asset_name(asset_srcs);
    let bases = github_asset_bases(&sorted)?;
    let staging = outdir.join(format!("{deploy_name}-release"));
    fs::create_dir_all(&staging)?;
    let mut lines = vec![String::from("# would-run manifest for github_deploy")];
    for (src, base) in sorted.iter().zip(&bases) {
        let dest = staging.join(base);
        let digest = copy_verified(src, &dest)?;
        lines.push(format!("asset-sha256: {digest}  {base}"));
    }
    if let Some(notes_next) = notes {
        fs::write(staging.join("notes.md"), notes_next.as_bytes())?;
    }
    lines.push(release_command(tag, &bases, notes.is_some()));
    fs::write(staging.join("would-run.txt"), lines.join("\n").as_bytes())?;
    Ok(staging)
}

fn previous_release(
    env: &Env,
    gh: &Path,
    workspace: Option<OsString>,
) -> Result<(String, Vec<(String, u64)>), GithubError> {
    let mut cmd = scrubbed_command(env, gh, &[PUBLISH_CHILD_ENV_KEEP, GH_CHILD_ENV_EXTRA], &[]);
    let _unused1 = cmd.args([
        "release",
        "view",
        "--json",
        "tagName,assets",
        "--jq",
        PREVIOUS_RELEASE_JQ,
    ]);
    if let Some(dir) = workspace {
        let _unused2 = cmd.current_dir(dir);
    }
    let out = run_publish(&mut cmd).map_err(GithubError::Gh)?;
    if !out.success() {
        return Err(GithubError::GhFailed(exit_text(&out)));
    }
    let mut tag = None;
    let mut assets = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        match *line.split('\t').collect::<Vec<_>>().as_slice() {
            ["tag", value] => tag = Some(value.to_owned()),
            ["asset", name, size] => {
                let size_next = size.parse().map_err(|source| GithubError::AssetSize {
                    name: name.to_owned(),
                    source,
                })?;
                assets.push((name.to_owned(), size_next));
            }
            _ => return Err(GithubError::UnexpectedGhOutput(line.to_owned())),
        }
    }
    let tag_checked = tag.ok_or(GithubError::NoRelease)?;
    Ok((tag_checked, assets))
}

fn previous_release_lines(env: &Env, gh: Option<&Path>, bases: &[String]) -> Vec<String> {
    let Some(gh_2) = gh else {
        return vec!["  previous release: unavailable (no pinned gh)".to_owned()];
    };
    let workspace = env
        .var_os("BUILD_WORKSPACE_DIRECTORY")
        .filter(|dir| !dir.is_empty())
        .map(OsStr::to_os_string);
    let (tag, assets) = match previous_release(env, gh_2, workspace) {
        Ok(found) => found,
        Err(reason) => return vec![format!("  previous release: unavailable ({reason})")],
    };
    let mut lines = vec![format!("  previous release: {tag}")];
    for base in bases {
        match assets.iter().find(|name_row| {
            let (ref name, _) = **name_row;
            name == base
        }) {
            Some(found) => {
                let (_, ref size) = *found;
                lines.push(format!("  previous asset: {base} {size} bytes in {tag}"));
            }
            None => lines.push(format!("  previous asset: {base} not in {tag}")),
        }
    }
    lines
}

fn sbom_lines(sorted: &[&PathBuf], bases: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    for (src, base) in sorted.iter().zip(bases) {
        if !base.ends_with(".spdx.json") {
            continue;
        }
        let count = dx_sbom::spdx_package_count(src);
        match count {
            Some(count_owned) => lines.push(format!(
                "  sbom: {base} {}",
                counted(count_owned, "package", "packages")
            )),
            None => lines.push(format!("  sbom: {base} is not a readable SPDX document")),
        }
    }
    lines
}

#[cfg(test)]
pub(crate) fn github_main(
    env: &Env,
    asset_rlocs: &[String],
    deploy_name: &str,
    tag: &str,
    argv: &[String],
) -> i32 {
    github_main_with_notes(env, asset_rlocs, deploy_name, tag, &Notes::None, argv)
}

#[cfg(test)]
pub(crate) fn github_main_with_notes(
    env: &Env,
    asset_rlocs: &[String],
    deploy_name: &str,
    tag: &str,
    notes: &Notes,
    argv: &[String],
) -> i32 {
    let go_api = GoApi {
        mode: "off",
        baseline: "registry",
        apidiff_rloc: "",
        go_rloc: "",
        modules: &[],
    };
    let signing = Signing {
        mode: "off",
        cosign_rloc: "",
        cosign_version: "",
        cosign_sha256: "",
    };
    github_main_checked(
        env,
        &ReleaseTarget {
            asset_rlocs,
            deploy_name,
            tag,
        },
        &ReleaseBody {
            notes,
            attestations: &[],
            gh_rloc: "",
        },
        &go_api,
        &signing,
        argv,
    )
}

pub(crate) fn github_main_checked(
    env: &Env,
    target: &ReleaseTarget<'_>,
    body: &ReleaseBody<'_>,
    go_api: &GoApi<'_>,
    signing: &Signing<'_>,
    argv: &[String],
) -> i32 {
    let ReleaseTarget {
        asset_rlocs,
        deploy_name,
        tag,
    } = *target;
    let (notes, attestations) = (body.notes, body.attestations);
    let Some(run) = DeployRun::start(
        env,
        "github_deploy",
        "the release is exactly the artifacts pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let outdir = run.outdir();
    let mut assets = Vec::new();
    for rloc in asset_rlocs {
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        assets.push(path);
    }
    let Some(gh) = run.resolve_optional(body.gh_rloc) else {
        return 1;
    };
    let gh_inner = match gh.map(path::absolute).transpose() {
        Ok(gh_next) => gh_next,
        Err(error) => {
            drop(writeln!(
                io::stderr(),
                "github_deploy: cannot resolve gh: {error}"
            ));
            return 1;
        }
    };
    let sorted = by_asset_name(&assets);
    let bases = match github_asset_bases(&sorted) {
        Ok(bases) => bases,
        Err(error) => {
            drop(writeln!(io::stderr(), "github_deploy: {error}"));
            return 1;
        }
    };
    let workspace = env
        .var_os("BUILD_WORKSPACE_DIRECTORY")
        .filter(|dir| !dir.is_empty())
        .map(OsStr::to_os_string);
    let live = OwnerGate::requested(|key: &str| env.or_empty(key));
    let (tag_text, tag_error) = match resolve_tag(env, tag, workspace.as_ref()) {
        Ok(resolved) => (resolved, None),
        Err(error) if !live => (tag.to_owned(), Some(error)),
        Err(error) => {
            drop(writeln!(io::stderr(), "github_deploy: {error}"));
            return 1;
        }
    };
    let tag_text_ref = tag_text.as_str();
    let section = if attestations.is_empty() {
        None
    } else {
        let names = match attested_names(attestations, &|rloc| run.resolve(rloc)) {
            Ok(names) => names,
            Err(error) => {
                drop(writeln!(io::stderr(), "github_deploy: {error}"));
                return 1;
            }
        };
        let repo = env.or_empty("GITHUB_REPOSITORY");
        if repo.is_empty() && live {
            drop(writeln!(
                io::stderr(),
                "github_deploy: GITHUB_REPOSITORY is not set; the attestation lines need OWNER/REPO"
            ));
            return 1;
        }
        let repo_next = if repo.is_empty() {
            "OWNER/REPO".to_owned()
        } else {
            repo
        };
        Some(attestation_section(&repo_next, &names))
    };
    let notes_limit =
        BODY_LIMIT.saturating_sub(section.as_deref().map_or(0, |text| text.len() + 2));
    let notes_text: Result<Option<String>, GithubError> = match *notes {
        Notes::None => Ok(None),
        Notes::Commits(ref diff) => match tag_error {
            None => {
                commit_notes(env, tag_text_ref, diff, workspace.as_ref(), notes_limit).map(Some)
            }
            Some(error) => Err(error),
        },
        Notes::File(ref rloc) => match run.resolve(rloc) {
            Some(path) => path_io::read_to_string(&path)
                .map(Some)
                .map_err(GithubError::Notes),
            None => return 1,
        },
    };
    if let Ok(Some(ref text)) = notes_text
        && text.chars().count() > notes_limit
    {
        drop(writeln!(
            io::stderr(),
            "github_deploy: the release notes are longer than the {BODY_LIMIT} characters GitHub accepts"
        ));
        return 1;
    }
    let notes_text_ref = notes_text.map(|text| with_attestations(text, section.as_deref()));
    let Some(sign_mode) = SignMode::parse(signing.mode) else {
        drop(writeln!(
            io::stderr(),
            "github_deploy: invalid sign '{}'",
            signing.mode
        ));
        return 1;
    };
    let attached_crates = match attached_crates(attestations, &|rloc| run.resolve(rloc)) {
        Ok(crates) => crates,
        Err(error) => {
            drop(writeln!(io::stderr(), "github_deploy: {error}"));
            return 1;
        }
    };
    let identity = match plan_identity(sign_mode, &|key: &str| env.or_empty(key)) {
        Ok(identity) => identity,
        Err(error) if live => {
            drop(writeln!(io::stderr(), "github_deploy: {error}"));
            return 1;
        }
        Err(error) => {
            drop(writeln!(
                io::stdout(),
                "github_deploy: {error}; a live run would fail"
            ));
            None
        }
    };
    let mode = ApiCheckMode::parse(go_api.mode);
    let (Some(mode_next), Some(baseline)) = (mode, Baseline::parse(go_api.baseline)) else {
        drop(writeln!(
            io::stderr(),
            "github_deploy: invalid api_compat '{}' or api_baseline '{}'",
            go_api.mode,
            go_api.baseline
        ));
        return 1;
    };
    if mode_next != ApiCheckMode::Off {
        let root = workspace
            .clone()
            .map_or_else(|| PathBuf::from("."), PathBuf::from);
        let outcomes = if go_api.apidiff_rloc.is_empty() || go_api.go_rloc.is_empty() {
            Ok(vec![Outcome::Skipped(
                "apidiff or go is not available".to_owned(),
            )])
        } else {
            let (Some(apidiff), Some(go)) = (
                run.resolve(go_api.apidiff_rloc),
                run.resolve(go_api.go_rloc),
            ) else {
                return 1;
            };
            go_api::go_api_check(
                env,
                (&apidiff, Some(&go)),
                &root,
                go_api.modules,
                tag_text_ref,
                baseline,
            )
            .map_err(|error| error.to_string())
        };
        let concluded = outcomes.and_then(|outcomes_next| {
            outcomes_next
                .into_iter()
                .map(|outcome| {
                    conclude("github_deploy", mode_next, tag_text_ref, outcome)
                        .map_err(|error| error.to_string())
                })
                .fold(Ok(()), Result::and)
        });
        if let Err(message) = concluded {
            drop(writeln!(io::stderr(), "{message}"));
            return 1;
        }
    }
    if live {
        let release_tag = tag_text_ref;
        let notes_text_next = match notes_text_ref {
            Ok(text) => text,
            Err(error) => {
                drop(writeln!(io::stderr(), "github_deploy: {error}"));
                return 1;
            }
        };
        if let Some(error) = placeholder_refusal("github_deploy", release_tag) {
            drop(writeln!(io::stderr(), "{error}"));
            return 1;
        }
        if let Some(error) = GITHUB_GATE.refusal(|key: &str| env.or_empty(key)) {
            drop(writeln!(io::stderr(), "{error}"));
            return 1;
        }
        let Some(gh_ref) = gh_inner.as_deref() else {
            drop(writeln!(
                io::stderr(),
                "github_deploy: the deploy config pins no gh"
            ));
            return 1;
        };
        let mut assets_owned = assets.clone();
        for attached in &attached_crates {
            match crates::fetch_published_crate(
                crates::CRATES_INDEX,
                crates::CRATES_DL,
                &attached.name,
                &attached.version,
                &attached.files,
                &outdir.join("crates"),
            ) {
                Ok(path) => assets_owned.push(path),
                Err(error) => {
                    drop(writeln!(io::stderr(), "github_deploy: {error}"));
                    return 1;
                }
            }
        }
        let sorted_path = by_asset_name(&assets_owned);
        let bases_inner = match github_asset_bases(&sorted_path) {
            Ok(bases_next) => bases_next,
            Err(error) => {
                drop(writeln!(io::stderr(), "github_deploy: {error}"));
                return 1;
            }
        };
        let asset_lines = match github_asset_lines(&sorted_path, &bases_inner) {
            Ok(lines) => lines,
            Err(error) => {
                drop(writeln!(io::stderr(), "github_deploy: {error}"));
                return 1;
            }
        };
        let bundles = match identity {
            Some(ref identity_inner) => {
                let Some(cosign) = run.resolve(signing.cosign_rloc) else {
                    return 1;
                };
                let pin = CosignPin {
                    path: &cosign.to_string_lossy(),
                    version: signing.cosign_version,
                    sha256: signing.cosign_sha256,
                };
                match sign_assets(
                    &pin,
                    identity_inner,
                    &assets_owned,
                    &outdir.join("signatures"),
                ) {
                    Ok(bundles) => bundles,
                    Err(error) => {
                        drop(writeln!(io::stderr(), "github_deploy: {error}"));
                        return 1;
                    }
                }
            }
            None => Vec::new(),
        };
        let mut cmd = scrubbed_command(
            env,
            gh_ref,
            &[PUBLISH_CHILD_ENV_KEEP, GH_CHILD_ENV_EXTRA],
            &[],
        );
        let _unused1 = cmd.arg("release").arg("create").arg(release_tag);
        for bundle in &bundles {
            let _unused2 = match path::absolute(bundle) {
                Ok(path) => cmd.arg(path),
                Err(error) => {
                    drop(writeln!(
                        io::stderr(),
                        "github_deploy: cannot resolve {}: {error}",
                        bundle.display()
                    ));
                    return 1;
                }
            };
        }
        for src in &assets_owned {
            let _unused3 = match path::absolute(src) {
                Ok(path) => cmd.arg(path),
                Err(error) => {
                    drop(writeln!(
                        io::stderr(),
                        "github_deploy: cannot resolve {}: {error}",
                        src.display()
                    ));
                    return 1;
                }
            };
        }
        let _unused4 = cmd.arg("--draft").arg("--verify-tag");
        if let Some(ref text) = notes_text_next {
            let file = outdir.join("notes.md");
            if let Err(error) = fs::create_dir_all(outdir).and_then(|()| fs::write(&file, text)) {
                drop(writeln!(
                    io::stderr(),
                    "github_deploy: cannot write {}: {error}",
                    file.display()
                ));
                return 1;
            }
            let _unused5 = cmd
                .arg("--notes-file")
                .arg(path::absolute(&file).unwrap_or(file));
        }
        if let Some(workspace_next) = workspace {
            let _unused6 = cmd.current_dir(workspace_next);
        }
        match run_publish(&mut cmd) {
            Ok(out) if out.success() => {
                print!("{}", out.stdout_text());
                eprint!("{}", String::from_utf8_lossy(&out.stderr));
                drop(writeln!(
                    io::stdout(),
                    "github_deploy: published draft {release_tag}"
                ));
                for line in asset_lines {
                    drop(writeln!(io::stdout(), "{line}"));
                }
                return 0;
            }
            Ok(out) => {
                print!("{}", out.stdout_text());
                eprint!("{}", String::from_utf8_lossy(&out.stderr));
                drop(writeln!(
                    io::stderr(),
                    "github_deploy: gh failed with {}",
                    exit_text(&out)
                ));
                return 1;
            }
            Err(error) => {
                drop(writeln!(io::stderr(), "github_deploy: {error}"));
                return 1;
            }
        }
    }
    let attached = notes_text_ref
        .as_ref()
        .ok()
        .and_then(|text| text.as_deref());
    match github_build_staging_with_notes(&assets, outdir, deploy_name, tag_text_ref, attached) {
        Ok(staging) => {
            drop(writeln!(
                io::stdout(),
                "github_deploy: staged draft release, publishing nothing:"
            ));
            drop(writeln!(io::stdout(), "  tag: {tag_text_ref}"));
            for (src, base) in sorted.iter().zip(&bases) {
                drop(writeln!(
                    io::stdout(),
                    "  asset: {base} ({})",
                    src.display()
                ));
            }
            for line in attached_crate_lines(&attached_crates) {
                drop(writeln!(io::stdout(), "{line}"));
            }
            for line in sbom_lines(&sorted, &bases) {
                drop(writeln!(io::stdout(), "{line}"));
            }
            match identity {
                Some(ref identity_next) => {
                    drop(writeln!(
                        io::stdout(),
                        "  sign: {}",
                        identity_next.describe()
                    ));
                    for base in &bases {
                        drop(writeln!(io::stdout(), "  signature: {}", bundle_name(base)));
                    }
                }
                None => drop(writeln!(io::stdout(), "  sign: none ({})", signing.mode)),
            }
            drop(writeln!(
                io::stdout(),
                "  command: {}",
                release_command(tag_text_ref, &bases, attached.is_some())
            ));
            match notes_text_ref {
                Ok(Some(ref text)) => {
                    drop(writeln!(io::stdout(), "  notes:"));
                    for line in text.lines() {
                        drop(writeln!(io::stdout(), "    {line}"));
                    }
                }
                Ok(None) => {}
                Err(ref reason) => {
                    drop(writeln!(io::stdout(), "  notes: unavailable ({reason})"));
                    for line in section.iter().flat_map(|text| text.lines()) {
                        drop(writeln!(io::stdout(), "    {line}"));
                    }
                }
            }
            drop(writeln!(io::stdout(), "  staging: {}", staging.display()));
            drop(writeln!(
                io::stdout(),
                "  manifest: {}",
                staging.join("would-run.txt").display()
            ));
            for line in previous_release_lines(env, gh_inner.as_deref(), &bases) {
                drop(writeln!(io::stdout(), "{line}"));
            }
            0
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "github_deploy: {error}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::tempfile_stage_dir;
    use crate::test_support::*;
    use core::slice;

    #[test]
    fn github_staging_writes_manifest() {
        let scratch = scratch_dir();
        let asset = scratch.path().join("release_demo.tar.gz");
        fs::write(&asset, b"asset-bytes-v1").expect("write asset");
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        let staging = github_build_staging(
            slice::from_ref(&asset),
            &outdir,
            "github_demo",
            "v0.0.0-dryrun",
        )
        .expect("staging");
        assert!(staging.join("release_demo.tar.gz").is_file());
        assert!(staging.join("would-run.txt").is_file());
        assert!(github_release_command("v1", &["a".to_owned()]).contains("gh release create v1 a"));
    }

    #[test]
    fn assets_are_ordered_by_name_whatever_directory_holds_them() {
        let assets = ["b/a.txt", "a/b.txt", "a/a.txt"].map(PathBuf::from);
        assert_eq!(
            by_asset_name(&assets),
            ["a/a.txt", "b/a.txt", "a/b.txt"]
                .map(PathBuf::from)
                .each_ref()
        );
    }

    #[test]
    fn a_breaking_go_api_change_stops_a_live_release_below_a_major_bump() {
        for (mode, tag, code) in [
            ("fail", "v1.3.0", 1),
            ("fail", "v2.0.0", 0),
            ("warn", "v1.3.0", 0),
        ] {
            let scratch = scratch_dir();
            let repo = scratch.path().join("repo");
            let runfiles = scratch.path().join("runfiles");
            drop(dx_testing::write_at(
                &repo,
                dx_ecosystems::Ecosystem::Go.manifest_name(),
                "module example.com/lib\n\ngo 1.22\n",
            ));
            drop(dx_testing::write_at(&repo, "lib.go", "package lib\n"));
            fs::create_dir_all(&runfiles).expect("dir");
            dx_test_git::init_main(&repo, &repo);
            dx_test_git::commit_all(&repo, &repo, "x");
            dx_test_git::tag(&repo, &repo, "v1.2.0");
            fs::write(runfiles.join("asset.tar.gz"), b"asset").expect("asset");
            let apidiff_rloc = dx_path::host::host_filename("apidiff");
            let succeed_rloc = dx_path::host::host_filename("succeed");
            let record_rloc = dx_path::host::host_filename("record-0");
            for tool in ["apidiff", "succeed", "record-0"] {
                drop(stub_tool(&runfiles, tool));
            }
            let marker = runfiles.join("args");
            let gh_log = runfiles.join("args.txt");
            let outdir = tempfile_stage_dir("dx-deploy-gh-").expect("outdir");
            let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
            let repo_dir = repo.display().to_string();
            let go_api = GoApi {
                mode,
                baseline: "git",
                apidiff_rloc: &apidiff_rloc,
                go_rloc: &succeed_rloc,
                modules: &[],
            };
            let env = fake_env(&[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("BUILD_WORKSPACE_DIRECTORY", Some(repo_dir.as_str())),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("GITHUB_TOKEN", Some("fake")),
                ("GH_TOKEN", Some("fake")),
                ("GITHUB_PUBLISH_APPROVED", Some("1")),
            ]);
            let got = github_main_checked(
                &env,
                &ReleaseTarget {
                    asset_rlocs: &["asset.tar.gz".to_owned()],
                    deploy_name: "demo",
                    tag,
                },
                &ReleaseBody {
                    notes: &Notes::None,
                    attestations: &[],
                    gh_rloc: &record_rloc,
                },
                &go_api,
                &Signing {
                    mode: "off",
                    cosign_rloc: "",
                    cosign_version: "",
                    cosign_sha256: "",
                },
                &argv,
            );
            assert_eq!(got, code, "{mode} {tag}");
            assert!(marker.exists(), "the live run skipped the check");
            assert_eq!(gh_log.exists(), code == 0, "{mode} {tag}");
        }
    }

    #[test]
    fn github_staging_without_artifacts_holds_only_the_manifest() {
        let scratch = scratch_dir();
        let outdir = scratch.path().join("out");
        fs::create_dir_all(&outdir).expect("outdir");
        let staging = github_build_staging(&[], &outdir, "github_draft", "v1").expect("staging");
        let names: Vec<_> = fs::read_dir(&staging)
            .expect("staging dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(names, ["would-run.txt"]);
        let manifest = fs::read_to_string(staging.join("would-run.txt")).expect("manifest");
        assert!(manifest.ends_with("gh release create v1 --draft --verify-tag"));
    }

    #[test]
    fn github_staging_rejects_duplicate_basename() {
        let scratch = scratch_dir();
        let first = scratch.path().join("a").join("app.tar.gz");
        let second = scratch.path().join("b").join("app.tar.gz");
        for (path, bytes) in [(&first, b"linux-bytes"), (&second, b"macos-bytes")] {
            fs::create_dir_all(path.parent().expect("parent")).expect("asset dir");
            fs::write(path, bytes).expect("write asset");
        }
        let outdir = scratch.path().join("out");
        let error = github_build_staging(
            &[second.clone(), first.clone()],
            &outdir,
            "github_dup",
            "v0.0.0-dryrun",
        )
        .expect_err("duplicate basename must fail");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        let message = error.to_string();
        assert!(message.contains(&first.display().to_string()), "{message}");
        assert!(message.contains(&second.display().to_string()), "{message}");
        assert!(
            message.contains("share the asset name 'app.tar.gz'"),
            "{message}"
        );
        assert!(!outdir.join("github_dup-release").exists());
    }

    #[test]
    fn github_live_run_calls_gh_with_tag_and_absolute_assets() {
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        fs::write(runfiles.join("b.tar.gz"), b"bee").expect("write b");
        fs::write(runfiles.join("a.tar.gz"), b"ay").expect("write a");
        drop(stub_tool(&runfiles, "append-0"));
        let log = runfiles.join("args.txt");
        let gh_rloc = dx_path::host::host_filename("append-0");
        let outdir = scratch.path().join("out");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let rlocs = ["b.tar.gz".to_owned(), "a.tar.gz".to_owned()];
        let env = fake_env(&[
            ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
            ("DX_DEPLOY_LIVE", Some("1")),
            ("GITHUB_PUBLISH_APPROVED", Some("1")),
        ]);
        let code = github_main_checked(
            &env,
            &ReleaseTarget {
                asset_rlocs: &rlocs,
                deploy_name: "demo",
                tag: "v1.2.3",
            },
            &ReleaseBody {
                notes: &Notes::None,
                attestations: &[],
                gh_rloc: &gh_rloc,
            },
            &GoApi {
                mode: "off",
                baseline: "registry",
                apidiff_rloc: "",
                go_rloc: "",
                modules: &[],
            },
            &Signing {
                mode: "off",
                cosign_rloc: "",
                cosign_version: "",
                cosign_sha256: "",
            },
            &argv,
        );
        assert_eq!(code, 0i32);
        let logged = fs::read_to_string(&log).expect("gh log");
        let calls: Vec<&str> = logged.lines().collect();
        let first = runfiles.join("a.tar.gz").display().to_string();
        let second = runfiles.join("b.tar.gz").display().to_string();
        let want = [
            "release",
            "create",
            "v1.2.3",
            &second,
            &first,
            "--draft",
            "--verify-tag",
        ];
        assert_eq!(calls, want);
    }

    #[cfg(unix)]
    #[test]
    fn live_run_creates_the_release_only_when_every_gate_passes() {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let gh = dir.join("gh");
        logging_script(&gh, "exit 0");
        for asset in ["a/app.tar.gz", "b/app.tar.gz"] {
            drop(dx_testing::write_at(dir, asset, asset));
        }
        let argv = ["prog".to_owned(), dx_testing::path_text(&dir.join("out"))];
        let launch = |tag: &str, assets: &[&str], gh_rloc: &str, env: &Env| {
            github_main_checked(
                env,
                &ReleaseTarget {
                    asset_rlocs: &assets
                        .iter()
                        .copied()
                        .map(str::to_owned)
                        .collect::<Vec<_>>(),
                    deploy_name: "demo",
                    tag,
                },
                &ReleaseBody {
                    notes: &Notes::None,
                    attestations: &[],
                    gh_rloc,
                },
                &GoApi {
                    mode: "off",
                    baseline: "registry",
                    apidiff_rloc: "",
                    go_rloc: "",
                    modules: &[],
                },
                &Signing {
                    mode: "off",
                    cosign_rloc: "",
                    cosign_version: "",
                    cosign_sha256: "",
                },
                &argv,
            )
        };
        let one = ["a/app.tar.gz"];
        let approved = [("GITHUB_PUBLISH_APPROVED", "1")];
        let calls =
            calls_once_approved(&gh, dir, &approved, |env| launch("v1.2.3", &one, "gh", env));
        assert_eq!(calls.len(), 1, "{calls:?}");
        let env = live_env(dir, dir, &approved);
        for (name, tag, assets, gh_rloc) in [
            ("placeholder tag", "v0.0.0-dryrun", &one[..], "gh"),
            (
                "same asset name twice",
                "v1.2.3",
                &["a/app.tar.gz", "b/app.tar.gz"],
                "gh",
            ),
            ("no pinned gh", "v1.2.3", &one, ""),
        ] {
            assert_eq!(launch(tag, assets, gh_rloc, &env), 1, "{name}");
            assert_eq!(script_calls(&gh), calls, "{name}");
        }
        logging_script(&gh, "exit 1");
        assert_eq!(launch("v1.2.3", &one, "gh", &env), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_signed_release_uploads_each_bundle_and_a_failed_signature_uploads_nothing() {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let assets = ["a.tar.gz", "b.tar.gz"];
        for asset in assets {
            drop(dx_testing::write_at(dir, asset, asset));
        }
        for (cosign, body, code) in [("signs", "exit 0", 0), ("fails", "[ $1 = version ]", 1)] {
            let gh_rloc = format!("gh-{cosign}");
            let gh = dir.join(&gh_rloc);
            logging_script(&gh, "exit 0");
            let cosign_path = dir.join(cosign);
            logging_script(&cosign_path, &format!("echo 'GitVersion: v9.8.7'\n{body}"));
            let sha256 = dx_digest::sha256_file_hex(&cosign_path).expect("hash");
            let out = dir.join(format!("out-{cosign}"));
            let env = live_env(
                dir,
                dir,
                &[("GITHUB_PUBLISH_APPROVED", "1"), ("COSIGN_KEY", "k")],
            );
            let got = github_main_checked(
                &env,
                &ReleaseTarget {
                    asset_rlocs: &assets.map(str::to_owned),
                    deploy_name: "demo",
                    tag: "v1.2.3",
                },
                &ReleaseBody {
                    notes: &Notes::None,
                    attestations: &[],
                    gh_rloc: &gh_rloc,
                },
                &GoApi {
                    mode: "off",
                    baseline: "registry",
                    apidiff_rloc: "",
                    go_rloc: "",
                    modules: &[],
                },
                &Signing {
                    mode: "required",
                    cosign_rloc: cosign,
                    cosign_version: "v9.8.7",
                    cosign_sha256: &sha256,
                },
                &["prog".to_owned(), dx_testing::path_text(&out)],
            );
            assert_eq!(got, code, "{cosign}");
            let bundle = |asset: &str| out.join("signatures").join(bundle_name(asset));
            let uploads: Vec<String> = assets
                .iter()
                .map(|asset| bundle(asset))
                .chain(assets.iter().map(|asset| dir.join(asset)))
                .map(|path| dx_testing::path_text(&path))
                .collect();
            let create = format!(
                "release create v1.2.3 {} --draft --verify-tag",
                uploads.join(" ")
            );
            let want: &[String] = if code == 0 { &[create] } else { &[] };
            assert_eq!(script_calls(&gh), want, "{cosign}");
        }
    }

    #[test]
    fn github_asset_lines_name_each_asset_with_its_sha256() {
        let scratch = scratch_dir();
        let first = scratch.path().join("a.tar.gz");
        fs::write(&first, b"ay").expect("write a");
        let lines = github_asset_lines(&[&first], &["a.tar.gz".to_owned()]).expect("lines");
        let digest = dx_digest::sha256_file_hex(&first).expect("digest");
        assert_eq!(lines, [format!("  asset: a.tar.gz sha256:{digest}")]);
    }

    #[test]
    fn sbom_lines_count_packages_of_spdx_assets_only() {
        let scratch = scratch_dir();
        let sbom = scratch.path().join("a.spdx.json");
        let bad = scratch.path().join("b.spdx.json");
        let other = scratch.path().join("c.tar.gz");
        fs::write(&sbom, br#"{"packages":[{"name":"a"},{"name":"b"}]}"#).expect("write");
        fs::write(&bad, b"nope").expect("write");
        fs::write(&other, b"x").expect("write");
        let bases = ["a.spdx.json", "b.spdx.json", "c.tar.gz"].map(str::to_owned);
        let lines = sbom_lines(&[&sbom, &bad, &other], &bases);
        assert_eq!(
            lines,
            [
                "  sbom: a.spdx.json 2 packages",
                "  sbom: b.spdx.json is not a readable SPDX document",
            ]
        );
    }

    #[test]
    fn github_dry_run_reports_previous_release_asset_sizes() {
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fs::create_dir_all(&bin).expect("bin");
        let gh = stub_tool(&bin, "gh-previous-release");
        let bases = ["app.tar.gz".to_owned(), "new.tar.gz".to_owned()];
        let env = fake_env(&[("PATH", Some(bin.to_string_lossy().as_ref()))]);
        let lines = previous_release_lines(&env, Some(&gh), &bases);
        assert_eq!(
            lines,
            [
                "  previous release: v1.2.2",
                "  previous asset: app.tar.gz 1234 bytes in v1.2.2",
                "  previous asset: new.tar.gz not in v1.2.2",
            ]
        );
    }

    #[test]
    fn github_dry_run_says_when_previous_release_is_unavailable() {
        let scratch = scratch_dir();
        let env = Env::default();
        let lines = previous_release_lines(
            &env,
            Some(&scratch.path().join("missing-gh")),
            &["app.tar.gz".to_owned()],
        );
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with("  previous release: unavailable ("),
            "{lines:?}"
        );
    }

    fn fake_git(bin: &Path) {
        fs::create_dir_all(bin).expect("bin");
        drop(stub_tool(bin, "git"));
    }

    #[test]
    fn current_tag_and_commit_notes_come_from_git() {
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fake_git(&bin);
        let (tag, notes) = {
            let env = fake_env(&[("PATH", Some(bin.to_string_lossy().as_ref()))]);
            let tag = resolve_tag(&env, "current", None).expect("tag");
            (
                tag.clone(),
                commit_notes(&env, &tag, &[], None, BODY_LIMIT).expect("notes"),
            )
        };
        assert_eq!(tag, "v1.1.0");
        assert!(
            notes.contains("## Features\n\n- **cli**: add init (aaaaaaa)"),
            "{notes}"
        );
        assert!(
            notes.contains("## Fixes\n\n- stop crash (bbbbbbb)\n- second (ccccccc)"),
            "{notes}"
        );
        assert_eq!(
            resolve_tag(&Env::default(), "v2", None).ok().as_deref(),
            Some("v2")
        );
    }

    #[test]
    fn commit_notes_end_with_the_diff_since_the_previous_tag() {
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fake_git(&bin);
        let env = fake_env(&[("PATH", Some(bin.to_string_lossy().as_ref()))]);
        let notes =
            commit_notes(&env, "v1.1.0", &["api/".to_owned()], None, BODY_LIMIT).expect("notes");
        assert!(notes.contains("## Fixes"), "{notes}");
        assert!(
            notes.ends_with(
                "\n## Changes in `api/`\n\nDiff since v1.0.0:\n\n```diff\n--- a/api/cli.json\n+++ b/api/cli.json\n-old\n+new\n```\n"
            ),
            "{notes}"
        );
    }

    #[test]
    fn a_diff_past_the_body_limit_becomes_a_git_diff_command() {
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fake_git(&bin);
        let env = fake_env(&[("PATH", Some(bin.to_string_lossy().as_ref()))]);
        let notes =
            commit_notes(&env, "v1.1.0", &["big/".to_owned()], None, BODY_LIMIT).expect("notes");
        assert!(notes.len() <= BODY_LIMIT, "{}", notes.len());
        assert!(
            notes.ends_with("git diff v1.0.0 v1.1.0 -- big/\n```\n"),
            "{notes}"
        );
    }

    #[test]
    fn commit_notes_past_the_room_end_with_a_git_log_command() {
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fake_git(&bin);
        let env = fake_env(&[("PATH", Some(bin.to_string_lossy().as_ref()))]);
        let full = commit_notes(&env, "v1.1.0", &[], None, BODY_LIMIT).expect("notes");
        let notes_limit = full.len() - 1;
        let notes = commit_notes(&env, "v1.1.0", &[], None, notes_limit).expect("notes");
        assert!(notes.len() <= notes_limit, "{notes}");
        assert!(notes.ends_with("git log v1.0.0..v1.1.0\n```\n"), "{notes}");
    }

    #[test]
    fn diff_section_shows_the_full_content_on_the_first_release() {
        let paths = ["api/".to_owned()];
        assert_eq!(
            diff_section(&paths, None, "+++ b/api/cli.json\n+{}\n"),
            "\n## Changes in `api/`\n\nFirst release: the full content.\n\n```diff\n+++ b/api/cli.json\n+{}\n```\n"
        );
    }

    #[test]
    fn diff_command_names_the_range_and_paths() {
        let paths = ["api/".to_owned(), "docs/".to_owned()];
        assert_eq!(
            diff_command(&paths, "v1.0.0", "v1.1.0"),
            "\n## Changes in `api/`, `docs/`\n\nThe diff is too long for the release notes. Run:\n\n```sh\ngit diff v1.0.0 v1.1.0 -- api/ docs/\n```\n"
        );
    }

    #[test]
    fn diff_section_says_when_nothing_changed() {
        let paths = ["api/".to_owned(), "docs/".to_owned()];
        assert_eq!(
            diff_section(&paths, Some("v1.0.0"), "\n"),
            "\n## Changes in `api/`, `docs/`\n\nNo changes since v1.0.0.\n"
        );
    }

    #[test]
    fn diff_section_fence_outgrows_backticks_in_the_diff() {
        let section = diff_section(&["api/".to_owned()], Some("v1"), "+```\n+````x\n");
        assert!(
            section.ends_with("`````diff\n+```\n+````x\n`````\n"),
            "{section}"
        );
    }

    #[test]
    fn github_dry_run_stages_the_commit_notes() {
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fake_git(&bin);
        let outdir = scratch.path().join("out");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let env = fake_env(&[("PATH", Some(bin.to_string_lossy().as_ref()))]);
        let code = github_main_with_notes(
            &env,
            &[],
            "demo",
            "current",
            &Notes::Commits(Vec::new()),
            &argv,
        );
        assert_eq!(code, 0i32);
        let staging = outdir.join("demo-release");
        let notes = fs::read_to_string(staging.join("notes.md")).expect("notes");
        assert!(notes.contains("## Features"), "{notes}");
        assert!(notes.contains("## Fixes"), "{notes}");
        let manifest = fs::read_to_string(staging.join("would-run.txt")).expect("manifest");
        assert!(
            manifest
                .ends_with("gh release create v1.1.0 --draft --verify-tag --notes-file notes.md"),
            "{manifest}"
        );
    }
}

#[cfg(test)]
mod attestation_tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn attestation_section_has_one_verify_line_per_artifact() {
        let names = vec!["demo-1.0.0.crate".to_owned(), "demo-1.0.0.jar".to_owned()];
        assert_eq!(
            attestation_section("acme/demo", &names),
            "## Attestations\n\n```sh\ngh attestation verify demo-1.0.0.crate -R acme/demo --signer-workflow devhusdk/rules_dx/.github/workflows/reusable-release.yml\ngh attestation verify demo-1.0.0.jar -R acme/demo --signer-workflow devhusdk/rules_dx/.github/workflows/reusable-release.yml\n```\n"
        );
    }

    #[test]
    fn attestations_follow_the_notes() {
        assert_eq!(
            with_attestations(Some("x".to_owned()), None),
            Some("x".to_owned())
        );
        assert_eq!(with_attestations(None, Some("s\n")), Some("s\n".to_owned()));
        assert_eq!(
            with_attestations(Some("## Features\n\n- a\n".to_owned()), Some("s\n")),
            Some("## Features\n\n- a\n\ns\n".to_owned())
        );
    }

    #[test]
    fn github_dry_run_release_body_lists_each_registry_artifact() {
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        let manifest = format!("crate/{}", dx_ecosystems::Ecosystem::Cargo.manifest_name());
        drop(dx_testing::write_at(
            &runfiles,
            &manifest,
            "[package]\nname = \"demo\"\nversion = \"1.2.3\"\nedition = \"2024\"\n",
        ));
        drop(dx_testing::write_at(
            &runfiles,
            "crate/src/lib.rs",
            "pub fn hello() {}\n",
        ));
        drop(dx_testing::write_at(
            &runfiles,
            "maven/demo-1.2.3.jar",
            "jar",
        ));
        drop(dx_testing::write_at(
            &runfiles,
            "maven/demo-1.2.3.pom",
            "pom",
        ));
        let attestations = vec![
            Attestation {
                registry: "crates".to_owned(),
                rlocs: vec![manifest, "crate/src/lib.rs".to_owned()],
                crate_name: "demo".to_owned(),
                version: String::new(),
                attach: true,
            },
            Attestation {
                registry: "maven".to_owned(),
                rlocs: vec![
                    "maven/demo-1.2.3.jar".to_owned(),
                    "maven/demo-1.2.3.pom".to_owned(),
                ],
                crate_name: String::new(),
                version: String::new(),
                attach: false,
            },
        ];
        let outdir = scratch.path().join("out");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let env = fake_env(&[
            ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
            ("GITHUB_REPOSITORY", Some("acme/demo")),
        ]);
        let code = github_main_checked(
            &env,
            &ReleaseTarget {
                asset_rlocs: &[],
                deploy_name: "demo",
                tag: "v1.2.3",
            },
            &ReleaseBody {
                notes: &Notes::None,
                attestations: &attestations,
                gh_rloc: "",
            },
            &GoApi {
                mode: "off",
                baseline: "registry",
                apidiff_rloc: "",
                go_rloc: "",
                modules: &[],
            },
            &Signing {
                mode: "off",
                cosign_rloc: "",
                cosign_version: "",
                cosign_sha256: "",
            },
            &argv,
        );
        assert_eq!(code, 0i32);
        let attached =
            attached_crates(&attestations, &|rloc| Some(runfiles.join(rloc))).expect("attached");
        assert_eq!(
            attached_crate_lines(&attached),
            ["  asset: demo-1.2.3.crate (crates.io, after crates_deploy publishes)"]
        );
        let notes =
            fs::read_to_string(outdir.join("demo-release").join("notes.md")).expect("notes");
        assert_eq!(
            notes,
            attestation_section(
                "acme/demo",
                &[
                    "demo-1.2.3.crate".to_owned(),
                    "demo-1.2.3.jar".to_owned(),
                    "demo-1.2.3.pom".to_owned(),
                ]
            )
        );
    }

    #[test]
    fn attested_names_type_unresolved_and_unknown_registries() {
        let attestation = |registry: &str| Attestation {
            registry: registry.to_owned(),
            rlocs: vec!["pkg/a.jar".to_owned()],
            crate_name: String::new(),
            version: String::new(),
            attach: false,
        };
        let error = attested_names(&[attestation("maven")], &|_| None).expect_err("unresolved");
        assert!(
            matches!(&error, GithubError::Unresolved(rloc) if rloc == "pkg/a.jar"),
            "{error:?}"
        );
        assert_eq!(error.to_string(), "cannot resolve pkg/a.jar");
        let error_path = attested_names(&[attestation("npm")], &|rloc| Some(PathBuf::from(rloc)))
            .expect_err("unknown registry");
        assert!(
            matches!(&error_path, GithubError::UnknownRegistry(registry) if registry == "npm"),
            "{error_path:?}"
        );
        assert_eq!(error_path.to_string(), "unknown attestation registry 'npm'");
        let names = attested_names(&[attestation("maven")], &|rloc| Some(PathBuf::from(rloc)))
            .expect("maven names");
        assert_eq!(names, ["a.jar"]);
    }
}
