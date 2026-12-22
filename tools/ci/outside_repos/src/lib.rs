extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::time::Duration;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use dx_process_core::capture::{Captured, DEFAULT_TIMEOUT, run_captured, run_checked};
use serde::{Deserialize, Serialize};

pub const REPORT_SCHEMA: u32 = 1;

const COMMIT_LENGTH: usize = 40;
const STEP_TIMEOUT: Duration = Duration::from_secs(3600);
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
    pub scratch: PathBuf,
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

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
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
    #[inline]
    #[must_use]
    pub fn new(repos: Vec<RepoResult>) -> Self {
        let mut languages: BTreeMap<String, LanguageResult> = BTreeMap::new();
        for repo in &repos {
            for language in &repo.languages {
                let row = languages.entry(language.clone()).or_default();
                row.repos = row.repos.saturating_add(1);
                row.passed = row.passed.saturating_add(u64::from(repo.passed));
            }
        }
        Self {
            schema: REPORT_SCHEMA,
            repos,
            languages,
        }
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
        let mut results = Vec::new();
        for repo in repos {
            let result = self.run_repo(repo)?;
            drop(writeln!(
                io::stderr(),
                "{}: {}",
                result.name,
                outcome(&result)
            ));
            results.push(result);
        }
        let report = Report::new(results);
        let json = serde_json::to_string_pretty(&report)
            .map_err(|error| format!("cannot write the report as JSON: {error}"))?;
        write(
            &self.out.join("report.json"),
            format!("{json}\n").as_bytes(),
        )?;
        write(&self.out.join("report.md"), report.markdown().as_bytes())?;
        Ok(report)
    }

    fn run_repo(&self, repo: &Repo) -> Result<RepoResult, String> {
        let root = tempfile::Builder::new()
            .prefix("dx-outside-repo-")
            .tempdir_in(&self.scratch)
            .map_err(|error| format!("create a scratch directory: {error}"))?
            .keep();
        let sandbox = Sandbox { root };
        let result = self.run_in(repo, &sandbox);
        if dx_process::remove_tree(&sandbox.root) {
            result
        } else {
            Err(format!("cannot remove {}", sandbox.root.display()))
        }
    }

    fn run_in(&self, repo: &Repo, sandbox: &Sandbox) -> Result<RepoResult, String> {
        for dir in [sandbox.repo(), sandbox.home(), sandbox.tmp()] {
            create_dir(&dir)?;
        }
        let mut steps = vec![self.clone_repo(repo, sandbox)];
        if passed(&steps) {
            steps.push(self.dx(
                repo,
                sandbox,
                Step::Init,
                &["init", "--apply", "--no-generate"],
            )?);
        }
        let mut fetched = None;
        if passed(&steps) {
            self.use_checkout(sandbox)?;
            steps.push(self.dx(
                repo,
                sandbox,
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
                    let cold = self.dx(repo, sandbox, step, args)?;
                    steps.push(if cold.passed {
                        let warm = self.dx(repo, sandbox, step, args)?;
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
            fetched = self.fetched(sandbox);
            drop(run_checked(
                self.command("bazel", sandbox).arg("shutdown"),
                DEFAULT_TIMEOUT,
            ));
        }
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

    fn command(&self, program: impl AsRef<std::ffi::OsStr>, sandbox: &Sandbox) -> Command {
        let mut command = Command::new(program);
        let _configured: &mut Command = command
            .current_dir(sandbox.repo())
            .env_clear()
            .env("PATH", &self.path)
            .env("HOME", sandbox.home())
            .env("TMPDIR", sandbox.tmp())
            .env("GIT_TERMINAL_PROMPT", "0");
        command
    }

    fn clone_repo(&self, repo: &Repo, sandbox: &Sandbox) -> StepResult {
        let start = Instant::now();
        let failure = [
            ["init", "--quiet"].as_slice(),
            ["fetch", "--quiet", "--depth=1", &repo.url, &repo.commit].as_slice(),
            ["checkout", "--quiet", "--detach", &repo.commit].as_slice(),
        ]
        .into_iter()
        .find_map(|args| {
            run_checked(self.command("git", sandbox).args(args), STEP_TIMEOUT)
                .err()
                .map(|error| error.to_string())
        });
        StepResult {
            step: Step::Clone,
            passed: failure.is_none(),
            cold_ms: elapsed(start),
            warm_ms: None,
            failure,
        }
    }

    fn dx(
        &self,
        repo: &Repo,
        sandbox: &Sandbox,
        step: Step,
        args: &[&str],
    ) -> Result<StepResult, String> {
        let start = Instant::now();
        let ran = run_captured(self.command(&self.dx, sandbox).args(args), STEP_TIMEOUT);
        let cold_ms = elapsed(start);
        let failure = match ran {
            Ok(done) => {
                self.log(repo, step, &done)?;
                (!done.success()).then(|| failure(&done))
            }
            Err(error) => Some(error.to_string()),
        };
        Ok(StepResult {
            step,
            passed: failure.is_none(),
            cold_ms,
            warm_ms: None,
            failure,
        })
    }

    fn log(&self, repo: &Repo, step: Step, done: &Captured) -> Result<(), String> {
        let dir = self.out.join("logs").join(repo.name());
        create_dir(&dir)?;
        write(&dir.join(format!("{}.stdout", step.name())), &done.stdout)?;
        write(&dir.join(format!("{}.stderr", step.name())), &done.stderr)
    }

    fn use_checkout(&self, sandbox: &Sandbox) -> Result<(), String> {
        let module = sandbox.repo().join("MODULE.bazel");
        let text = fs::read_to_string(&module)
            .map_err(|error| format!("read {}: {error}", module.display()))?;
        let checkout = self.rules_dx.display().to_string();
        write(
            &module,
            format!(
                "{text}\nlocal_path_override(module_name = \"rules_dx\", path = {checkout:?})\n"
            )
            .as_bytes(),
        )
    }

    fn fetched(&self, sandbox: &Sandbox) -> Option<Fetched> {
        let mut command = self.command("bazel", sandbox);
        let _configured: &mut Command = command.args(["info", "output_base", "repository_cache"]);
        let info = run_checked(&mut command, DEFAULT_TIMEOUT)
            .ok()?
            .stdout_text();
        let dir = |key: &str| {
            info.lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
                .map(PathBuf::from)
        };
        Some(Fetched {
            external_repos: count_repos(&dir("output_base")?.join("external")),
            downloaded_bytes: size_of_tree(&dir("repository_cache")?.join("content_addressable")),
        })
    }
}

fn passed(steps: &[StepResult]) -> bool {
    steps.iter().all(|step| step.passed)
}

fn elapsed(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn failure(done: &Captured) -> String {
    let stdout = done.stdout_text();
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
            done.stderr_text()
                .lines()
                .rfind(|line| !line.trim().is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| format!("exit code {}", done.shell_code()))
}

fn count_repos(external: &Path) -> u64 {
    let repos = fs::read_dir(external)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_file()))
        .count();
    u64::try_from(repos).unwrap_or(u64::MAX)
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
