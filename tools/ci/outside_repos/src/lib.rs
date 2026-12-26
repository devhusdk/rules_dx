extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::time::Duration;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use dx_module_bazel::local_rules_dx;
use dx_process_core::capture::{DEFAULT_TIMEOUT, format_duration, run_checked};
use dx_process_core::lifecycle::{Descendants, ProcessTree};
use serde::{Deserialize, Serialize};

pub const REPORT_SCHEMA: u32 = 1;

pub const STEP_TIMEOUT: Duration = Duration::from_secs(3600);

const COMMIT_LENGTH: usize = 40;
const DISPOSABLE: &str = "github-hosted";
const BYTES_PER_MB: u64 = 1_000_000;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repo {
    pub url: String,
    pub commit: String,
    pub languages: Vec<String>,
}

impl Repo {
    #[inline]
    #[must_use]
    pub fn name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or(&self.url)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Clone,
    Init,
    Generate,
    Check,
    Test,
}

impl Step {
    const fn name(self) -> &'static str {
        match self {
            Self::Clone => "clone",
            Self::Init => "init",
            Self::Generate => "generate",
            Self::Check => "check",
            Self::Test => "test",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct StepResult {
    pub step: Step,
    pub passed: bool,
    pub cold_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warm_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Fetched {
    pub external_repos: u64,
    pub downloaded_bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct RepoResult {
    pub name: String,
    pub url: String,
    pub commit: String,
    pub languages: Vec<String>,
    pub passed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_failing_step: Option<Step>,
    pub steps: Vec<StepResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetched: Option<Fetched>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct LanguageResult {
    pub passed: u64,
    pub repos: u64,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema: u32,
    pub repos: Vec<RepoResult>,
    pub languages: BTreeMap<String, LanguageResult>,
}

#[derive(Debug)]
pub struct Runner {
    pub dx: PathBuf,
    pub rules_dx: PathBuf,
    pub out: PathBuf,
    pub path: OsString,
    pub runner_environment: Option<OsString>,
    pub scratch: Option<PathBuf>,
    pub step_timeout: Duration,
}

#[derive(Default, Deserialize)]
struct Event {
    #[serde(default, rename = "event")]
    kind: String,
    #[serde(default)]
    severity: String,
    code: Option<String>,
    tool: Option<String>,
    message: Option<String>,
}

struct Log {
    stderr: PathBuf,
    stdout: PathBuf,
}

struct Workspace {
    root: PathBuf,
}

impl Workspace {
    fn repo(&self) -> PathBuf {
        self.root.join("repo")
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }
}

#[inline]
pub fn parse_list(text: &str) -> Result<Vec<Repo>, String> {
    let repos: Vec<Repo> =
        serde_json::from_str(text).map_err(|error| format!("the repo list is invalid: {error}"))?;
    let known: BTreeSet<&str> = dx_families::quality_marks()
        .iter()
        .map(|marks| marks.language.as_str())
        .collect();
    let mut names = BTreeSet::new();
    for repo in &repos {
        let url = &repo.url;
        if repo.commit.len() != COMMIT_LENGTH
            || !repo.commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(format!(
                "{url}: commit {} is not a full commit id",
                repo.commit
            ));
        }
        if !names.insert(repo.name()) {
            return Err(format!("{url}: another repo is also named {}", repo.name()));
        }
        if repo.languages.is_empty() {
            return Err(format!("{url} lists no language"));
        }
        if let Some(language) = repo
            .languages
            .iter()
            .find(|language| !known.contains(language.as_str()))
        {
            return Err(format!("{url}: rules_dx has no language {language}"));
        }
    }
    Ok(repos)
}

#[inline]
pub fn select(repos: Vec<Repo>, only: &[String]) -> Result<Vec<Repo>, String> {
    if let Some(missing) = only
        .iter()
        .find(|name| !repos.iter().any(|repo| repo.name() == name.as_str()))
    {
        return Err(format!("the repo list has no repo named {missing}"));
    }
    Ok(repos
        .into_iter()
        .filter(|repo| only.is_empty() || only.iter().any(|name| name == repo.name()))
        .collect())
}

impl Report {
    const fn new() -> Self {
        Self {
            schema: REPORT_SCHEMA,
            repos: Vec::new(),
            languages: BTreeMap::new(),
        }
    }

    fn add(&mut self, repo: RepoResult) {
        for language in &repo.languages {
            let row = self.languages.entry(language.clone()).or_default();
            row.repos = row.repos.saturating_add(1);
            row.passed = row.passed.saturating_add(u64::from(repo.passed));
        }
        self.repos.push(repo);
    }

    fn save(&self, out: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|error| format!("cannot write the report as JSON: {error}"))?;
        write(&out.join("report.json"), format!("{json}\n").as_bytes())?;
        write(&out.join("report.md"), self.markdown().as_bytes())
    }

    #[inline]
    #[must_use]
    pub fn passed(&self) -> bool {
        self.repos.iter().all(|repo| repo.passed)
    }

    #[inline]
    #[must_use]
    pub fn markdown(&self) -> String {
        let mut text = String::from(
            "# Outside repos\n\n| Repo | Result | Cold | Warm | External repos | Downloaded |\n| --- | --- | --- | --- | --- | --- |\n",
        );
        text.extend(self.repos.iter().map(|repo| {
            let (external, downloaded) = repo.fetched.map_or_else(
                || ("-".to_owned(), "-".to_owned()),
                |fetched| {
                    let mb = fetched.downloaded_bytes.div_ceil(BYTES_PER_MB);
                    (fetched.external_repos.to_string(), format!("{mb} MB"))
                },
            );
            let cold = repo.steps.iter().map(|step| step.cold_ms).sum();
            let warm = repo.steps.iter().filter_map(|step| step.warm_ms).sum();
            format!(
                "| [{}]({}/tree/{}) | {} | {} | {} | {external} | {downloaded} |\n",
                repo.name,
                repo.url,
                repo.commit,
                outcome(repo),
                seconds(cold),
                seconds(warm),
            )
        }));
        text.push_str("\n| Language | Repos that pass |\n| --- | --- |\n");
        text.extend(self.languages.iter().map(|(language, result)| {
            format!("| {language} | {} of {} |\n", result.passed, result.repos)
        }));
        text
    }
}

fn outcome(repo: &RepoResult) -> String {
    let Some(failed) = repo.steps.iter().find(|step| !step.passed) else {
        return "passes".to_owned();
    };
    let failure = failed.failure.as_deref().unwrap_or("no message");
    let cell = failure
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|");
    format!("`{}` fails: {cell}", failed.step.name())
}

fn seconds(millis: u64) -> String {
    format!("{} s", millis.div_ceil(1000))
}

impl Runner {
    #[inline]
    pub fn run(&self, repos: &[Repo]) -> Result<Report, String> {
        if self.runner_environment.as_deref() != Some(OsStr::new(DISPOSABLE)) {
            return Err(format!(
                "refusing to run: code from outside repos can read every file and login of the user that runs it; use a GitHub-hosted runner, in a job without secrets (RUNNER_ENVIRONMENT is not {DISPOSABLE})"
            ));
        }
        let scratch = self
            .scratch
            .clone()
            .unwrap_or_else(|| self.out.join("scratch"));
        create_dir(&scratch)?;
        let mut report = Report::new();
        report.save(&self.out)?;
        for repo in repos {
            let result = self.run_repo(repo, &scratch)?;
            drop(writeln!(
                io::stderr(),
                "{}: {}",
                result.name,
                outcome(&result)
            ));
            report.add(result);
            report.save(&self.out)?;
        }
        Ok(report)
    }

    fn run_repo(&self, repo: &Repo, scratch: &Path) -> Result<RepoResult, String> {
        let root = tempfile::Builder::new()
            .prefix("dx-outside-repo-")
            .tempdir_in(scratch)
            .map_err(|error| format!("create a scratch directory: {error}"))?
            .keep();
        let workspace = Workspace { root };
        let result = self.run_in(repo, &workspace);
        if dx_process::remove_tree(&workspace.root) {
            result
        } else {
            Err(format!("cannot remove {}", workspace.root.display()))
        }
    }

    fn run_in(&self, repo: &Repo, workspace: &Workspace) -> Result<RepoResult, String> {
        for dir in [workspace.repo(), workspace.home(), workspace.tmp()] {
            create_dir(&dir)?;
        }
        let mut steps = vec![self.clone_repo(repo, workspace)?];
        if passed(&steps) {
            steps.push(self.dx(
                repo,
                workspace,
                Step::Init,
                &["init", "--apply", "--no-generate"],
            )?);
        }
        let fetched = if passed(&steps) {
            self.use_checkout(workspace)?;
            steps.push(self.dx(
                repo,
                workspace,
                Step::Generate,
                &["generate", "--apply", "--output=json"],
            )?);
            if passed(&steps) {
                for (step, args) in [
                    (
                        Step::Check,
                        ["check", "--apply", "--output=json"].as_slice(),
                    ),
                    (Step::Test, ["test", "--output=json"].as_slice()),
                ] {
                    let cold = self.dx(repo, workspace, step, args)?;
                    steps.push(if cold.passed {
                        let warm = self.dx(repo, workspace, step, args)?;
                        StepResult {
                            passed: warm.passed,
                            warm_ms: Some(warm.cold_ms),
                            failure: warm.failure,
                            ..cold
                        }
                    } else {
                        cold
                    });
                }
            }
            let counted = self.fetched(workspace);
            drop(run_checked(
                self.command("bazel", workspace).arg("shutdown"),
                DEFAULT_TIMEOUT,
            ));
            counted?
        } else {
            None
        };
        Ok(RepoResult {
            name: repo.name().to_owned(),
            url: repo.url.clone(),
            commit: repo.commit.clone(),
            languages: repo.languages.clone(),
            passed: passed(&steps),
            first_failing_step: steps.iter().find(|step| !step.passed).map(|step| step.step),
            steps,
            fetched,
        })
    }

    fn command(&self, program: impl AsRef<OsStr>, workspace: &Workspace) -> Command {
        let mut command = Command::new(program);
        let _configured: &mut Command = command
            .current_dir(workspace.repo())
            .env_clear()
            .env("PATH", &self.path)
            .env("HOME", workspace.home())
            .env("TMPDIR", workspace.tmp())
            .env("GIT_TERMINAL_PROMPT", "0");
        command
    }

    fn clone_repo(&self, repo: &Repo, workspace: &Workspace) -> Result<StepResult, String> {
        self.step(
            repo,
            Step::Clone,
            [
                ["init", "--quiet"].as_slice(),
                ["fetch", "--quiet", "--depth=1", &repo.url, &repo.commit].as_slice(),
                ["checkout", "--quiet", "--detach", &repo.commit].as_slice(),
            ]
            .map(|args| {
                let mut command = self.command("git", workspace);
                let _configured: &mut Command = command.args(args);
                command
            }),
        )
    }

    fn dx(
        &self,
        repo: &Repo,
        workspace: &Workspace,
        step: Step,
        args: &[&str],
    ) -> Result<StepResult, String> {
        let mut command = self.command(&self.dx, workspace);
        let _configured: &mut Command = command.args(args);
        self.step(repo, step, [command])
    }

    fn step<const N: usize>(
        &self,
        repo: &Repo,
        step: Step,
        commands: [Command; N],
    ) -> Result<StepResult, String> {
        let dir = self.out.join("logs").join(repo.name());
        create_dir(&dir)?;
        let log = Log {
            stderr: dir.join(format!("{}.stderr", step.name())),
            stdout: dir.join(format!("{}.stdout", step.name())),
        };
        write(&log.stderr, b"")?;
        write(&log.stdout, b"")?;
        let start = Instant::now();
        let mut failure = None;
        for mut command in commands {
            failure = self.run_logged(&mut command, &log)?;
            if failure.is_some() {
                break;
            }
        }
        Ok(StepResult {
            step,
            passed: failure.is_none(),
            cold_ms: elapsed(start),
            warm_ms: None,
            failure,
        })
    }

    fn run_logged(&self, command: &mut Command, log: &Log) -> Result<Option<String>, String> {
        let program = command.get_program().display().to_string();
        let _configured: &mut Command = command
            .stdin(Stdio::null())
            .stdout(append(&log.stdout)?)
            .stderr(append(&log.stderr)?);
        let mut tree = match ProcessTree::spawn(command, Descendants::Owned) {
            Ok(tree) => tree,
            Err(error) => return Ok(Some(format!("cannot run {program}: {error}"))),
        };
        let status = tree.wait_within(self.step_timeout);
        tree.kill();
        match status {
            Some(status) if status.success() => Ok(None),
            Some(status) => Ok(Some(failure(
                &read(&log.stdout)?,
                &read(&log.stderr)?,
                &status
                    .code()
                    .map_or_else(|| status.to_string(), |code| format!("exit code {code}")),
            ))),
            None => Ok(Some(format!(
                "timed out after {}",
                format_duration(&self.step_timeout)
            ))),
        }
    }

    fn use_checkout(&self, workspace: &Workspace) -> Result<(), String> {
        let module = workspace.repo().join("MODULE.bazel");
        let text = fs::read_to_string(&module)
            .map_err(|error| format!("read {}: {error}", module.display()))?;
        write(
            &module,
            format!("{text}\n{}", local_rules_dx(&self.rules_dx)).as_bytes(),
        )
    }

    fn fetched(&self, workspace: &Workspace) -> Result<Option<Fetched>, String> {
        let mut command = self.command("bazel", workspace);
        let _configured: &mut Command = command.args(["info", "output_base", "repository_cache"]);
        let Ok(output) = run_checked(&mut command, DEFAULT_TIMEOUT) else {
            return Ok(None);
        };
        let info = output.stdout_text();
        let dir = |key: &str| {
            info.lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
                .map(PathBuf::from)
        };
        let (Some(output_base), Some(repository_cache)) =
            (dir("output_base"), dir("repository_cache"))
        else {
            return Ok(None);
        };
        Ok(Some(Fetched {
            external_repos: count_repos(&output_base.join("external"))?,
            downloaded_bytes: size_of_tree(&repository_cache.join("content_addressable")),
        }))
    }
}

fn passed(steps: &[StepResult]) -> bool {
    steps.iter().all(|step| step.passed)
}

fn elapsed(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn failure(stdout: &str, stderr: &str, status: &str) -> String {
    let events: Vec<Event> = stdout
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    events
        .iter()
        .find(|event| event.kind == "error")
        .or_else(|| {
            events
                .iter()
                .find(|event| event.kind == "diagnostic" && event.severity == "error")
        })
        .and_then(|event| {
            let source = event.code.as_ref().or(event.tool.as_ref())?;
            Some(format!("{source}: {}", event.message.as_ref()?))
        })
        .or_else(|| {
            let (cause, _hint) = stderr.rsplit_once("\nnext: ").unwrap_or((stderr, ""));
            cause
                .lines()
                .rfind(|line| line.starts_with("dx: ") || line.starts_with("fatal: "))
                .or_else(|| cause.lines().rfind(|line| !line.trim().is_empty()))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| status.to_owned())
}

#[inline]
pub fn count_repos(external: &Path) -> Result<u64, String> {
    let unreadable = |error: io::Error| format!("read {}: {error}", external.display());
    let entries = match fs::read_dir(external) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(unreadable(error)),
    };
    let mut repos = 0u64;
    for entry in entries {
        let kind = entry
            .and_then(|found| found.file_type())
            .map_err(unreadable)?;
        repos = repos.saturating_add(u64::from(!kind.is_file()));
    }
    Ok(repos)
}

fn size_of_tree(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            Some(if metadata.is_dir() {
                size_of_tree(&entry.path())
            } else {
                metadata.len()
            })
        })
        .sum()
}

fn create_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| format!("create {}: {error}", dir.display()))
}

fn write(path: &Path, content: &[u8]) -> Result<(), String> {
    fs::write(path, content).map_err(|error| format!("write {}: {error}", path.display()))
}

fn read(path: &Path) -> Result<String, String> {
    fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|error| format!("read {}: {error}", path.display()))
}

fn append(path: &Path) -> Result<File, String> {
    File::options()
        .append(true)
        .open(path)
        .map_err(|error| format!("open {}: {error}", path.display()))
}
