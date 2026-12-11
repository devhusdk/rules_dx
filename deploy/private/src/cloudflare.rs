use crate::run::{OwnerGate, pages_redact, run_publish};
use crate::stage::copy_verified;
use alloc::fmt;
use core::error;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_process_core::capture;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Error;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::process::Stdio;

const MAX_FILES: usize = 20_000;
const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;
const TAIL_LINES: usize = 20;
const REJECTED_ROOTS: [(&str, &str); 3] = [
    ("_worker.js", "an executable Pages worker"),
    ("functions", "executable Pages Functions"),
    ("_routes.json", "Pages Functions routing"),
];
const SKIPPED_NAMES: [&str; 2] = [".git", "node_modules"];
const PASSTHROUGH_ENV: [&str; 11] = [
    "PATH",
    "TMPDIR",
    "TMP",
    "TEMP",
    "SystemRoot",
    "RUNFILES_DIR",
    "RUNFILES_MANIFEST_FILE",
    "RUNFILES_MANIFEST_ONLY",
    "JAVA_RUNFILES",
    "LANG",
    "LC_ALL",
];

const CLOUDFLARE_GATE: OwnerGate = OwnerGate {
    tool: "cloudflare_pages_deploy",
    action: "upload",
    credentials: &["CLOUDFLARE_API_TOKEN"],
    approved: "CLOUDFLARE_PUBLISH_APPROVED",
};

pub(crate) struct PagesLaunch<'src> {
    pub(crate) account_id: &'src str,
    pub(crate) branch: &'src str,
    pub(crate) deploy_name: &'src str,
    pub(crate) production_branch: &'src str,
    pub(crate) project: &'src str,
    pub(crate) site_rloc: &'src str,
    pub(crate) wrangler_rloc: &'src str,
}

pub(crate) struct PagesEnv {
    pub(crate) account_id: Option<String>,
    pub(crate) build_mode: String,
    pub(crate) passthrough: Vec<(String, String)>,
    pub(crate) token: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PagesFile {
    pub(crate) path: String,
    pub(crate) size: u64,
    pub(crate) source: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PagesDeployment {
    pub(crate) environment: String,
    pub(crate) id: String,
    pub(crate) url: String,
}

#[derive(Debug)]
pub(crate) enum PagesError {
    AccountMismatch,
    BadId,
    BadUrl,
    BrokenSymlink {
        rel: String,
        source: Error,
    },
    Executable {
        rel: String,
        what: &'static str,
    },
    Identity(String),
    List(PathIoError),
    MalformedOutput(serde_json::Error),
    NoIndex {
        root: PathBuf,
    },
    NoRecord,
    NotUtf8 {
        dir: PathBuf,
        name: String,
    },
    SiteEmpty {
        root: PathBuf,
    },
    SiteMissing {
        root: PathBuf,
        source: Error,
    },
    SiteNotDir {
        root: PathBuf,
    },
    Skipped {
        rel: String,
    },
    Special {
        rel: String,
    },
    Stage {
        rel: String,
        source: Error,
    },
    Stat {
        rel: String,
        source: Error,
    },
    SymlinkNotFile {
        rel: String,
    },
    TooLarge {
        rel: String,
        bytes: u64,
    },
    TooManyFiles,
    UnsafePath {
        rel: String,
        control: bool,
    },
    WrongEnvironment {
        id: String,
        reported: String,
        expected: String,
    },
    WrongProject {
        reported: String,
        project: String,
    },
}

impl fmt::Display for PagesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Identity(ref message) => f.write_str(message),
            Self::AccountMismatch => f.write_str(
                "CLOUDFLARE_ACCOUNT_ID does not match the account_id of this target; publishing nothing",
            ),
            Self::NotUtf8 { ref dir, ref name } => write!(
                f,
                "unsafe path under {}: {name} is not UTF-8",
                dir.display()
            ),
            Self::UnsafePath { ref rel, control: true } => {
                write!(f, "unsafe path '{rel}': control characters")
            }
            Self::UnsafePath { ref rel, control: false } => write!(f, "unsafe path '{rel}'"),
            Self::List(ref source) => write!(f, "{source}"),
            Self::Stat { ref rel, ref source } => write!(f, "cannot stat {rel}: {source}"),
            Self::Executable { ref rel, what } => write!(
                f,
                "site contains '{rel}', {what}; cloudflare_pages_deploy publishes static files only"
            ),
            Self::Skipped { ref rel } => write!(
                f,
                "site contains '{rel}', which Wrangler would silently skip; remove it from the bundle"
            ),
            Self::BrokenSymlink { ref rel, ref source } => {
                write!(f, "site contains broken symlink '{rel}': {source}")
            }
            Self::SymlinkNotFile { ref rel } => write!(
                f,
                "site contains symlink '{rel}' to something other than a regular file"
            ),
            Self::TooLarge { ref rel, ref bytes } => write!(
                f,
                "'{rel}' is {bytes} bytes; Cloudflare Pages allows at most {MAX_FILE_BYTES} bytes per file"
            ),
            Self::Special { ref rel } => write!(f, "site contains special file '{rel}'"),
            Self::TooManyFiles => write!(
                f,
                "site holds more than {MAX_FILES} files; Cloudflare Pages allows at most {MAX_FILES}"
            ),
            Self::SiteMissing { ref root, ref source } => {
                write!(f, "site {} is missing: {source}", root.display())
            }
            Self::SiteNotDir { ref root } => write!(f, "site {} is not a directory", root.display()),
            Self::SiteEmpty { ref root } => write!(f, "site {} holds no files", root.display()),
            Self::NoIndex { ref root } => {
                write!(f, "site {} has no index.html at its root", root.display())
            }
            Self::Stage { ref rel, ref source } => write!(f, "cannot stage {rel}: {source}"),
            Self::MalformedOutput(ref source) => write!(
                f,
                "wrangler wrote malformed output; the deployment is unconfirmed: {source}"
            ),
            Self::NoRecord => f.write_str(
                "wrangler output holds no pages deployment record; the deployment is unconfirmed",
            ),
            Self::BadId => f.write_str("wrangler output has no valid deployment_id"),
            Self::BadUrl => f.write_str("wrangler output has no valid https url"),
            Self::WrongProject { ref reported, ref project } => write!(
                f,
                "wrangler deployed to project '{reported}', expected '{project}'"
            ),
            Self::WrongEnvironment {
                ref id,
                ref reported,
                ref expected,
            } => write!(
                f,
                "deployment {id} landed in {reported}, expected {expected}; check the project's production branch"
            ),
        }
    }
}

impl error::Error for PagesError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::List(ref source) => Some(source),
            Self::Stat { ref source, .. }
            | Self::BrokenSymlink { ref source, .. }
            | Self::SiteMissing { ref source, .. }
            | Self::Stage { ref source, .. } => Some(source),
            Self::MalformedOutput(ref source) => Some(source),
            Self::Identity(_)
            | Self::AccountMismatch
            | Self::NotUtf8 { .. }
            | Self::UnsafePath { .. }
            | Self::Executable { .. }
            | Self::Skipped { .. }
            | Self::SymlinkNotFile { .. }
            | Self::TooLarge { .. }
            | Self::Special { .. }
            | Self::TooManyFiles
            | Self::SiteNotDir { .. }
            | Self::SiteEmpty { .. }
            | Self::NoIndex { .. }
            | Self::NoRecord
            | Self::BadId
            | Self::BadUrl
            | Self::WrongProject { .. }
            | Self::WrongEnvironment { .. } => None,
        }
    }
}

pub(crate) fn pages_intent(branch: &str, production_branch: &str) -> &'static str {
    if branch == production_branch {
        "production"
    } else {
        "preview"
    }
}

fn pages_name_ok(value: &str, max: usize, allowed: impl Fn(char) -> bool) -> bool {
    !value.is_empty() && value.len() <= max && value.chars().all(allowed)
}

pub(crate) fn pages_identity_error(
    account_id: &str,
    project: &str,
    branch: &str,
    production_branch: &str,
) -> Option<String> {
    if account_id.len() != 32
        || !account_id
            .chars()
            .all(|ch| matches!(ch, '0'..='9' | 'a'..='f'))
    {
        return Some(format!(
            "invalid account_id '{account_id}': want 32 lowercase hex characters"
        ));
    }
    let project_ok = pages_name_ok(project, 58, |ch| {
        ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-'
    }) && !project.starts_with('-')
        && !project.ends_with('-');
    if !project_ok {
        return Some(format!(
            "invalid project '{project}': want 1-58 characters of [a-z0-9-] that start and end with a letter or digit"
        ));
    }
    for (what, value) in [("branch", branch), ("production_branch", production_branch)] {
        let ok = pages_name_ok(value, 100, |ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | '/')
        }) && !value.starts_with('-')
            && !value.starts_with('/')
            && !value.ends_with('/')
            && !value.contains("..")
            && !value.contains("//");
        if !ok {
            return Some(format!(
                "invalid {what} '{value}': want 1-100 characters of [A-Za-z0-9._/-] with no leading '-' and no '..'"
            ));
        }
    }
    None
}

fn pages_component_error(rel: &str, name: &str) -> Option<PagesError> {
    if name.is_empty() || name == "." || name == ".." || name.contains('\\') {
        return Some(PagesError::UnsafePath {
            rel: rel.to_owned(),
            control: false,
        });
    }
    if name.chars().any(char::is_control) {
        return Some(PagesError::UnsafePath {
            rel: rel.to_owned(),
            control: true,
        });
    }
    None
}

fn pages_entry_name(dir: &Path, raw: OsString) -> Result<String, PagesError> {
    raw.into_string().map_err(|raw_owned| PagesError::NotUtf8 {
        dir: dir.to_path_buf(),
        name: raw_owned.to_string_lossy().into_owned(),
    })
}

fn pages_walk(dir: &Path, prefix: &str, files: &mut Vec<PagesFile>) -> Result<(), PagesError> {
    for path in path_io::read_dir(dir).map_err(PagesError::List)? {
        let raw = path.file_name().unwrap_or_default().to_owned();
        let name = pages_entry_name(dir, raw)?;
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if let Some(error) = pages_component_error(&rel, &name) {
            return Err(error);
        }
        if prefix.is_empty() {
            for (reject, what) in REJECTED_ROOTS {
                if name == reject {
                    return Err(PagesError::Executable { rel, what });
                }
            }
        }
        if SKIPPED_NAMES.contains(&name.as_str()) {
            return Err(PagesError::Skipped { rel });
        }
        let link = match fs::symlink_metadata(&path) {
            Ok(link) => link,
            Err(source) => return Err(PagesError::Stat { rel, source }),
        };
        let meta = if link.file_type().is_symlink() {
            let target = match fs::metadata(&path) {
                Ok(target) => target,
                Err(source) => return Err(PagesError::BrokenSymlink { rel, source }),
            };
            if !target.is_file() {
                return Err(PagesError::SymlinkNotFile { rel });
            }
            target
        } else {
            link
        };
        if meta.is_dir() {
            pages_walk(&path, &rel, files)?;
        } else if meta.is_file() {
            if meta.len() > MAX_FILE_BYTES {
                return Err(PagesError::TooLarge {
                    rel,
                    bytes: meta.len(),
                });
            }
            files.push(PagesFile {
                path: rel,
                source: path,
                size: meta.len(),
            });
        } else {
            return Err(PagesError::Special { rel });
        }
        if files.len() > MAX_FILES {
            return Err(PagesError::TooManyFiles);
        }
    }
    Ok(())
}

pub(crate) fn pages_scan_site(root: &Path) -> Result<Vec<PagesFile>, PagesError> {
    let meta = fs::metadata(root).map_err(|source| PagesError::SiteMissing {
        root: root.to_path_buf(),
        source,
    })?;
    if !meta.is_dir() {
        return Err(PagesError::SiteNotDir {
            root: root.to_path_buf(),
        });
    }
    let mut files = Vec::new();
    pages_walk(root, "", &mut files)?;
    if files.is_empty() {
        return Err(PagesError::SiteEmpty {
            root: root.to_path_buf(),
        });
    }
    if !files.iter().any(|file| file.path == "index.html") {
        return Err(PagesError::NoIndex {
            root: root.to_path_buf(),
        });
    }
    Ok(files)
}

pub(crate) fn pages_wrangler_args(staged: &Path, project: &str, branch: &str) -> Vec<OsString> {
    vec![
        "pages".into(),
        "deploy".into(),
        staged.into(),
        "--project-name".into(),
        project.into(),
        "--branch".into(),
        branch.into(),
        "--commit-dirty=true".into(),
    ]
}

pub(crate) fn pages_parse_output(
    text: &str,
    project: &str,
    expected_environment: &str,
) -> Result<PagesDeployment, PagesError> {
    let mut found = None;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let value: serde_json::Value =
            serde_json::from_str(line).map_err(PagesError::MalformedOutput)?;
        if value.get("type").and_then(serde_json::Value::as_str) == Some("pages-deploy-detailed") {
            found = Some(value);
        }
    }
    let Some(value) = found else {
        return Err(PagesError::NoRecord);
    };
    let text_field = |key: &str| value.get(key).and_then(serde_json::Value::as_str);
    let id = text_field("deployment_id").unwrap_or_default();
    let id_ok = pages_name_ok(id, 64, |ch| ch.is_ascii_alphanumeric() || ch == '-');
    if !id_ok {
        return Err(PagesError::BadId);
    }
    let url = text_field("url").unwrap_or_default();
    let url_ok = url.starts_with("https://")
        && url.len() > "https://".len()
        && url.chars().all(|ch| ch.is_ascii_graphic());
    if !url_ok {
        return Err(PagesError::BadUrl);
    }
    if let Some(reported) = text_field("pages_project")
        && reported != project
    {
        return Err(PagesError::WrongProject {
            reported: reported.to_owned(),
            project: project.to_owned(),
        });
    }
    let environment = match text_field("environment") {
        Some(reported) if reported == expected_environment => reported.to_owned(),
        Some(reported) => {
            return Err(PagesError::WrongEnvironment {
                id: id.to_owned(),
                reported: reported.to_owned(),
                expected: expected_environment.to_owned(),
            });
        }
        None => expected_environment.to_owned(),
    };
    Ok(PagesDeployment {
        id: id.to_owned(),
        url: url.to_owned(),
        environment,
    })
}

fn pages_token_error(token: &str) -> Option<&'static str> {
    if token.is_empty() {
        return Some("CLOUDFLARE_API_TOKEN is not set; publishing nothing");
    }
    if token.len() > 512
        || token
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Some("CLOUDFLARE_API_TOKEN is malformed; publishing nothing");
    }
    None
}

fn pages_stage(files: &[PagesFile], staged: &Path) -> Result<(), PagesError> {
    for file in files {
        let failed = |source| PagesError::Stage {
            rel: file.path.clone(),
            source,
        };
        let dest = staged.join(&file.path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(failed)?;
        }
        drop(copy_verified(&file.source, &dest).map_err(failed)?);
    }
    Ok(())
}

fn pages_failure_text(output: &capture::Captured, token: &str) -> String {
    let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    let redacted = pages_redact(&text, token);
    let lines: Vec<&str> = redacted
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let start = lines.len().saturating_sub(TAIL_LINES);
    let mut tail = lines
        .iter()
        .skip(start)
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let lower = redacted.to_lowercase();
    if lower.contains("authentication error")
        || lower.contains("invalid access token")
        || lower.contains("unauthorized")
        || lower.contains("code: 10000")
    {
        tail.push_str(
            "\nauthentication failed: check that CLOUDFLARE_API_TOKEN is valid and can edit Cloudflare Pages for this account",
        );
    }
    tail
}

fn pages_fail(err: &mut dyn io::Write, name: &str, message: &str) -> i32 {
    dx_output::write_stderr(
        err,
        format_args!("cloudflare_pages_deploy: {name}: {message}\n"),
    );
    1
}

fn pages_report(
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
    name: &str,
    lines: &[String],
) -> i32 {
    let mut text = lines.join("\n");
    text.push('\n');
    match out.write_all(text.as_bytes()) {
        Ok(()) => 0,
        Err(error) => pages_fail(err, name, &format!("cannot write the report: {error}")),
    }
}

pub(crate) fn pages_deploy_run(
    launch: &PagesLaunch<'_>,
    site: &Path,
    wrangler: &Path,
    env: &PagesEnv,
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
) -> i32 {
    pages_deploy_with(
        launch,
        site,
        wrangler,
        env,
        &super::tempfile_stage_dir,
        out,
        err,
    )
}

fn pages_validate(
    launch: &PagesLaunch<'_>,
    site: &Path,
    account_id: Option<&str>,
) -> Result<(Vec<PagesFile>, &'static str), PagesError> {
    if let Some(message) = pages_identity_error(
        launch.account_id,
        launch.project,
        launch.branch,
        launch.production_branch,
    ) {
        return Err(PagesError::Identity(message));
    }
    if let Some(account) = account_id.filter(|value| !value.is_empty())
        && account != launch.account_id
    {
        return Err(PagesError::AccountMismatch);
    }
    let files = pages_scan_site(site)?;
    Ok((files, pages_intent(launch.branch, launch.production_branch)))
}

fn pages_check_run(
    launch: &PagesLaunch<'_>,
    site: &Path,
    account_id: Option<&str>,
    build_mode: &str,
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
) -> i32 {
    let (files, intent) = match pages_validate(launch, site, account_id) {
        Ok(checked) => checked,
        Err(error) => return pages_fail(err, launch.deploy_name, &error.to_string()),
    };
    let bytes: u64 = files.iter().map(|file| file.size).sum();
    pages_report(
        out,
        err,
        launch.deploy_name,
        &[
            format!(
                "cloudflare_pages_deploy: checked {} (branch {}, {intent}, build_mode: {build_mode}); nothing uploaded",
                launch.project, launch.branch
            ),
            format!("  account: {}", launch.account_id),
            format!("  project: {}", launch.project),
            format!("  branch: {}", launch.branch),
            format!("  intent: {intent}"),
            format!("  files: {} ({bytes} bytes)", files.len()),
            "  publish: CLOUDFLARE_PUBLISH_APPROVED=1 with CLOUDFLARE_API_TOKEN, then dx deploy --apply"
                .to_owned(),
        ],
    )
}

fn pages_deploy_with(
    launch: &PagesLaunch<'_>,
    site: &Path,
    wrangler: &Path,
    env: &PagesEnv,
    stage_dir: &dyn Fn(&str) -> io::Result<PathBuf>,
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
) -> i32 {
    let name = launch.deploy_name;
    if let Some(message) = pages_token_error(&env.token) {
        return pages_fail(err, name, message);
    }
    let (files, intent) = match pages_validate(launch, site, env.account_id.as_deref()) {
        Ok(checked) => checked,
        Err(error) => return pages_fail(err, name, &error.to_string()),
    };
    let work = match stage_dir("cloudflare-pages-") {
        Ok(dir) => dir,
        Err(error) => {
            return pages_fail(
                err,
                name,
                &format!("cannot create a work directory: {error}"),
            );
        }
    };
    let code = pages_deploy_staged(
        launch,
        &StagedPages {
            env,
            files: &files,
            intent,
            work: &work,
            wrangler,
        },
        out,
        err,
    );
    dx_atomic_fs::discard_dir(&work);
    code
}

struct StagedPages<'input> {
    env: &'input PagesEnv,
    files: &'input [PagesFile],
    intent: &'input str,
    work: &'input Path,
    wrangler: &'input Path,
}

fn pages_deploy_staged(
    launch: &PagesLaunch<'_>,
    staged_pages: &StagedPages<'_>,
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
) -> i32 {
    let StagedPages {
        env,
        files,
        intent,
        work,
        wrangler,
    } = *staged_pages;
    let name = launch.deploy_name;
    let staged = work.join("site");
    let home = work.join("home");
    let result_file = work.join("wrangler-output.ndjson");
    let log_dir = work.join("logs");
    for dir in [&staged, &home, &log_dir] {
        if let Err(error) = fs::create_dir_all(dir) {
            return pages_fail(
                err,
                name,
                &format!("cannot create {}: {error}", dir.display()),
            );
        }
    }
    if let Err(error) = pages_stage(files, &staged) {
        return pages_fail(err, name, &error.to_string());
    }
    let mut command = Command::new(wrangler);
    let _unused1 = command
        .args(pages_wrangler_args(&staged, launch.project, launch.branch))
        .env_clear()
        .current_dir(work)
        .stdin(Stdio::null());
    for key_row in &env.passthrough {
        let (ref key, ref value) = *key_row;
        let _unused2 = command.env(key, value);
    }
    let _unused3 = command
        .env("CLOUDFLARE_API_TOKEN", &env.token)
        .env("CLOUDFLARE_ACCOUNT_ID", launch.account_id)
        .env("BAZEL_BINDIR", ".")
        .env("CI", "1")
        .env("WRANGLER_SEND_METRICS", "false")
        .env("WRANGLER_OUTPUT_FILE_PATH", &result_file)
        .env("WRANGLER_LOG_PATH", &log_dir)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"));
    let output = match run_publish(&mut command) {
        Ok(output) => output,
        Err(error) => {
            return pages_fail(
                err,
                name,
                &format!("cannot run wrangler {}: {error}", wrangler.display()),
            );
        }
    };
    if !output.success() {
        let (code, ending) = match output.code {
            Some(code) => (code, format!("failed with exit {code}")),
            None => (1i32, "was killed by a signal".to_owned()),
        };
        let tail = pages_failure_text(&output, &env.token);
        dx_output::write_stderr(
            err,
            format_args!(
                "cloudflare_pages_deploy: {name}: wrangler {ending}; nothing is confirmed published\n{tail}\n"
            ),
        );
        return code;
    }
    let text = fs::read_to_string(&result_file).unwrap_or_default();
    let deployment = match pages_parse_output(&text, launch.project, intent) {
        Ok(deployment) => deployment,
        Err(error) => return pages_fail(err, name, &pages_redact(&error.to_string(), &env.token)),
    };
    let bytes: u64 = files.iter().map(|file| file.size).sum();
    pages_report(
        out,
        err,
        name,
        &[
            format!(
                "cloudflare_pages_deploy: deployed {} (branch {}, {}, build_mode: {})",
                launch.project, launch.branch, deployment.environment, env.build_mode
            ),
            format!("  account: {}", launch.account_id),
            format!("  project: {}", launch.project),
            format!("  branch: {}", launch.branch),
            format!("  intent: {}", deployment.environment),
            format!("  files: {} ({bytes} bytes)", files.len()),
            format!("  deployment: {}", deployment.id),
            format!("  url: {}", deployment.url),
        ],
    )
}

pub(crate) fn cloudflare_pages_main(launch: &PagesLaunch<'_>, argv: &[String]) -> i32 {
    // LCOV_EXCL_START - reason: process wiring, issue: 1684
    pages_main_with(
        launch,
        argv,
        &|key| env::var_os(key),
        &super::resolve_runfile,
        &mut io::stdout(),
        &mut io::stderr(),
    )
    // LCOV_EXCL_STOP - reason: end process wiring, issue: 1684
}

fn pages_site(
    launch: &PagesLaunch<'_>,
    resolve: &dyn Fn(&str) -> io::Result<PathBuf>,
) -> io::Result<PathBuf> {
    resolve(launch.site_rloc)
}

fn pages_main_with(
    launch: &PagesLaunch<'_>,
    argv: &[String],
    vars: &dyn Fn(&str) -> Option<OsString>,
    resolve: &dyn Fn(&str) -> io::Result<PathBuf>,
    out: &mut dyn io::Write,
    err: &mut dyn io::Write,
) -> i32 {
    let name = launch.deploy_name;
    if argv.len() > 1 {
        return pages_fail(
            err,
            name,
            "this deploy target takes no arguments; the site, project and branch are pinned at analysis time",
        );
    }
    let text = |key: &str| {
        let value = vars(key)?;
        value.into_string().ok()
    };
    let build_mode = text("DX_BUILD_MODE").unwrap_or_else(|| "<unset>".to_owned());
    let var = |key: &str| text(key).unwrap_or_default();
    if OwnerGate::requested(var) {
        if let Some(message) = CLOUDFLARE_GATE.refusal(var) {
            return pages_fail(err, name, &message);
        }
    } else {
        let site = match pages_site(launch, resolve) {
            Ok(site) => site,
            Err(error) => return pages_fail(err, name, &error.to_string()),
        };
        let account_id = text("CLOUDFLARE_ACCOUNT_ID");
        return pages_check_run(launch, &site, account_id.as_deref(), &build_mode, out, err);
    }
    let (site, wrangler) = match (pages_site(launch, resolve), resolve(launch.wrangler_rloc)) {
        (Ok(site), Ok(wrangler)) => (site, wrangler),
        (Err(error), _) | (_, Err(error)) => return pages_fail(err, name, &error.to_string()),
    };
    let mut passthrough: Vec<(String, String)> = PASSTHROUGH_ENV
        .iter()
        .filter_map(|key| text(key).map(|value| ((*key).to_owned(), value)))
        .collect();
    let mut wrangler_next = wrangler;
    if let Some(root) = pages_runfiles_root(text("RUNFILES_DIR"), argv.first().map(PathBuf::from)) {
        let inside = Path::new(&root).join(launch.wrangler_rloc);
        if inside.exists() {
            wrangler_next = inside;
        }
        passthrough.retain(|key_row| {
            let (ref key, _) = *key_row;
            key != "RUNFILES_DIR"
        });
        passthrough.push(("RUNFILES_DIR".to_owned(), root));
    }
    let env = PagesEnv {
        token: text("CLOUDFLARE_API_TOKEN").unwrap_or_default(),
        account_id: text("CLOUDFLARE_ACCOUNT_ID"),
        passthrough,
        build_mode,
    };
    pages_deploy_run(launch, &site, &wrangler_next, &env, out, err)
}

fn pages_runfiles_root(dir: Option<String>, exe: Option<PathBuf>) -> Option<String> {
    if let Some(dir_inner) = dir.filter(|dir_next| !dir_next.is_empty()) {
        return Some(dir_inner);
    }
    let mut tree = exe?.into_os_string();
    tree.push(".runfiles");
    let tree_checked = fs::canonicalize(tree).ok()?;
    tree_checked
        .is_dir()
        .then(|| tree_checked.to_string_lossy().into_owned())
}

#[must_use]
#[inline]
pub fn cloudflare_pages_verify_main(argv: &[String]) -> i32 {
    let [
        _,
        ref account,
        ref project,
        ref branch,
        ref production,
        ref site,
        ref out,
    ] = *argv
    else {
        return super::bin_usage(
            "cloudflare_verify",
            "<account_id> <project> <branch> <production_branch> <site> <out>",
        );
    };
    if let Some(message) = pages_identity_error(account, project, branch, production) {
        drop(writeln!(io::stderr(), "cloudflare_pages_deploy: {message}"));
        return 1;
    }
    let files = match pages_scan_site(Path::new(site)) {
        Ok(files) => files,
        Err(error) => {
            drop(writeln!(io::stderr(), "cloudflare_pages_deploy: {error}"));
            return 1;
        }
    };
    let manifest = serde_json::json!({
        "account_id": account,
        "project": project,
        "branch": branch,
        "intent": pages_intent(branch, production),
        "files": files
            .iter()
            .map(|file| serde_json::json!({"path": file.path, "size": file.size}))
            .collect::<Vec<_>>(),
    });
    let text = format!("{manifest}\n");
    match fs::write(out, text) {
        Ok(()) => 0,
        Err(error) => super::bin_cannot("cloudflare_verify", "write", Path::new(out), error),
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use dx_testing::CommandExt as _;
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io::ErrorKind;
    use std::os::unix::fs::symlink;

    const ACCOUNT: &str = "0123456789abcdef0123456789abcdef";
    const TOKEN: &str = "cf-secret-token-123";

    const RECORD_AND_SUCCEED: &str = r#"
{
  echo "argv: $*"
  echo "cwd: $(pwd)"
  echo "token: $CLOUDFLARE_API_TOKEN"
  echo "account: $CLOUDFLARE_ACCOUNT_ID"
  echo "ci: $CI"
  echo "metrics: $WRANGLER_SEND_METRICS"
  echo "home: $HOME"
  echo "leak: ${AMBIENT_SECRET:-unset}"
  echo "closure:"
  walk() { for p in "$1"/* "$1"/.[!.]*; do [ -e "$p" ] || continue; if [ -d "$p" ]; then walk "$p"; else echo "$p"; fi; done; }
  cd "$3" && walk .
} > "$RECORD"
printf '%s\n' '{"type":"wrangler-session","version":1}' > "$WRANGLER_OUTPUT_FILE_PATH"
printf '%s\n' "{\"type\":\"pages-deploy-detailed\",\"version\":1,\"pages_project\":\"my-site\",\"deployment_id\":\"dep-123\",\"url\":\"https://abc.my-site.pages.dev\",\"environment\":\"$ENVIRONMENT\"}" >> "$WRANGLER_OUTPUT_FILE_PATH"
"#;

    const SITE: [(&str, &str); 3] = [
        ("index.html", "<html></html>"),
        ("assets/data.txt", "data"),
        ("app/app_bg.wasm", "wasm"),
    ];

    fn launch(branch: &str) -> PagesLaunch<'_> {
        PagesLaunch {
            deploy_name: "pages_demo",
            account_id: ACCOUNT,
            project: "my-site",
            branch,
            production_branch: "main",
            site_rloc: "",
            wrangler_rloc: "",
        }
    }

    #[test]
    fn runfiles_root_prefers_the_environment_then_the_launcher_tree() {
        assert_eq!(
            pages_runfiles_root(Some("/rf".to_owned()), None).as_deref(),
            Some("/rf")
        );
        assert_eq!(pages_runfiles_root(None, None), None);
        let dir = dx_test_scratch::scratch("dx-deploy-").expect("dir");
        let exe = dir.path().join("prog");
        assert_eq!(
            pages_runfiles_root(Some(String::new()), Some(exe.clone())),
            None
        );
        fs::create_dir_all(dir.path().join("prog.runfiles")).expect("tree");
        let want = fs::canonicalize(dir.path().join("prog.runfiles")).expect("canon");
        assert_eq!(
            pages_runfiles_root(None, Some(exe)).as_deref(),
            want.to_str()
        );
    }

    fn site(files: &[(&str, &str)]) -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::scratch("dx-deploy-").expect("site");
        for rel_row in files {
            let (ref rel, ref body) = *rel_row;
            let path = dir.path().join(rel);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, body).expect("write");
        }
        dir
    }

    fn env(token: &str) -> PagesEnv {
        PagesEnv {
            token: token.to_owned(),
            account_id: None,
            passthrough: vec![("PATH".to_owned(), String::new())],
            build_mode: "release".to_owned(),
        }
    }

    fn fake_wrangler(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("wrangler");
        dx_testing::executable_script(&path, &format!("#!/bin/sh\n{body}\n"));
        path
    }

    fn run_capture(
        branch: &str,
        files: &[(&str, &str)],
        body: &str,
        environment: &str,
        token: &str,
    ) -> (i32, String, String, String) {
        let tools = dx_test_scratch::scratch("dx-deploy-").expect("tools");
        let record = tools.path().join("record.txt");
        let script = format!(
            "RECORD={}\nENVIRONMENT={environment}\n{body}",
            record.display()
        );
        let wrangler = fake_wrangler(tools.path(), &script);
        let site = site(files);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let run_env = env(token);
        let code = pages_deploy_run(
            &launch(branch),
            site.path(),
            &wrangler,
            &run_env,
            &mut out,
            &mut err,
        );
        (
            code,
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
            fs::read_to_string(&record).unwrap_or_default(),
        )
    }

    #[test]
    fn preview_deploy_passes_pinned_argv_and_reports_identity() {
        let (code, out, err, record) =
            run_capture("feature/x", &SITE, RECORD_AND_SUCCEED, "preview", TOKEN);
        assert_eq!(code, 0i32, "{err}");
        let argv = record.lines().next().expect("argv line");
        let words: Vec<&str> = argv.split_whitespace().collect();
        let value = |flag: &str| {
            words
                .iter()
                .position(|word| *word == flag)
                .map(|at| words[at + 1])
        };
        assert_eq!(value("--project-name"), Some("my-site"), "{argv}");
        assert_eq!(value("--branch"), Some("feature/x"), "{argv}");
        assert!(words.contains(&"deploy"), "{argv}");
        assert!(record.contains(&format!("account: {ACCOUNT}")));
        assert!(record.contains("ci: 1"));
        assert!(record.contains("metrics: false"));
        assert!(record.contains("leak: unset"));
        assert!(
            record.contains("cwd: ") && record.contains("cloudflare-pages-"),
            "{record}"
        );
        assert!(out.contains("deployed my-site (branch feature/x, preview, build_mode: release)"));
        assert!(out.contains(&format!("  account: {ACCOUNT}")));
        assert!(out.contains("  project: my-site"));
        assert!(out.contains("  intent: preview"));
        assert!(out.contains("  deployment: dep-123"));
        assert!(out.contains("  url: https://abc.my-site.pages.dev"));
        assert!(out.contains("  files: 3 (21 bytes)"));
        assert!(!out.contains(TOKEN) && !err.contains(TOKEN));
    }

    #[test]
    fn pages_stage_copies_and_verifies_each_file() {
        let dir = site(&[("index.html", "<html></html>"), ("app/app.js", "run();")]);
        let files = pages_scan_site(dir.path()).expect("scan");
        let staged = dx_test_scratch::scratch("dx-deploy-").expect("staged");
        pages_stage(&files, staged.path()).expect("stage");
        for file in &files {
            assert_eq!(
                fs::read(staged.path().join(&file.path)).expect("staged"),
                fs::read(&file.source).expect("source"),
            );
        }
    }

    #[test]
    fn staged_closure_is_exactly_the_declared_site() {
        let (code, _, err, record) =
            run_capture("main", &SITE, RECORD_AND_SUCCEED, "production", TOKEN);
        assert_eq!(code, 0i32, "{err}");
        let closure = record.split("closure:\n").nth(1).expect("closure");
        assert_eq!(
            closure.lines().collect::<Vec<_>>(),
            vec!["./app/app_bg.wasm", "./assets/data.txt", "./index.html"]
        );
    }

    #[test]
    fn production_branch_reports_production() {
        let (code, out, err, _) =
            run_capture("main", &SITE, RECORD_AND_SUCCEED, "production", TOKEN);
        assert_eq!(code, 0i32, "{err}");
        assert!(
            out.contains("(branch main, production, build_mode: release)"),
            "{out}"
        );
        assert!(out.contains("  intent: production"));
    }

    #[test]
    fn environment_mismatch_is_refused() {
        let (code, out, err, _) = run_capture("main", &SITE, RECORD_AND_SUCCEED, "preview", TOKEN);
        assert_eq!(code, 1i32);
        assert!(out.is_empty(), "{out}");
        assert!(
            err.contains("landed in preview, expected production"),
            "{err}"
        );
    }

    #[test]
    fn missing_token_runs_nothing() {
        let (code, out, err, record) =
            run_capture("main", &SITE, RECORD_AND_SUCCEED, "production", "");
        assert_eq!(code, 1i32);
        assert!(out.is_empty(), "{out}");
        assert!(err.contains("CLOUDFLARE_API_TOKEN is not set"), "{err}");
        assert!(record.is_empty(), "wrangler must not run");
    }

    #[test]
    fn malformed_token_runs_nothing() {
        let (code, _, err, record) =
            run_capture("main", &SITE, RECORD_AND_SUCCEED, "production", "a b");
        assert_eq!(code, 1i32);
        assert!(err.contains("CLOUDFLARE_API_TOKEN is malformed"), "{err}");
        assert!(!err.contains("a b"));
        assert!(record.is_empty(), "wrangler must not run");
    }

    #[test]
    fn mismatched_ambient_account_runs_nothing() {
        let tools = dx_test_scratch::scratch("dx-deploy-").expect("tools");
        let wrangler = fake_wrangler(tools.path(), "exit 0");
        let site = site(&SITE);
        let mut run_env = env(TOKEN);
        run_env.account_id = Some("f".repeat(32));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = pages_deploy_run(
            &launch("main"),
            site.path(),
            &wrangler,
            &run_env,
            &mut out,
            &mut err,
        );
        assert_eq!(code, 1i32);
        assert!(String::from_utf8_lossy(&err).contains("CLOUDFLARE_ACCOUNT_ID does not match"));
    }

    #[test]
    fn authentication_failure_propagates_exit_and_redacts() {
        let body = r#"
echo "Authentication error [code: 10000] for token $CLOUDFLARE_API_TOKEN" >&2
exit 7
"#;
        let (code, out, err, _) = run_capture("main", &SITE, body, "production", TOKEN);
        assert_eq!(code, 7i32);
        assert_eq!(out, "");
        assert!(err.contains("wrangler failed with exit 7"), "{err}");
        assert!(err.contains("[redacted]"), "{err}");
        assert!(
            err.contains("authentication failed: check that CLOUDFLARE_API_TOKEN"),
            "{err}"
        );
        assert!(!err.contains(TOKEN), "{err}");
    }

    #[test]
    fn malformed_wrangler_output_is_unconfirmed() {
        let body = "echo 'not json' > \"$WRANGLER_OUTPUT_FILE_PATH\"";
        let (code, out, err, _) = run_capture("main", &SITE, body, "production", TOKEN);
        assert_eq!(code, 1i32);
        assert_eq!(out, "");
        assert!(err.contains("malformed output"), "{err}");
    }

    #[test]
    fn missing_output_record_is_unconfirmed() {
        let (code, _, err, _) = run_capture("main", &SITE, "exit 0", "production", TOKEN);
        assert_eq!(code, 1i32);
        assert!(err.contains("no pages deployment record"), "{err}");
    }

    #[test]
    fn parse_output_rejects_bad_fields() {
        let ok = r#"{"type":"pages-deploy-detailed","deployment_id":"d-1","url":"https://x.pages.dev","pages_project":"p"}"#;
        assert_eq!(
            pages_parse_output(ok, "p", "preview").expect("ok"),
            PagesDeployment {
                id: "d-1".to_owned(),
                url: "https://x.pages.dev".to_owned(),
                environment: "preview".to_owned()
            }
        );
        let bad_url = ok.replace("https://x.pages.dev", "http://x.pages.dev");
        assert!(matches!(
            pages_parse_output(&bad_url, "p", "preview"),
            Err(PagesError::BadUrl)
        ));
        let bad_id = ok.replace("d-1", "d 1");
        assert!(matches!(
            pages_parse_output(&bad_id, "p", "preview"),
            Err(PagesError::BadId)
        ));
        let other = ok.replace("\"p\"", "\"other\"");
        assert!(matches!(
            pages_parse_output(&other, "p", "preview").expect_err("project"),
            PagesError::WrongProject { reported, .. } if reported == "other"
        ));
    }

    #[test]
    fn scan_rejects_executable_payloads() {
        for bad in ["_worker.js", "functions/api.js", "_routes.json"] {
            let dir = site(&[("index.html", "x"), (bad, "x")]);
            let error = pages_scan_site(dir.path()).expect_err(bad);
            assert!(
                matches!(error, PagesError::Executable { .. }),
                "{bad}: {error}"
            );
        }
    }

    #[test]
    fn scan_rejects_missing_index_empty_and_skipped_names() {
        let dir = site(&[("a.txt", "x")]);
        assert!(matches!(
            pages_scan_site(dir.path()).expect_err("index"),
            PagesError::NoIndex { .. }
        ));
        let empty = dx_test_scratch::scratch("dx-deploy-").expect("empty");
        assert!(matches!(
            pages_scan_site(empty.path()).expect_err("empty"),
            PagesError::SiteEmpty { .. }
        ));
        let skipped = site(&[("index.html", "x"), ("node_modules/a.js", "x")]);
        assert!(matches!(
            pages_scan_site(skipped.path()).expect_err("skip"),
            PagesError::Skipped { .. }
        ));
        let missing = empty.path().join("absent");
        assert!(matches!(
            pages_scan_site(&missing).expect_err("missing"),
            PagesError::SiteMissing { .. }
        ));
        let file = dir.path().join("a.txt");
        assert!(matches!(
            pages_scan_site(&file).expect_err("file"),
            PagesError::SiteNotDir { root: _root }
        ));
    }

    #[test]
    fn scan_rejects_directory_and_broken_symlinks_and_oversize_files() {
        let dir = site(&[("index.html", "x")]);
        symlink("/etc", dir.path().join("link")).expect("symlink");
        assert!(matches!(
            pages_scan_site(dir.path()).expect_err("symlink"),
            PagesError::SymlinkNotFile { rel } if rel == "link"
        ));
        let broken = site(&[("index.html", "x")]);
        symlink("/nonexistent/target", broken.path().join("gone")).expect("symlink");
        assert!(matches!(
            pages_scan_site(broken.path()).expect_err("broken"),
            PagesError::BrokenSymlink { rel, source: _source } if rel == "gone"
        ));
        let big = site(&[("index.html", "x")]);
        let file = File::create(big.path().join("big.bin")).expect("big");
        file.set_len(MAX_FILE_BYTES + 1).expect("len");
        assert!(matches!(
            pages_scan_site(big.path()).expect_err("big"),
            PagesError::TooLarge {
                rel: _rel,
                bytes: _bytes
            }
        ));
    }

    #[test]
    fn scan_follows_symlinks_to_regular_files() {
        let target = site(&[("real.txt", "12345")]);
        let dir = site(&[("index.html", "x")]);
        symlink(target.path().join("real.txt"), dir.path().join("app.txt")).expect("symlink");
        let files = pages_scan_site(dir.path()).expect("scan");
        let linked = files
            .iter()
            .find(|item| item.path == "app.txt")
            .expect("linked");
        assert_eq!(linked.size, 5);
    }

    #[test]
    fn scan_lists_files_sorted_with_sizes() {
        let dir = site(&SITE);
        let files = pages_scan_site(dir.path()).expect("scan");
        let listed: Vec<(&str, u64)> = files
            .iter()
            .map(|item| (item.path.as_str(), item.size))
            .collect();
        assert_eq!(
            listed,
            vec![
                ("app/app_bg.wasm", 4),
                ("assets/data.txt", 4),
                ("index.html", 13)
            ]
        );
    }

    #[test]
    fn identity_validation() {
        assert_eq!(
            pages_identity_error(ACCOUNT, "my-site", "main", "main"),
            None
        );
        for (account, project, branch, prod, want) in [
            ("short", "p", "b", "main", "invalid account_id"),
            (ACCOUNT, "My_Site", "b", "main", "invalid project"),
            (ACCOUNT, "-p", "b", "main", "invalid project"),
            (ACCOUNT, "p", "", "main", "invalid branch"),
            (ACCOUNT, "p", "--evil", "main", "invalid branch"),
            (ACCOUNT, "p", "a b", "main", "invalid branch"),
            (ACCOUNT, "p", "b", "a..b", "invalid production_branch"),
        ] {
            let error = pages_identity_error(account, project, branch, prod).expect(want);
            assert!(error.contains(want), "{error}");
        }
    }

    #[test]
    fn intent_follows_the_production_branch() {
        assert_eq!(pages_intent("main", "main"), "production");
        assert_eq!(pages_intent("dev", "main"), "preview");
    }

    #[test]
    fn redact_strips_token_and_control_characters() {
        assert_eq!(
            pages_redact("a tok b \u{1b}[31mred\u{7}", "tok"),
            "a [redacted] b [31mred"
        );
        assert_eq!(pages_redact("plain", ""), "plain");
    }

    fn run_main(
        argv: &[&str],
        vars: &[(&str, &str)],
        site_dir: &Path,
        wrangler: &Path,
    ) -> (i32, String, String) {
        let argv_owned: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
        let vars_next: Vec<(String, String)> = vars
            .iter()
            .map(|key_row| {
                let (key, value) = *key_row;
                (key.to_owned(), value.to_owned())
            })
            .collect();
        let lookup = |key: &str| {
            vars_next
                .iter()
                .find(|name_row| {
                    let (ref name, _) = **name_row;
                    name == key
                })
                .map(|value_row| {
                    let (_, ref value) = *value_row;
                    OsString::from(value)
                })
        };
        let resolve = |rloc: &str| match rloc {
            "site" => Ok(site_dir.to_path_buf()),
            "wrangler" => Ok(wrangler.to_path_buf()),
            other => Err(Error::new(
                ErrorKind::NotFound,
                format!("runfile not found for '{other}'"),
            )),
        };
        let mut pinned = launch("feature/x");
        pinned.site_rloc = "site";
        pinned.wrangler_rloc = "wrangler";
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = pages_main_with(&pinned, &argv_owned, &lookup, &resolve, &mut out, &mut err);
        (
            code,
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
        )
    }

    #[test]
    fn main_refuses_arguments() {
        let tools = dx_test_scratch::scratch("dx-deploy-").expect("tools");
        let (code, _, err) = run_main(
            &["prog", "--dry-run"],
            &[("CLOUDFLARE_API_TOKEN", TOKEN)],
            tools.path(),
            tools.path(),
        );
        assert_eq!(code, 1i32);
        assert!(err.contains("takes no arguments"), "{err}");
    }

    fn run_gated(vars: &[(&str, &str)], files: &[(&str, &str)]) -> (i32, String, String, bool) {
        let tools = dx_test_scratch::scratch("dx-deploy-").expect("tools");
        let record = tools.path().join("record.txt");
        let script = format!(
            "RECORD={}\nENVIRONMENT=preview\n{RECORD_AND_SUCCEED}",
            record.display()
        );
        let wrangler = fake_wrangler(tools.path(), &script);
        let site = site(files);
        let (code, out, err) = run_main(&["prog"], vars, site.path(), &wrangler);
        (code, out, err, record.exists())
    }

    #[test]
    fn main_without_live_checks_and_uploads_nothing() {
        let (code, out, err, uploaded) = run_gated(
            &[
                ("CLOUDFLARE_API_TOKEN", TOKEN),
                ("DX_BUILD_MODE", "release"),
            ],
            &SITE,
        );
        assert_eq!(code, 0i32, "{err}");
        assert!(
            out.contains("checked my-site (branch feature/x, preview, build_mode: release)"),
            "{out}"
        );
        assert!(out.contains("nothing uploaded"), "{out}");
        assert!(out.contains(&format!("  account: {ACCOUNT}\n")), "{out}");
        assert!(out.contains("  intent: preview\n"), "{out}");
        assert!(out.contains("  files: 3 ("), "{out}");
        assert!(out.contains("CLOUDFLARE_PUBLISH_APPROVED=1"), "{out}");
        assert!(!out.contains("deployment:"), "{out}");
        assert!(!out.contains(TOKEN) && !err.contains(TOKEN));
        assert!(!uploaded, "wrangler must not run");
    }

    #[test]
    fn main_approval_alone_only_checks() {
        let (code, out, err, uploaded) = run_gated(
            &[
                ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
                ("CLOUDFLARE_API_TOKEN", TOKEN),
            ],
            &SITE,
        );
        assert_eq!(code, 0i32, "{err}");
        assert!(out.contains("nothing uploaded"), "{out}");
        assert!(!uploaded, "wrangler must not run");
    }

    #[test]
    fn main_live_without_approval_refuses() {
        let (code, out, err, uploaded) = run_gated(
            &[("DX_DEPLOY_LIVE", "1"), ("CLOUDFLARE_API_TOKEN", TOKEN)],
            &SITE,
        );
        assert_eq!(code, 1i32);
        assert!(err.contains("CLOUDFLARE_PUBLISH_APPROVED=1"), "{err}");
        assert!(out.is_empty(), "{out}");
        assert!(!uploaded, "wrangler must not run");
    }

    #[test]
    fn main_live_without_token_refuses() {
        let (code, out, err, uploaded) = run_gated(
            &[
                ("DX_DEPLOY_LIVE", "1"),
                ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
            ],
            &SITE,
        );
        assert_eq!(code, 1i32);
        assert!(
            err.contains("live upload needs CLOUDFLARE_API_TOKEN"),
            "{err}"
        );
        assert!(out.is_empty(), "{out}");
        assert!(!uploaded, "wrangler must not run");
    }

    #[test]
    fn main_live_needs_exactly_one() {
        let (code, out, err, uploaded) = run_gated(
            &[
                ("DX_DEPLOY_LIVE", "true"),
                ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
                ("CLOUDFLARE_API_TOKEN", TOKEN),
            ],
            &SITE,
        );
        assert_eq!(code, 0i32, "{err}");
        assert!(out.contains("nothing uploaded"), "{out}");
        assert!(!uploaded, "wrangler must not run");
    }

    #[test]
    fn main_check_runs_without_a_token() {
        let (code, out, err, uploaded) = run_gated(&[], &SITE);
        assert_eq!(code, 0i32, "{err}");
        assert!(
            out.contains("build_mode: <unset>); nothing uploaded"),
            "{out}"
        );
        assert!(!uploaded);
    }

    #[test]
    fn main_check_rejects_a_bad_site() {
        let (code, out, err, uploaded) = run_gated(&[], &[("about.html", "x")]);
        assert_eq!(code, 1i32);
        assert!(out.is_empty(), "{out}");
        assert!(err.contains("index.html"), "{err}");
        assert!(!uploaded);
    }

    #[test]
    fn main_check_rejects_a_mismatched_account() {
        let other = "f".repeat(32);
        let (code, out, err, uploaded) =
            run_gated(&[("CLOUDFLARE_ACCOUNT_ID", other.as_str())], &SITE);
        assert_eq!(code, 1i32);
        assert!(out.is_empty(), "{out}");
        assert!(
            err.contains("CLOUDFLARE_ACCOUNT_ID does not match"),
            "{err}"
        );
        assert!(!uploaded);
    }

    #[test]
    fn main_reports_unresolved_runfiles() {
        let mut bare = launch("main");
        bare.site_rloc = "";
        let resolve =
            |_: &str| -> io::Result<PathBuf> { Err(Error::new(ErrorKind::NotFound, "gone")) };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = pages_main_with(
            &bare,
            &["prog".to_owned()],
            &|_| None,
            &resolve,
            &mut out,
            &mut err,
        );
        assert_eq!(code, 1i32);
        assert!(String::from_utf8_lossy(&err).ends_with(": gone\n"));
    }

    #[test]
    fn main_deploys_with_the_process_environment() {
        let tools = dx_test_scratch::scratch("dx-deploy-").expect("tools");
        let record = tools.path().join("record.txt");
        let script = format!(
            "RECORD={}\nENVIRONMENT=preview\n{RECORD_AND_SUCCEED}",
            record.display()
        );
        let wrangler = fake_wrangler(tools.path(), &script);
        let site = site(&SITE);
        let (code, out, err) = run_main(
            &["prog"],
            &[
                ("DX_DEPLOY_LIVE", "1"),
                ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
                ("CLOUDFLARE_API_TOKEN", TOKEN),
                ("CLOUDFLARE_ACCOUNT_ID", ACCOUNT),
                ("PATH", "/dx-fake/bin"),
                ("DX_BUILD_MODE", "debug"),
                ("AMBIENT_SECRET", "ambient"),
            ],
            site.path(),
            &wrangler,
        );
        assert_eq!(code, 0i32, "{err}");
        assert!(out.contains("build_mode: debug)"), "{out}");
        let record_checked = fs::read_to_string(&record).expect("record");
        assert!(record_checked.contains("leak: unset"), "{record_checked}");
    }

    #[test]
    fn main_defaults_the_build_mode_label() {
        let tools = dx_test_scratch::scratch("dx-deploy-").expect("tools");
        let record = tools.path().join("record.txt");
        let script = format!(
            "RECORD={}\nENVIRONMENT=preview\n{RECORD_AND_SUCCEED}",
            record.display()
        );
        let wrangler = fake_wrangler(tools.path(), &script);
        let site = site(&SITE);
        let (code, out, err) = run_main(
            &["prog"],
            &[
                ("DX_DEPLOY_LIVE", "1"),
                ("CLOUDFLARE_PUBLISH_APPROVED", "1"),
                ("CLOUDFLARE_API_TOKEN", TOKEN),
                ("PATH", "/dx-fake/bin"),
            ],
            site.path(),
            &wrangler,
        );
        assert_eq!(code, 0i32, "{err}");
        assert!(out.contains("build_mode: <unset>)"), "{out}");
    }

    #[test]
    fn scan_rejects_unsafe_names_and_special_files() {
        use std::os::unix::ffi::OsStrExt as _;
        let raw = OsStr::from_bytes(b"bad\xff").to_owned();
        assert!(matches!(
            pages_entry_name(Path::new("/site"), raw).expect_err("utf8"),
            PagesError::NotUtf8 {
                dir: _dir,
                name: _name
            }
        ));
        let control = site(&[("index.html", "x"), ("a\u{1}b", "x")]);
        assert!(matches!(
            pages_scan_site(control.path()).expect_err("control"),
            PagesError::UnsafePath {
                control: true,
                rel: _rel
            }
        ));
        let slash = site(&[("index.html", "x"), ("a\\b", "x")]);
        assert!(matches!(
            pages_scan_site(slash.path()).expect_err("backslash"),
            PagesError::UnsafePath {
                control: false,
                rel: _rel
            }
        ));
        let special = site(&[("index.html", "x")]);
        let made = Command::new("mkfifo")
            .arg(special.path().join("sock"))
            .run_status()
            .expect("mkfifo");
        assert!(made.success());
        assert!(matches!(
            pages_scan_site(special.path()).expect_err("special"),
            PagesError::Special { rel } if rel == "sock"
        ));
    }

    #[test]
    fn scan_rejects_too_many_files() {
        let dir = site(&[("index.html", "x")]);
        for index in 0..MAX_FILES {
            fs::write(dir.path().join(format!("f{index}")), "").expect("file");
        }
        assert!(matches!(
            pages_scan_site(dir.path()).expect_err("count"),
            PagesError::TooManyFiles
        ));
    }

    #[test]
    fn oversize_token_runs_nothing() {
        let (code, _, err, record) = run_capture(
            "main",
            &SITE,
            RECORD_AND_SUCCEED,
            "production",
            &"a".repeat(513),
        );
        assert_eq!(code, 1i32);
        assert!(err.contains("CLOUDFLARE_API_TOKEN is malformed"), "{err}");
        assert_eq!(record, "");
    }

    #[test]
    fn work_directory_failure_runs_nothing() {
        let tools = dx_test_scratch::scratch("dx-deploy-").expect("tools");
        let wrangler = fake_wrangler(tools.path(), "exit 0");
        let site = site(&SITE);
        let fail = |_: &str| -> io::Result<PathBuf> { Err(Error::other("no space")) };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = pages_deploy_with(
            &launch("main"),
            site.path(),
            &wrangler,
            &env(TOKEN),
            &fail,
            &mut out,
            &mut err,
        );
        assert_eq!(code, 1i32);
        assert!(String::from_utf8_lossy(&err).contains("cannot create a work directory"));
    }

    #[test]
    fn staging_failures_run_nothing() {
        let tools = dx_test_scratch::scratch("dx-deploy-").expect("tools");
        let wrangler = fake_wrangler(tools.path(), "exit 0");
        let run = |work: &Path, files: &[PagesFile]| {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = pages_deploy_staged(
                &launch("main"),
                &StagedPages {
                    env: &env(TOKEN),
                    files,
                    intent: "production",
                    work,
                    wrangler: &wrangler,
                },
                &mut out,
                &mut err,
            );
            (code, String::from_utf8_lossy(&err).into_owned())
        };
        let work_file = tools.path().join("work-file");
        fs::write(&work_file, "x").expect("file");
        let (code, err) = run(&work_file, &[]);
        assert_eq!(code, 1i32);
        assert!(err.contains("cannot create"), "{err}");

        let missing = PagesFile {
            path: "index.html".to_owned(),
            source: tools.path().join("absent"),
            size: 0,
        };
        let work = dx_test_scratch::scratch("dx-deploy-").expect("work");
        let (code_inner, err_inner) = run(work.path(), &[missing]);
        assert_eq!(code_inner, 1i32);
        assert!(err_inner.contains("cannot stage index.html"), "{err_inner}");

        let nested = PagesFile {
            path: "a/b".to_owned(),
            source: wrangler.clone(),
            size: 0,
        };
        let work_checked = dx_test_scratch::scratch("dx-deploy-").expect("work");
        fs::create_dir_all(work_checked.path().join("site")).expect("site");
        fs::write(work_checked.path().join("site/a"), "x").expect("blocker");
        let (code_next, err_next) = run(work_checked.path(), &[nested]);
        assert_eq!(code_next, 1i32);
        assert!(err_next.contains("cannot stage a/b"), "{err_next}");
    }

    #[test]
    fn missing_wrangler_is_reported() {
        let tools = dx_test_scratch::scratch("dx-deploy-").expect("tools");
        let site = site(&SITE);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = pages_deploy_run(
            &launch("main"),
            site.path(),
            &tools.path().join("absent"),
            &env(TOKEN),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 1i32);
        assert!(String::from_utf8_lossy(&err).contains("cannot run wrangler"));
    }

    #[test]
    fn signalled_wrangler_exits_nonzero() {
        let (code, out, err, _) = run_capture("main", &SITE, "kill -9 $$", "production", TOKEN);
        assert_eq!(code, 1i32);
        assert_eq!(out, "");
        assert!(err.contains("wrangler was killed by a signal;"), "{err}");
    }

    #[test]
    fn verify_main_writes_the_manifest_and_rejects_bad_sites() {
        let dir = site(&SITE);
        let out = dx_test_scratch::scratch("dx-deploy-").expect("out");
        let manifest = out.path().join("m.json");
        let argv = |site: &Path, branch: &str| {
            vec![
                "v".to_owned(),
                ACCOUNT.to_owned(),
                "my-site".to_owned(),
                branch.to_owned(),
                "main".to_owned(),
                site.to_string_lossy().into_owned(),
                manifest.to_string_lossy().into_owned(),
            ]
        };
        assert_eq!(cloudflare_pages_verify_main(&argv(dir.path(), "dev")), 0i32);
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&manifest).expect("read")).expect("json");
        assert_eq!(value["intent"], "preview");
        assert_eq!(value["project"], "my-site");
        assert_eq!(value["files"].as_array().map(Vec::len), Some(3));
        assert_eq!(cloudflare_pages_verify_main(&argv(dir.path(), "--x")), 1i32);
        let bad = site(&[("index.html", "x"), ("_worker.js", "x")]);
        assert_eq!(cloudflare_pages_verify_main(&argv(bad.path(), "dev")), 1i32);
        assert_eq!(cloudflare_pages_verify_main(&["v".to_owned()]), 1i32);
    }
}
