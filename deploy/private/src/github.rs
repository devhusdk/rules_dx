use crate::api_compat::{ApiCheckMode, Baseline, Outcome, conclude};
use crate::archive::basename;
use crate::crates;
use crate::go_api;
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, env_or_empty, exit_text, placeholder_refusal,
    run_publish, scrubbed_command,
};
use crate::signing::{CosignPin, SignMode, bundle_name, plan_identity, sign_assets};
use crate::stage::copy_verified;
use alloc::fmt;
use core::error;
use core::fmt::Write as _;
use core::num;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_conventional as conventional;
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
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

#[derive(Debug)]
pub(crate) enum GithubError {
    AssetSize {
        name: String,
        source: num::ParseIntError,
    },
    CrateVersion(crates::CratesError),
    Gh(RunError),
    GhFailed(String),
    Git(RunError),
    NoFileName(PathBuf),
    NoRelease,
    NoTagAtHead,
    Notes(PathIoError),
    UnexpectedGhOutput(String),
    UnknownRegistry(String),
    Unresolved(String),
}

impl fmt::Display for GithubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Unresolved(ref rloc) => write!(f, "cannot resolve {rloc}"),
            Self::CrateVersion(ref source) => write!(f, "{source}"),
            Self::NoFileName(ref path) => write!(f, "{} has no file name", path.display()),
            Self::UnknownRegistry(ref registry) => {
                write!(f, "unknown attestation registry '{registry}'")
            }
            Self::Git(ref source) | Self::Gh(ref source) => write!(f, "{source}"),
            Self::NoTagAtHead => f.write_str("tag = \"current\" but no tag points at HEAD"),
            Self::GhFailed(ref exit) => write!(f, "gh release view failed with {exit}"),
            Self::AssetSize {
                ref name,
                ref source,
            } => write!(f, "asset {name} size: {source}"),
            Self::UnexpectedGhOutput(ref line) => write!(f, "unexpected gh output: {line}"),
            Self::NoRelease => f.write_str("gh returned no release"),
            Self::Notes(ref source) => write!(f, "release notes: {source}"),
        }
    }
}

impl error::Error for GithubError {
    fn cause(&self) -> Option<&dyn error::Error> {
        self.source()
    }

    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::CrateVersion(ref source) => Some(source),
            Self::Git(ref source) | Self::Gh(ref source) => Some(source),
            Self::AssetSize { ref source, .. } => Some(source),
            Self::Notes(ref source) => Some(source),
            Self::Unresolved(_)
            | Self::NoFileName(_)
            | Self::UnknownRegistry(_)
            | Self::NoTagAtHead
            | Self::GhFailed(_)
            | Self::UnexpectedGhOutput(_)
            | Self::NoRelease => None,
        }
    }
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

fn git_output(workspace: Option<&OsString>, args: &[&str]) -> Result<String, GithubError> {
    let dir = workspace.map_or_else(|| PathBuf::from("."), PathBuf::from);
    let out = capture::run_checked(capture::git(&dir).args(args), capture::DEFAULT_TIMEOUT)
        .map_err(GithubError::Git)?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub(crate) fn resolve_tag(tag: &str, workspace: Option<&OsString>) -> Result<String, GithubError> {
    if tag != "current" {
        return Ok(tag.to_owned());
    }
    let out = git_output(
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
    tag: &str,
    diff_paths: &[String],
    workspace: Option<&OsString>,
) -> Result<String, GithubError> {
    let previous = git_output(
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
    let log = git_output(workspace, &["log", "--format=%H%x00%s%x00%b%x1e", &range])?;
    let commits = conventional::parse(&log);
    let mut notes = conventional::notes(&commits, conventional::DEFAULT_GROUPS);
    if !diff_paths.is_empty() {
        let base = match previous.as_deref() {
            Some(previous_next) => previous_next.to_owned(),
            None => git_output(workspace, &["hash-object", "-t", "tree", "--stdin"])?
                .trim()
                .to_owned(),
        };
        let mut args = vec!["diff", base.as_str(), tag, "--"];
        args.extend(diff_paths.iter().map(String::as_str));
        let diff = git_output(workspace, &args)?;
        let section = diff_section(diff_paths, previous.as_deref(), &diff);
        if notes.len() + section.len() <= BODY_LIMIT {
            notes.push_str(&section);
        } else {
            notes.push_str(&diff_command(diff_paths, &base, tag));
        }
    }
    Ok(notes)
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
    let mut sorted: Vec<&PathBuf> = asset_srcs.iter().collect();
    sorted.sort();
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
    gh: &Path,
    workspace: Option<OsString>,
) -> Result<(String, Vec<(String, u64)>), GithubError> {
    let mut cmd = scrubbed_command(gh, &[PUBLISH_CHILD_ENV_KEEP, GH_CHILD_ENV_EXTRA], &[]);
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

fn previous_release_lines(gh: Option<&Path>, bases: &[String]) -> Vec<String> {
    let Some(gh_2) = gh else {
        return vec!["  previous release: unavailable (no pinned gh)".to_owned()];
    };
    let workspace = env::var_os("BUILD_WORKSPACE_DIRECTORY").filter(|dir| !dir.is_empty());
    let (tag, assets) = match previous_release(gh_2, workspace) {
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
            Some(count_owned) => lines.push(format!("  sbom: {base} {count_owned} packages")),
            None => lines.push(format!("  sbom: {base} is not a readable SPDX document")),
        }
    }
    lines
}

#[cfg(test)]
pub(crate) fn github_main(
    asset_rlocs: &[String],
    deploy_name: &str,
    tag: &str,
    argv: &[String],
) -> i32 {
    github_main_with_notes(asset_rlocs, deploy_name, tag, &Notes::None, argv)
}

#[cfg(test)]
pub(crate) fn github_main_with_notes(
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
        asset_rlocs,
        deploy_name,
        tag,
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
    asset_rlocs: &[String],
    deploy_name: &str,
    tag: &str,
    body: &ReleaseBody<'_>,
    go_api: &GoApi<'_>,
    signing: &Signing<'_>,
    argv: &[String],
) -> i32 {
    let (notes, attestations) = (body.notes, body.attestations);
    let Some(run) = DeployRun::start(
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
    let mut sorted: Vec<&PathBuf> = assets.iter().collect();
    sorted.sort();
    let bases = match github_asset_bases(&sorted) {
        Ok(bases) => bases,
        Err(error) => {
            drop(writeln!(io::stderr(), "github_deploy: {error}"));
            return 1;
        }
    };
    let workspace = env::var_os("BUILD_WORKSPACE_DIRECTORY").filter(|dir| !dir.is_empty());
    let live = OwnerGate::requested(env_or_empty);
    let (tag_text, tag_error) = match resolve_tag(tag, workspace.as_ref()) {
        Ok(resolved) => (resolved, None),
        Err(error) if !live => (tag.to_owned(), Some(error)),
        Err(error) => {
            drop(writeln!(io::stderr(), "github_deploy: {error}"));
            return 1;
        }
    };
    let tag_text_ref = tag_text.as_str();
    let notes_text: Result<Option<String>, GithubError> = match *notes {
        Notes::None => Ok(None),
        Notes::Commits(ref diff) => match tag_error {
            None => commit_notes(tag_text_ref, diff, workspace.as_ref()).map(Some),
            Some(error) => Err(error),
        },
        Notes::File(ref rloc) => match run.resolve(rloc) {
            Some(path) => path_io::read_to_string(&path)
                .map(Some)
                .map_err(GithubError::Notes),
            None => return 1,
        },
    };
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
        let repo = env_or_empty("GITHUB_REPOSITORY");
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
    let identity = match plan_identity(sign_mode, &env_or_empty) {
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
        if let Some(error) = GITHUB_GATE.refusal(env_or_empty) {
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
        let mut sorted_path: Vec<&PathBuf> = assets_owned.iter().collect();
        sorted_path.sort();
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
        let mut cmd = scrubbed_command(gh_ref, &[PUBLISH_CHILD_ENV_KEEP, GH_CHILD_ENV_EXTRA], &[]);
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
            for line in previous_release_lines(gh_inner.as_deref(), &bases) {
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
    #[cfg(unix)]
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

    #[cfg(unix)]
    #[test]
    fn breaking_go_api_change_stops_a_live_release_before_gh_runs() {
        if env_test_in_child(
            "github::tests::breaking_go_api_change_stops_a_live_release_before_gh_runs",
        ) {
            return;
        }
        let scratch = scratch_dir();
        let repo = scratch.path().join("repo");
        let runfiles = scratch.path().join("runfiles");
        let bin = scratch.path().join("bin");
        drop(write_crate_file(
            &repo,
            dx_ecosystems::Ecosystem::Go.manifest_name(),
            "module example.com/lib\n\ngo 1.22\n",
        ));
        drop(write_crate_file(&repo, "lib.go", "package lib\n"));
        for dir in [&runfiles, &bin] {
            fs::create_dir_all(dir).expect("dir");
        }
        for args in [
            &["init", "-q"][..],
            &["add", "."],
            &["commit", "-q", "-m", "x"],
            &["tag", "v1.2.0"],
        ] {
            drop(dx_test_scratch::git(&repo, &repo, args).unwrap());
        }
        fs::write(runfiles.join("asset.tar.gz"), b"asset").expect("asset");
        let marker = scratch.path().join("apidiff-ran");
        let apidiff = runfiles.join("apidiff");
        dx_testing::executable_script(
            &apidiff,
            &format!(
                "#!/bin/sh\ntouch {}\ncase \"$*\" in *-w*) exit 0;; esac\necho 'Incompatible changes:'\necho '- Hello: removed'\n",
                marker.display()
            ),
        );
        dx_testing::executable_script(&runfiles.join("go"), "#!/bin/sh\nexit 0\n");
        let gh_log = bin.join("gh.log");
        dx_testing::executable_script(
            &runfiles.join("gh"),
            &format!("#!/bin/sh\ntouch {}\n", gh_log.display()),
        );
        let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
        let outdir = tempfile_stage_dir("dx-deploy-gh-").expect("outdir");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let repo_dir = repo.display().to_string();
        let go_api = GoApi {
            mode: "fail",
            baseline: "git",
            apidiff_rloc: "apidiff",
            go_rloc: "go",
            modules: &[],
        };
        let code = with_env(
            &[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
                ("BUILD_WORKSPACE_DIRECTORY", Some(repo_dir.as_str())),
                ("PATH", Some(path.as_str())),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("GITHUB_TOKEN", Some("fake")),
                ("GH_TOKEN", Some("fake")),
                ("GITHUB_PUBLISH_APPROVED", Some("1")),
            ],
            || {
                github_main_checked(
                    &["asset.tar.gz".to_owned()],
                    "demo",
                    "v1.3.0",
                    &ReleaseBody {
                        notes: &Notes::None,
                        attestations: &[],
                        gh_rloc: "gh",
                    },
                    &go_api,
                    &Signing {
                        mode: "off",
                        cosign_rloc: "",
                        cosign_version: "",
                        cosign_sha256: "",
                    },
                    &argv,
                )
            },
        );
        assert_eq!(code, 1i32);
        assert!(marker.exists(), "the live run skipped the check");
        assert!(!gh_log.exists(), "gh ran after a breaking change");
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

    #[cfg(unix)]
    #[test]
    fn github_live_run_calls_gh_with_tag_and_absolute_assets() {
        if env_test_in_child("github::tests::github_live_run_calls_gh_with_tag_and_absolute_assets")
        {
            return;
        }
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        fs::write(runfiles.join("b.tar.gz"), b"bee").expect("write b");
        fs::write(runfiles.join("a.tar.gz"), b"ay").expect("write a");
        let log = scratch.path().join("gh.log");
        dx_testing::executable_script(
            &runfiles.join("gh"),
            &format!(
                "#!/bin/sh\nfor a in \"$@\"; do echo \"$a\" >> {}; done\n",
                log.display()
            ),
        );
        let outdir = scratch.path().join("out");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let rlocs = ["b.tar.gz".to_owned(), "a.tar.gz".to_owned()];
        let code = with_env(
            &[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
                ("BUILD_WORKSPACE_DIRECTORY", None),
                ("DX_DEPLOY_LIVE", Some("1")),
                ("GITHUB_PUBLISH_APPROVED", Some("1")),
            ],
            || {
                github_main_checked(
                    &rlocs,
                    "demo",
                    "v1.2.3",
                    &ReleaseBody {
                        notes: &Notes::None,
                        attestations: &[],
                        gh_rloc: "gh",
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
            },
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

    #[cfg(unix)]
    #[test]
    fn github_dry_run_reports_previous_release_asset_sizes() {
        if env_test_in_child("github::tests::github_dry_run_reports_previous_release_asset_sizes") {
            return;
        }
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fs::create_dir_all(&bin).expect("bin");
        let gh = bin.join("gh");
        dx_testing::executable_script(
            &gh,
            "#!/bin/sh\nprintf 'tag\\tv1.2.2\\nasset\\tapp.tar.gz\\t1234\\n'\n",
        );
        let bases = ["app.tar.gz".to_owned(), "new.tar.gz".to_owned()];
        let lines = with_env(
            &[
                ("PATH", Some(bin.to_string_lossy().as_ref())),
                ("BUILD_WORKSPACE_DIRECTORY", None),
            ],
            || previous_release_lines(Some(&gh), &bases),
        );
        assert_eq!(
            lines,
            [
                "  previous release: v1.2.2",
                "  previous asset: app.tar.gz 1234 bytes in v1.2.2",
                "  previous asset: new.tar.gz not in v1.2.2",
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn github_dry_run_says_when_previous_release_is_unavailable() {
        if env_test_in_child(
            "github::tests::github_dry_run_says_when_previous_release_is_unavailable",
        ) {
            return;
        }
        let scratch = scratch_dir();
        let lines = with_env(&[("BUILD_WORKSPACE_DIRECTORY", None)], || {
            previous_release_lines(
                Some(&scratch.path().join("missing-gh")),
                &["app.tar.gz".to_owned()],
            )
        });
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with("  previous release: unavailable ("),
            "{lines:?}"
        );
    }

    #[cfg(unix)]
    fn fake_git(bin: &Path) {
        fs::create_dir_all(bin).expect("bin");
        let git = bin.join("git");
        let script = r#"#!/bin/sh
case "$1" in
  tag) echo v1.1.0 ;;
  describe) case "$*" in *--match*) echo v1.0.0 ;; *) echo mirror-php-8.5.12 ;; esac ;;
  log) case "$*" in *v1.0.0..*) ;; *) exit 0 ;; esac; printf 'aaaaaaa1\0feat(cli): add init\0\036bbbbbbb2\0fix: stop crash\0\036ccccccc3\0fix: second\0\036' ;;
  diff) case "$*" in "diff v1.0.0 v1.1.0 -- api/") printf -- '--- a/api/cli.json\n+++ b/api/cli.json\n-old\n+new\n' ;; "diff v1.0.0 v1.1.0 -- big/") i=0; while [ $i -lt 50000 ]; do echo +line; i=$((i + 1)); done ;; *) exit 1 ;; esac ;;
esac
"#;
        dx_testing::executable_script(&git, script);
    }

    #[cfg(unix)]
    #[test]
    fn current_tag_and_commit_notes_come_from_git() {
        if env_test_in_child("github::tests::current_tag_and_commit_notes_come_from_git") {
            return;
        }
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fake_git(&bin);
        let (tag, notes) = with_env(&[("PATH", Some(bin.to_string_lossy().as_ref()))], || {
            let tag = resolve_tag("current", None).expect("tag");
            (tag.clone(), commit_notes(&tag, &[], None).expect("notes"))
        });
        assert_eq!(tag, "v1.1.0");
        assert!(
            notes.contains("## Features\n\n- **cli**: add init (aaaaaaa)"),
            "{notes}"
        );
        assert!(
            notes.contains("## Fixes\n\n- stop crash (bbbbbbb)\n- second (ccccccc)"),
            "{notes}"
        );
        assert_eq!(resolve_tag("v2", None).ok().as_deref(), Some("v2"));
    }

    #[cfg(unix)]
    #[test]
    fn commit_notes_end_with_the_diff_since_the_previous_tag() {
        if env_test_in_child("github::tests::commit_notes_end_with_the_diff_since_the_previous_tag")
        {
            return;
        }
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fake_git(&bin);
        let notes = with_env(&[("PATH", Some(bin.to_string_lossy().as_ref()))], || {
            commit_notes("v1.1.0", &["api/".to_owned()], None).expect("notes")
        });
        assert!(notes.contains("## Fixes"), "{notes}");
        assert!(
            notes.ends_with(
                "\n## Changes in `api/`\n\nDiff since v1.0.0:\n\n```diff\n--- a/api/cli.json\n+++ b/api/cli.json\n-old\n+new\n```\n"
            ),
            "{notes}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_diff_past_the_body_limit_becomes_a_git_diff_command() {
        if env_test_in_child("github::tests::a_diff_past_the_body_limit_becomes_a_git_diff_command")
        {
            return;
        }
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fake_git(&bin);
        let notes = with_env(&[("PATH", Some(bin.to_string_lossy().as_ref()))], || {
            commit_notes("v1.1.0", &["big/".to_owned()], None).expect("notes")
        });
        assert!(notes.len() <= BODY_LIMIT, "{}", notes.len());
        assert!(
            notes.ends_with("git diff v1.0.0 v1.1.0 -- big/\n```\n"),
            "{notes}"
        );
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

    #[cfg(unix)]
    #[test]
    fn github_dry_run_stages_the_commit_notes() {
        if env_test_in_child("github::tests::github_dry_run_stages_the_commit_notes") {
            return;
        }
        let scratch = scratch_dir();
        let bin = scratch.path().join("bin");
        fake_git(&bin);
        let outdir = scratch.path().join("out");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let code = with_env(
            &[
                ("PATH", Some(bin.to_string_lossy().as_ref())),
                ("BUILD_WORKSPACE_DIRECTORY", None),
                ("DX_DEPLOY_LIVE", None),
                ("GITHUB_PUBLISH_APPROVED", None),
            ],
            || github_main_with_notes(&[], "demo", "current", &Notes::Commits(Vec::new()), &argv),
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
    #[cfg(unix)]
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

    #[cfg(unix)]
    #[test]
    fn github_dry_run_release_body_lists_each_registry_artifact() {
        if env_test_in_child(
            "github::attestation_tests::github_dry_run_release_body_lists_each_registry_artifact",
        ) {
            return;
        }
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        let manifest = format!("crate/{}", dx_ecosystems::Ecosystem::Cargo.manifest_name());
        drop(write_crate_file(
            &runfiles,
            &manifest,
            "[package]\nname = \"demo\"\nversion = \"1.2.3\"\nedition = \"2024\"\n",
        ));
        drop(write_crate_file(
            &runfiles,
            "crate/src/lib.rs",
            "pub fn hello() {}\n",
        ));
        drop(write_crate_file(&runfiles, "maven/demo-1.2.3.jar", "jar"));
        drop(write_crate_file(&runfiles, "maven/demo-1.2.3.pom", "pom"));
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
        let code = with_env(
            &[
                ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
                ("RUNFILES_MANIFEST_FILE", None),
                ("BUILD_WORKSPACE_DIRECTORY", None),
                ("DX_DEPLOY_LIVE", None),
                ("GITHUB_PUBLISH_APPROVED", None),
                ("GITHUB_REPOSITORY", Some("acme/demo")),
            ],
            || {
                github_main_checked(
                    &[],
                    "demo",
                    "v1.2.3",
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
                )
            },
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
