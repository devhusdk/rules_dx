extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::time::Duration;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::Instant;

use dx_families::{AllowValue, AllowWarnings};
use dx_module_bazel::{
    Call, ModuleFile, NewAttribute, loaded_calls, local_rules_dx, starlark_string,
};
use dx_process_core::capture::{DEFAULT_TIMEOUT, format_duration, run_checked};
use dx_process_core::lifecycle::{Descendants, ProcessTree};
use serde::{Deserialize, Serialize};

pub const REPORT_SCHEMA: u32 = 1;

pub const STEP_TIMEOUT: Duration = Duration::from_secs(3600);

pub const REPO_TIMEOUT: Duration = Duration::from_secs(18_000);

const DUMP_GRACE: Duration = Duration::from_secs(3);
const BUILD: &[&str] = &["build", "--output=json"];
const INCOMPLETE_COLLECTION: &str = "incomplete_collection";
const BUILD_PAST_FAILURES: &[&str] = &["build", "--output=json", "--", "--keep_going"];
const COMMIT_LENGTH: usize = 40;
const DISPOSABLE: &str = "github-hosted";
const BYTES_PER_MB: u64 = 1_000_000;
const FIRST_RUN: &[&str] = &["init", "--apply", "--output=json"];
const LATER_RUN: &[&str] = &["generate", "--apply", "--output=json"];

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repo {
    pub url: String,
    pub commit: String,
    pub languages: Vec<String>,
    #[serde(default)]
    pub expect_failed_tests: Vec<FailedTest>,
    #[serde(default)]
    pub expect_failed_builds: Vec<FailedBuild>,
    #[serde(default)]
    pub expect_findings: Option<ExpectFindings>,
    #[serde(default)]
    pub unmasked_findings: Vec<UnmaskedFinding>,
    #[serde(default)]
    pub user_steps: Vec<UserStep>,
    #[serde(default)]
    pub user_moves: Vec<UserMove>,
    #[serde(default)]
    pub accept_licenses: Vec<String>,
    #[serde(default)]
    pub allow_warnings: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectFindings {
    pub tools: BTreeSet<String>,
    pub reason: String,
}

impl ExpectFindings {
    fn text(&self) -> String {
        let tools: Vec<&str> = self.tools.iter().map(String::as_str).collect();
        format!("{}: {}", tools.join(", "), self.reason)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnmaskedFinding {
    pub path: String,
    pub tool: String,
    pub reason: String,
}

impl UnmaskedFinding {
    fn text(&self) -> String {
        format!("{} {}: {}", self.path, self.tool, self.reason)
    }

    fn matches(&self, event: &Event) -> bool {
        event.path.as_ref() == Some(&self.path) && event.tool.as_ref() == Some(&self.tool)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FailedBuild {
    pub target: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FailedTest {
    pub target: String,
    pub case: String,
    pub reason: String,
}

impl FailedBuild {
    fn text(&self) -> String {
        format!("{}: {}", self.target, self.reason)
    }
}

impl FailedTest {
    fn text(&self) -> String {
        format!("{} {}: {}", self.target, self.case, self.reason)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserStep {
    pub path: String,
    pub line: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserMove {
    pub from: String,
    pub to: String,
    pub reason: String,
}

impl UserMove {
    fn command(&self) -> String {
        format!("git mv {} {}", self.from, self.to)
    }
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
    UserSteps,
    Generate,
    Baseline,
    Check,
    AllowWarnings,
    Build,
    Test,
}

impl Step {
    const fn name(self) -> &'static str {
        match self {
            Self::Clone => "clone",
            Self::Init => "init",
            Self::UserSteps => "user_steps",
            Self::Generate => "generate",
            Self::Baseline => "baseline",
            Self::Check => "check",
            Self::AllowWarnings => "allow_warnings",
            Self::Build => "build",
            Self::Test => "test",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct StepResult {
    pub step: Step,
    pub passed: bool,
    pub cold_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warm_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub errors: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Fetched {
    pub external_repos: u64,
    pub downloaded_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RepoResult {
    pub name: String,
    pub url: String,
    pub commit: String,
    pub languages: Vec<String>,
    pub finished: bool,
    pub passed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub expect_failed_tests: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub expect_failed_builds: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expect_findings: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unmasked_findings: Vec<String>,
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

#[derive(Clone, Debug, Serialize)]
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
    pub android_home: Option<OsString>,
    pub scratch: Option<PathBuf>,
    pub step_timeout: Duration,
    pub repo_timeout: Duration,
    pub wait: Wait,
    pub settle: Settle,
}

pub type Wait = fn(&mut ProcessTree, &Command, Duration) -> Option<ExitStatus>;

pub type Settle = fn(&[PathBuf]);

#[inline]
pub fn dump_grace(_server_dirs: &[PathBuf]) {
    thread::sleep(DUMP_GRACE);
}

#[inline]
#[must_use]
pub fn wait_within(tree: &mut ProcessTree, _step: &Command, limit: Duration) -> Option<ExitStatus> {
    tree.wait_within(limit)
}

#[derive(Deserialize)]
struct Skipped {
    labels: Vec<String>,
}

#[derive(Deserialize)]
struct FailingCase {
    name: String,
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "event")]
    name: String,
    #[serde(default)]
    severity: String,
    code: Option<String>,
    tool: Option<String>,
    message: Option<String>,
    kind: Option<String>,
    path: Option<String>,
    fix: Option<Fix>,
    target: Option<String>,
    status: Option<String>,
    cases_error: Option<usize>,
    cases_failed: Option<usize>,
    #[serde(default)]
    failing_cases: Vec<FailingCase>,
    category: Option<String>,
    action: Option<Action>,
    effect: Option<String>,
    reason: Option<String>,
    phase: Option<String>,
    correlation: Option<String>,
    #[serde(default)]
    skipped: Vec<Skipped>,
    exit_code: Option<i32>,
    results_complete: Option<bool>,
}

#[derive(Deserialize)]
struct Action {
    mnemonic: Option<String>,
}

#[derive(Deserialize)]
struct Fix {
    path: String,
    directive: String,
}

impl Event {
    fn is_failure(&self) -> bool {
        matches!(self.name.as_str(), "error" | "build_failure")
    }

    fn finding(&self) -> Finding {
        Finding {
            path: self.path.clone(),
            tool: self.tool.clone(),
            severity: self.severity.clone(),
        }
    }

    fn cases_red(&self) -> usize {
        self.cases_failed
            .unwrap_or(0)
            .saturating_add(self.cases_error.unwrap_or(0))
    }

    fn is_problem(&self) -> bool {
        self.name == "diagnostic" && matches!(self.severity.as_str(), "warning" | "error")
    }

    fn asks_for(&self, step: &UserStep) -> bool {
        self.fix
            .as_ref()
            .is_some_and(|fix| fix.path == step.path && fix.directive == step.line)
    }

    fn asks_to_move(&self, step: &UserMove) -> bool {
        let command = step.command();
        self.message
            .as_ref()
            .is_some_and(|message| message.ends_with(&command))
    }

    fn text(&self) -> String {
        let source = [&self.code, &self.tool]
            .into_iter()
            .flatten()
            .next()
            .unwrap_or(&self.name);
        let detail = self.message.as_ref().or(self.category.as_ref());
        let detail = detail.map_or("no message", String::as_str);
        if self.name == "build_failure" {
            let target = self.target.as_deref().unwrap_or("an unknown target");
            return format!("build_failure: {target}: {detail}");
        }
        format!("{source}: {detail}")
    }
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct Finding {
    path: Option<String>,
    tool: Option<String>,
    severity: String,
}

struct Judge<'run> {
    workspace: &'run Workspace,
    own: BTreeSet<String>,
    known: BTreeSet<Finding>,
    expected: Option<&'run ExpectFindings>,
    unmasked: &'run [UnmaskedFinding],
    builds: &'run [FailedBuild],
}

enum Rule<'run> {
    ExitCode,
    Events,
    Tests(&'run [FailedTest], &'run [FailedBuild]),
    Builds(&'run [FailedBuild]),
    Warnings,
    UserSteps(&'run Repo),
    Baseline(&'run [FailedTest], &'run [FailedBuild]),
    Findings(&'run Judge<'run>),
}

impl Rule<'_> {
    const fn judges_red(&self) -> bool {
        match self {
            Self::ExitCode | Self::Events => false,
            Self::Warnings | Self::UserSteps(_) | Self::Baseline(..) => true,
            Self::Findings(judge) => judge.expected.is_some(),
            Self::Tests(tests, builds) => !tests.is_empty() || !builds.is_empty(),
            Self::Builds(expected) => !expected.is_empty(),
        }
    }
}

type Save<'run> = dyn Fn(&[StepResult]) -> Result<(), String> + 'run;

struct Log {
    stderr: PathBuf,
    stdout: PathBuf,
}

struct Workspace {
    root: PathBuf,
    deadline: Instant,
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
        if repo
            .expect_findings
            .iter()
            .map(|expected| &expected.reason)
            .chain(repo.expect_failed_tests.iter().map(|test| &test.reason))
            .chain(repo.expect_failed_builds.iter().map(|build| &build.reason))
            .chain(repo.unmasked_findings.iter().map(|entry| &entry.reason))
            .chain(repo.user_steps.iter().map(|step| &step.reason))
            .chain(repo.user_moves.iter().map(|step| &step.reason))
            .chain(&repo.allow_warnings)
            .any(|reason| reason.trim().is_empty())
        {
            return Err(format!("{url}: an exception has no reason"));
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
        for repo in &self.repos {
            for step in &repo.steps {
                text.extend(step.errors.iter().map(|(kind, messages)| {
                    let lines = messages
                        .iter()
                        .map(|message| format!("    {}", one_line(message)))
                        .collect::<Vec<_>>()
                        .join("\n");
                    format!(
                        "\n## {}: {} {kind} from {}\n\n{lines}\n",
                        repo.name,
                        messages.len(),
                        step.step.name(),
                    )
                }));
            }
        }
        text
    }
}

fn outcome(repo: &RepoResult) -> String {
    let Some(failed) = repo.steps.iter().find(|step| !step.passed) else {
        if !repo.finished {
            let last = repo.steps.last().map_or("nothing", |step| step.step.name());
            return format!("stopped after `{last}`");
        }
        let findings = repo
            .expect_findings
            .iter()
            .map(|findings| format!("expected findings: {}", cell(findings)));
        let tests = repo
            .expect_failed_tests
            .iter()
            .map(|test| format!("an expected test failure: {}", cell(test)));
        let builds = repo
            .expect_failed_builds
            .iter()
            .map(|build| format!("an expected build failure: {}", cell(build)));
        let unmasked = repo
            .unmasked_findings
            .iter()
            .map(|finding| format!("an unmasked finding: {}", cell(finding)));
        let expected: Vec<String> = findings
            .chain(unmasked)
            .chain(builds)
            .chain(tests)
            .collect();
        if expected.is_empty() {
            return "passes".to_owned();
        }
        return format!("passes with {}", expected.join("; "));
    };
    let failure = failed.failure.as_deref().unwrap_or("no message");
    format!("`{}` fails: {}", failed.step.name(), cell(failure))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cell(text: &str) -> String {
    one_line(text).replace('|', "\\|")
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
            let result = self.run_repo(repo, &scratch, &|steps| {
                let mut partial = report.clone();
                partial.add(repo_result(repo, steps.to_vec(), None, false));
                partial.save(&self.out)
            })?;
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

    fn run_repo(&self, repo: &Repo, scratch: &Path, save: &Save<'_>) -> Result<RepoResult, String> {
        let deadline = Instant::now() + self.repo_timeout;
        let root = tempfile::Builder::new()
            .prefix("dx-outside-repo-")
            .tempdir_in(scratch)
            .map_err(|error| format!("create a scratch directory: {error}"))?
            .keep();
        let workspace = Workspace { root, deadline };
        let result = self.run_in(repo, &workspace, save);
        match dx_process::remove_tree(&workspace.root) {
            Ok(()) => result,
            Err(error) => Err(format!(
                "cannot remove {}: {error}",
                workspace.root.display()
            )),
        }
    }

    fn run_in(
        &self,
        repo: &Repo,
        workspace: &Workspace,
        save: &Save<'_>,
    ) -> Result<RepoResult, String> {
        for dir in [workspace.repo(), workspace.home(), workspace.tmp()] {
            create_dir(&dir)?;
        }
        let mut steps = vec![self.clone_repo(repo, workspace)?];
        save(&steps)?;
        if passed(&steps) {
            let host = cfg!(windows).then_some("visual-studio-build-tools");
            let accepted: Vec<String> = repo
                .accept_licenses
                .iter()
                .map(String::as_str)
                .chain(host)
                .map(|id| format!("--accept-license={id}"))
                .collect();
            let mut init = vec!["init", "--apply", "--no-generate"];
            init.extend(accepted.iter().map(String::as_str));
            steps.push(self.dx(repo, workspace, Step::Init, &init, &Rule::ExitCode)?);
            save(&steps)?;
        }
        let fetched = if passed(&steps) {
            self.use_checkout(workspace)?;
            if self.add_user_steps(repo, workspace, &mut steps)? {
                save(&steps)?;
                if steps.iter().any(|step| step.step == Step::UserSteps) {
                    self.keep_profile(repo, workspace, Step::UserSteps)?;
                }
                let args = if repo.user_steps.is_empty() && repo.user_moves.is_empty() {
                    FIRST_RUN
                } else {
                    LATER_RUN
                };
                steps.push(self.generate(repo, workspace, Step::Generate, args, &Rule::Events)?);
            }
            save(&steps)?;
            if passed(&steps) {
                self.use_dx(repo, workspace, &mut steps, save)?;
            }
            let counted = self.after_steps(repo, workspace, &steps);
            drop(run_checked(
                self.command("bazel", workspace).arg("shutdown"),
                DEFAULT_TIMEOUT,
            ));
            counted?
        } else {
            None
        };
        Ok(repo_result(repo, steps, fetched, true))
    }

    fn use_dx(
        &self,
        repo: &Repo,
        workspace: &Workspace,
        steps: &mut Vec<StepResult>,
        save: &Save<'_>,
    ) -> Result<(), String> {
        self.allow_warnings(repo, workspace, steps)?;
        save(steps)?;
        let own = self.own_files(workspace)?;
        let expected = repo.expect_findings.as_ref();
        let known = if expected.is_some() {
            steps.push(self.dx(
                repo,
                workspace,
                Step::Baseline,
                &["check", "--output=json", "--max-findings=0"],
                &Rule::Baseline(&repo.expect_failed_tests, &repo.expect_failed_builds),
            )?);
            save(steps)?;
            self.keep_profile(repo, workspace, Step::Baseline)?;
            self.events(repo, Step::Baseline)?
                .iter()
                .filter(|event| event.name == "diagnostic")
                .map(Event::finding)
                .collect()
        } else {
            BTreeSet::new()
        };
        let findings = Rule::Findings(&Judge {
            workspace,
            own,
            known,
            expected,
            unmasked: &repo.unmasked_findings,
            builds: &repo.expect_failed_builds,
        });
        let build = if repo.expect_failed_builds.is_empty() {
            BUILD
        } else {
            BUILD_PAST_FAILURES
        };
        for (step, args, rule) in [
            (
                Step::Check,
                ["check", "--apply", "--output=json", "--max-findings=0"].as_slice(),
                &findings,
            ),
            (
                Step::Build,
                build,
                &Rule::Builds(&repo.expect_failed_builds),
            ),
            (
                Step::Test,
                ["test", "--output=json"].as_slice(),
                &Rule::Tests(&repo.expect_failed_tests, &repo.expect_failed_builds),
            ),
        ] {
            let mut cold = self.dx(repo, workspace, step, args, rule)?;
            if step == Step::Build && cold.passed {
                cold.failure = self.nothing_built(repo, workspace)?;
                cold.passed = cold.failure.is_none();
            }
            steps.push(cold.clone());
            save(steps)?;
            if cold.passed {
                let warm = self.dx(repo, workspace, step, args, rule)?;
                let _cold = steps.pop();
                steps.push(StepResult {
                    passed: warm.passed,
                    warm_ms: Some(warm.cold_ms),
                    failure: warm.failure,
                    ..cold
                });
                save(steps)?;
            }
        }
        Ok(())
    }

    fn nothing_built(&self, repo: &Repo, workspace: &Workspace) -> Result<Option<String>, String> {
        let mut query = self.command("bazel", workspace);
        let _configured: &mut Command = query.args([
            "query",
            "--noshow_progress",
            r"kind(rule, //...) except attr(tags, '\bmanual\b', //...)",
        ]);
        let listed = match run_checked(&mut query, DEFAULT_TIMEOUT) {
            Ok(output) => output.stdout_text(),
            Err(error) => return Ok(Some(format!("cannot list the targets: {error}"))),
        };
        let skipped: BTreeSet<String> = self
            .events(repo, Step::Build)?
            .into_iter()
            .filter(|event| event.code.as_deref() == Some("targets_skipped"))
            .flat_map(|event| event.skipped)
            .flat_map(|group| group.labels)
            .collect();
        Ok(listed
            .lines()
            .all(|label| skipped.contains(label))
            .then(|| "dx build has no target to build".to_owned()))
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
        if let Some(sdk) = &self.android_home {
            let _android: &mut Command = command.env("ANDROID_HOME", sdk);
        }
        if cfg!(windows) {
            for name in [
                "ALLUSERSPROFILE",
                "BAZEL_SH",
                "BAZEL_VC",
                "ComSpec",
                "NUMBER_OF_PROCESSORS",
                "PATHEXT",
                "PROCESSOR_ARCHITECTURE",
                "ProgramData",
                "ProgramFiles",
                "ProgramFiles(x86)",
                "ProgramW6432",
                "SystemDrive",
                "SystemRoot",
                "USERNAME",
                "windir",
            ] {
                if let Some(value) = std::env::var_os(name) {
                    let _set: &mut Command = command.env(name, value);
                }
            }
            let _windows: &mut Command = command
                .env("USERPROFILE", workspace.home())
                .env("APPDATA", workspace.home().join("AppData/Roaming"))
                .env("LOCALAPPDATA", workspace.home().join("AppData/Local"))
                .env("TEMP", workspace.tmp())
                .env("TMP", workspace.tmp());
        }
        command
    }

    fn clone_repo(&self, repo: &Repo, workspace: &Workspace) -> Result<StepResult, String> {
        self.step(
            repo,
            workspace,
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
            &Rule::ExitCode,
        )
    }

    fn add_user_steps(
        &self,
        repo: &Repo,
        workspace: &Workspace,
        steps: &mut Vec<StepResult>,
    ) -> Result<bool, String> {
        if repo.user_steps.is_empty() && repo.user_moves.is_empty() {
            return Ok(true);
        }
        let rule = Rule::UserSteps(repo);
        steps.push(self.generate(repo, workspace, Step::UserSteps, FIRST_RUN, &rule)?);
        if not_asked(repo, &self.events(repo, Step::UserSteps)?).is_some() {
            return Ok(false);
        }
        for step in &repo.user_steps {
            add_line(&workspace.repo().join(&step.path), &step.line)?;
        }
        for moved in &repo.user_moves {
            run_checked(
                self.command("git", workspace)
                    .args(["mv", "--", &moved.from, &moved.to]),
                DEFAULT_TIMEOUT,
            )
            .map(drop)
            .map_err(|error| format!("{}: {error}", moved.command()))?;
        }
        Ok(true)
    }

    fn allow_warnings(
        &self,
        repo: &Repo,
        workspace: &Workspace,
        steps: &mut Vec<StepResult>,
    ) -> Result<(), String> {
        if repo.allow_warnings.is_none() {
            return Ok(());
        }
        let mut allowed = BTreeSet::new();
        let mut spent = 0u64;
        loop {
            let mut result =
                self.dx(repo, workspace, Step::AllowWarnings, BUILD, &Rule::Warnings)?;
            spent = spent.saturating_add(result.cold_ms);
            result.cold_ms = spent;
            let events = self.events(repo, Step::AllowWarnings)?;
            let asked = events
                .iter()
                .any(|event| event.code.as_deref() == Some("warnings_as_errors"));
            let mut added = false;
            if result.passed && asked {
                for (target, mnemonic) in events
                    .iter()
                    .filter(|event| {
                        event.name == "build_failure"
                            && event.category.as_deref() != Some("target_not_built")
                    })
                    .filter_map(|event| {
                        let mnemonic = event.action.as_ref().and_then(|a| a.mnemonic.as_deref());
                        Some((event.target.as_deref()?, mnemonic))
                    })
                {
                    let rule = rule_of(target);
                    if allowed.insert((rule.to_owned(), mnemonic.map(str::to_owned))) {
                        result.failure = allow_rule(&workspace.repo(), rule, mnemonic)?;
                        result.passed = result.failure.is_none();
                        added = result.passed;
                    }
                }
                if result.passed && !added {
                    result.failure =
                        Some("dx still asks to allow warnings that are allowed".to_owned());
                }
            } else if result.passed && allowed.is_empty() {
                result.failure = Some("dx does not ask to allow warnings".to_owned());
            }
            result.passed = result.failure.is_none();
            if !added {
                steps.push(result);
                return Ok(());
            }
        }
    }

    fn generate(
        &self,
        repo: &Repo,
        workspace: &Workspace,
        step: Step,
        args: &[&str],
        rule: &Rule<'_>,
    ) -> Result<StepResult, String> {
        let mut result = self.dx(repo, workspace, step, args, rule)?;
        if !result.passed {
            for event in self
                .events(repo, step)?
                .iter()
                .filter(|event| event.is_failure())
            {
                let kind = event.kind.as_ref().or(event.code.as_ref());
                result
                    .errors
                    .entry(kind.unwrap_or(&event.name).clone())
                    .or_default()
                    .push(event.text());
            }
        }
        Ok(result)
    }

    fn events(&self, repo: &Repo, step: Step) -> Result<Vec<Event>, String> {
        let stdout = read(&self.log(repo, step).stdout)?;
        Ok(parse_events(&stdout).filter_map(Result::ok).collect())
    }

    fn own_files(&self, workspace: &Workspace) -> Result<BTreeSet<String>, String> {
        let list = |args: &[&str]| -> Result<BTreeSet<String>, String> {
            let output = run_checked(self.command("git", workspace).args(args), DEFAULT_TIMEOUT)
                .map_err(|error| format!("cannot list the files of the repository: {error}"))?;
            Ok(output
                .stdout_text()
                .split_terminator('\0')
                .map(str::to_owned)
                .collect())
        };
        let committed = list(&["ls-tree", "-r", "--name-only", "-z", "HEAD"])?;
        let written = list(&["diff", "--name-only", "--no-renames", "-z", "HEAD"])?;
        Ok(committed.difference(&written).cloned().collect())
    }

    fn dx(
        &self,
        repo: &Repo,
        workspace: &Workspace,
        step: Step,
        args: &[&str],
        rule: &Rule<'_>,
    ) -> Result<StepResult, String> {
        let mut command = self.command(&self.dx, workspace);
        let _configured: &mut Command = command.args(args);
        self.step(repo, workspace, step, [command], rule)
    }

    fn log(&self, repo: &Repo, step: Step) -> Log {
        let dir = self.out.join("logs").join(repo.name());
        Log {
            stderr: dir.join(format!("{}.stderr", step.name())),
            stdout: dir.join(format!("{}.stdout", step.name())),
        }
    }

    fn step<const N: usize>(
        &self,
        repo: &Repo,
        workspace: &Workspace,
        step: Step,
        commands: [Command; N],
        rule: &Rule<'_>,
    ) -> Result<StepResult, String> {
        create_dir(&self.out.join("logs").join(repo.name()))?;
        let log = self.log(repo, step);
        write(&log.stderr, b"")?;
        write(&log.stdout, b"")?;
        let start = Instant::now();
        let mut failure = None;
        for mut command in commands {
            failure = self.run_logged(&mut command, &log, rule, workspace.deadline)?;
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
            errors: BTreeMap::new(),
        })
    }

    fn run_logged(
        &self,
        command: &mut Command,
        log: &Log,
        rule: &Rule<'_>,
        deadline: Instant,
    ) -> Result<Option<String>, String> {
        let program = command.get_program().display().to_string();
        let _configured: &mut Command = command
            .stdin(Stdio::null())
            .stdout(append(&log.stdout)?)
            .stderr(append(&log.stderr)?);
        let mut tree = match ProcessTree::spawn(command, Descendants::Owned) {
            Ok(tree) => tree,
            Err(error) => return Ok(Some(format!("cannot run {program}: {error}"))),
        };
        let left = deadline.saturating_duration_since(Instant::now());
        let status = (self.wait)(&mut tree, command, left.min(self.step_timeout));
        if status.is_none() {
            dump_bazel_servers(command, log, self.settle)?;
        }
        tree.kill();
        match status {
            Some(status) => {
                let stdout = read(&log.stdout)?;
                if status.success() || rule.judges_red() {
                    self.fault(rule, status, &stdout)
                } else {
                    Ok(Some(failure(&stdout, &read(&log.stderr)?, status)))
                }
            }
            None if left < self.step_timeout => Ok(Some(format!(
                "used up the {} that the repository has for all steps",
                format_duration(&self.repo_timeout)
            ))),
            None => Ok(Some(format!(
                "timed out after {}",
                format_duration(&self.step_timeout)
            ))),
        }
    }

    fn fault(
        &self,
        rule: &Rule<'_>,
        status: ExitStatus,
        stdout: &str,
    ) -> Result<Option<String>, String> {
        if matches!(rule, Rule::ExitCode) {
            return Ok(None);
        }
        let events = match parse_events(stdout).collect::<serde_json::Result<Vec<_>>>() {
            Ok(events) => events,
            Err(error) => {
                return Ok(Some(format!("an event is unreadable ({status}): {error}")));
            }
        };
        if let Rule::UserSteps(repo) = rule {
            return Ok(other_than_asked(repo, &events, status));
        }
        if matches!(rule, Rule::Warnings) {
            return Ok(cut_off(&events, status));
        }
        if let Rule::Tests(tests, builds) = rule
            && rule.judges_red()
        {
            return Ok(other_failed_tests(tests, builds, &events, status));
        }
        if let Rule::Builds(expected @ [_, ..]) = rule {
            return Ok(other_failed_builds(expected, &events, status));
        }
        let judged_later = matches!(rule, Rule::Baseline([_, ..], _));
        let named = match rule {
            Rule::Findings(judge) => judge.builds,
            Rule::Baseline(_, builds) => *builds,
            _ => &[],
        };
        let past: &[FailedBuild] = if events.iter().any(|event| fails_as_named(named, event)) {
            named
        } else {
            &[]
        };
        let stopped = if past.is_empty() {
            broken(&events, status, judged_later)
        } else {
            broken_past(past, &events, status, judged_later)
        };
        if stopped.is_some() {
            return Ok(stopped);
        }
        if matches!(rule, Rule::Events | Rule::Tests(..) | Rule::Builds(_)) {
            return Ok(None);
        }
        if past.is_empty()
            && let Some(incomplete) = incomplete(&events)
        {
            return Ok(Some(incomplete));
        }
        let Rule::Findings(Judge {
            workspace,
            own,
            known,
            expected,
            unmasked,
            ..
        }) = rule
        else {
            let tests_failed = judged_later
                && events
                    .iter()
                    .any(|event| event.code.as_deref() == Some("tests_failed"));
            return Ok(
                (!tests_failed && !matches!(status.code(), Some(0i32 | 1i32)))
                    .then(|| format!("findings do not explain the {status}")),
            );
        };
        if let Some(refused) = refused(&events, !past.is_empty()) {
            return Ok(Some(refused));
        }
        let unchanged = self.own_files(workspace)?;
        let foreign = events
            .iter()
            .filter(|event| event.name == "diagnostic")
            .find(|event| {
                event.path.as_ref().map_or_else(
                    || !status.success(),
                    |path| {
                        !own.contains(path)
                            || !(unchanged.contains(path)
                                || known.contains(&event.finding())
                                || unmasked.iter().any(|entry| entry.matches(event)))
                    },
                )
            });
        if let Some(finding) = foreign {
            let path = finding.path.as_deref().unwrap_or("no file");
            return Ok(Some(format!(
                "a finding is not from the repository's own text ({path}): {}",
                finding.text()
            )));
        }
        let stale = unmasked.iter().find(|entry| {
            unchanged.contains(&entry.path)
                || !events
                    .iter()
                    .any(|event| event.name == "diagnostic" && entry.matches(event))
        });
        if let Some(entry) = stale {
            return Ok(Some(format!(
                "no rewrite unmasked this finding; remove it from unmasked_findings ({} {})",
                entry.path, entry.tool
            )));
        }
        let unnamed = expected.and_then(|expected| {
            events
                .iter()
                .filter(|event| event.is_problem())
                .find(|event| {
                    !event
                        .tool
                        .as_ref()
                        .is_some_and(|tool| expected.tools.contains(tool))
                })
        });
        if let Some(finding) = unnamed {
            return Ok(Some(format!(
                "expect_findings does not name the tool of a finding ({}): {}",
                finding.path.as_deref().unwrap_or("no file"),
                finding.text()
            )));
        }
        Ok(if status.success() {
            expected.map(|_| "the check has no findings; remove expect_findings".to_owned())
        } else {
            unexplained(&events, status)
        })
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

    fn after_steps(
        &self,
        repo: &Repo,
        workspace: &Workspace,
        steps: &[StepResult],
    ) -> Result<Option<Fetched>, String> {
        let Some((output_base, repository_cache)) = self.bazel_dirs(workspace) else {
            return Ok(None);
        };
        if !passed(steps) {
            let logs = self.out.join("logs").join(repo.name());
            keep_worker_logs(&output_base, &logs.join("bazel-workers"))?;
        }
        Ok(Some(Fetched {
            external_repos: count_repos(&output_base.join("external"))?,
            downloaded_bytes: size_of_tree(&repository_cache.join("content_addressable")),
        }))
    }

    fn keep_profile(&self, repo: &Repo, workspace: &Workspace, step: Step) -> Result<(), String> {
        let Some((output_base, _)) = self.bazel_dirs(workspace) else {
            return Ok(());
        };
        let profile = output_base.join("command.profile.gz");
        let into = self.log(repo, step).stdout.with_extension("profile.gz");
        match fs::copy(&profile, &into) {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("copy {}: {error}", profile.display())),
        }
    }

    fn bazel_dirs(&self, workspace: &Workspace) -> Option<(PathBuf, PathBuf)> {
        let mut command = self.command("bazel", workspace);
        let _configured: &mut Command = command.args(["info", "output_base", "repository_cache"]);
        let output = run_checked(&mut command, DEFAULT_TIMEOUT).ok()?;
        let info = output.stdout_text();
        let dir = |key: &str| {
            info.lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
                .map(PathBuf::from)
        };
        dir("output_base").zip(dir("repository_cache"))
    }
}

fn keep_worker_logs(output_base: &Path, into: &Path) -> Result<(), String> {
    let workers = output_base.join("bazel-workers");
    let unreadable = |error: io::Error| format!("read {}: {error}", workers.display());
    let entries = match fs::read_dir(&workers) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(unreadable(error)),
    };
    for entry in entries {
        let path = entry.map_err(unreadable)?.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        if path.extension().is_some_and(|extension| extension == "log") {
            create_dir(into)?;
            let _bytes = fs::copy(&path, into.join(name))
                .map_err(|error| format!("copy {}: {error}", path.display()))?;
        }
    }
    Ok(())
}

fn repo_result(
    repo: &Repo,
    steps: Vec<StepResult>,
    fetched: Option<Fetched>,
    finished: bool,
) -> RepoResult {
    RepoResult {
        name: repo.name().to_owned(),
        url: repo.url.clone(),
        commit: repo.commit.clone(),
        languages: repo.languages.clone(),
        finished,
        passed: finished && passed(&steps),
        expect_failed_tests: repo
            .expect_failed_tests
            .iter()
            .map(FailedTest::text)
            .collect(),
        expect_failed_builds: repo
            .expect_failed_builds
            .iter()
            .map(FailedBuild::text)
            .collect(),
        expect_findings: repo.expect_findings.as_ref().map(ExpectFindings::text),
        unmasked_findings: repo
            .unmasked_findings
            .iter()
            .map(UnmaskedFinding::text)
            .collect(),
        first_failing_step: steps.iter().find(|step| !step.passed).map(|step| step.step),
        steps,
        fetched,
    }
}

fn passed(steps: &[StepResult]) -> bool {
    steps.iter().all(|step| step.passed)
}

fn elapsed(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn parse_events(stdout: &str) -> impl Iterator<Item = serde_json::Result<Event>> {
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(serde_json::from_str)
}

fn cut_off(events: &[Event], status: ExitStatus) -> Option<String> {
    let Some(finished) = events
        .last()
        .filter(|event| event.name == "command_finished")
    else {
        return Some(format!("the events end before command_finished ({status})"));
    };
    (finished.exit_code != status.code())
        .then(|| format!("command_finished does not match the {status}"))
}

fn unwired(events: &[Event]) -> Option<String> {
    events
        .iter()
        .find(|event| event.code.as_deref() == Some("wiring_failed"))
        .map(Event::text)
}

fn broken(events: &[Event], status: ExitStatus, tests_may_fail: bool) -> Option<String> {
    events
        .iter()
        .find(|event| {
            event.is_failure() && !(tests_may_fail && event.code.as_deref() == Some("tests_failed"))
        })
        .map(Event::text)
        .or_else(|| unfinished(events, status))
}

fn unfinished(events: &[Event], status: ExitStatus) -> Option<String> {
    stopped_short(events, status).or_else(|| {
        events
            .iter()
            .any(|event| event.results_complete == Some(false))
            .then(|| "the results are incomplete".to_owned())
    })
}

fn stopped_short(events: &[Event], status: ExitStatus) -> Option<String> {
    if let Some(cut) = cut_off(events, status) {
        return Some(cut);
    }
    if let Some(unwired) = unwired(events) {
        return Some(unwired);
    }
    if let Some(cut) = events
        .iter()
        .find(|event| event.code.as_deref() == Some("findings_truncated"))
    {
        return Some(cut.text());
    }
    None
}

fn other_failed_tests(
    expected: &[FailedTest],
    builds: &[FailedBuild],
    events: &[Event],
    status: ExitStatus,
) -> Option<String> {
    let past = events.iter().any(|event| fails_as_named(builds, event));
    let other = if past {
        broken_past(builds, events, status, true)
    } else {
        broken(events, status, true)
    };
    if other.is_some() {
        return other;
    }
    let mut failed = BTreeSet::new();
    for event in events.iter().filter(|event| {
        event.name == "test_outcome"
            && !matches!(
                event.status.as_deref(),
                Some("passed" | "passed_after_retry" | "no_cases")
            )
            && !(past && unbuilt(events, event))
    }) {
        let target = event.target.as_deref().unwrap_or("an unknown target");
        if event.failing_cases.is_empty() || event.cases_red() != event.failing_cases.len() {
            return Some(format!("{target} does not name every case that failed"));
        }
        for case in &event.failing_cases {
            let _new = failed.insert((target, case.name.as_str()));
        }
    }
    if let Some((target, case)) = failed.iter().find(|&&(target, case)| {
        !expected
            .iter()
            .any(|test| test.target == target && test.case == case)
    }) {
        return Some(format!("expect_failed_tests does not name {target} {case}"));
    }
    expected
        .iter()
        .find(|test| !failed.contains(&(test.target.as_str(), test.case.as_str())))
        .map(|test| {
            format!(
                "{} {} does not fail; remove it from expect_failed_tests",
                test.target, test.case
            )
        })
}

fn unbuilt(events: &[Event], test: &Event) -> bool {
    test.status.as_deref() == Some("failed_to_build")
        && events
            .iter()
            .any(|event| event.name == "build_failure" && event.target == test.target)
}

fn fails_as_named(expected: &[FailedBuild], event: &Event) -> bool {
    event.name == "build_failure"
        && expected
            .iter()
            .any(|build| event.target.as_ref() == Some(&build.target))
}

fn broken_past(
    expected: &[FailedBuild],
    events: &[Event],
    status: ExitStatus,
    tests_may_fail: bool,
) -> Option<String> {
    let other = events
        .iter()
        .find(|event| {
            event.name == "error"
                && event.code.as_deref() != Some("bazel_failed")
                && !(tests_may_fail && event.code.as_deref() == Some("tests_failed"))
        })
        .map(Event::text)
        .or_else(|| stopped_short(events, status));
    if other.is_some() {
        return other;
    }
    events
        .iter()
        .find(|event| {
            event.name == "build_failure"
                && event.category.as_deref() != Some("target_not_built")
                && !fails_as_named(expected, event)
        })
        .map(|unnamed| {
            format!(
                "expect_failed_builds does not name a failure: {}",
                unnamed.text()
            )
        })
}

fn other_failed_builds(
    expected: &[FailedBuild],
    events: &[Event],
    status: ExitStatus,
) -> Option<String> {
    broken_past(expected, events, status, false)
        .or_else(|| unfinished(events, status))
        .or_else(|| {
            expected
                .iter()
                .find(|build| {
                    !events.iter().any(|event| {
                        event.category.as_deref() != Some("target_not_built")
                            && fails_as_named(core::slice::from_ref(build), event)
                    })
                })
                .map(|build| {
                    format!(
                        "{} does not fail; remove it from expect_failed_builds",
                        build.target
                    )
                })
        })
}

fn dump_bazel_servers(command: &Command, log: &Log, settle: Settle) -> Result<(), String> {
    let Some(home) = command
        .get_envs()
        .find_map(|(key, value)| value.filter(|_| key == "HOME"))
    else {
        return Ok(());
    };
    let mut servers = Vec::new();
    for user in subdirectories(&Path::new(home).join(".cache/bazel"))? {
        for base in subdirectories(&user)? {
            let server = base.join("server");
            match fs::read_to_string(server.join("server.pid.txt")) {
                Ok(pid) => servers.push((pid.trim().to_owned(), base, server)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("read {}: {error}", server.display())),
            }
        }
    }
    for (pid, ..) in &servers {
        let mut kill = Command::new("kill");
        let _configured: &mut Command = kill.args(["-QUIT", pid]);
        drop(run_checked(&mut kill, DEFAULT_TIMEOUT));
    }
    if !servers.is_empty() {
        let dirs: Vec<PathBuf> = servers.iter().map(|(.., dir)| dir.clone()).collect();
        settle(&dirs);
    }
    for (pid, base, server) in &servers {
        for file in [server.join("jvm.out"), base.join("java.log")] {
            let Some(name) = file.file_name().and_then(OsStr::to_str) else {
                continue;
            };
            let kept = log.stdout.with_extension(format!("{pid}.{name}"));
            match fs::copy(&file, &kept) {
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("copy {}: {error}", file.display())),
            }
        }
    }
    Ok(())
}

fn subdirectories(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("list {}: {error}", dir.display())),
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| format!("list {}: {error}", dir.display()))?
            .path();
        if path.is_dir() {
            found.push(path);
        }
    }
    Ok(found)
}

fn other_than_asked(repo: &Repo, events: &[Event], status: ExitStatus) -> Option<String> {
    let other = events
        .iter()
        .filter(|event| event.is_failure())
        .find(|event| {
            !repo.user_steps.iter().any(|step| event.asks_for(step))
                && !repo.user_moves.iter().any(|step| event.asks_to_move(step))
        })
        .map(Event::text)
        .or_else(|| cut_off(events, status))
        .or_else(|| unwired(events));
    let Some(missing) = not_asked(repo, events) else {
        return other;
    };
    Some(other.map_or_else(|| missing.clone(), |cause| format!("{missing}; {cause}")))
}

fn not_asked(repo: &Repo, events: &[Event]) -> Option<String> {
    let line = repo
        .user_steps
        .iter()
        .find(|step| !events.iter().any(|event| event.asks_for(step)))
        .map(|step| format!("\"{}\" in {}", step.line, step.path));
    let missing = line.or_else(|| {
        repo.user_moves
            .iter()
            .find(|step| !events.iter().any(|event| event.asks_to_move(step)))
            .map(|step| format!("\"{}\"", step.command()))
    })?;
    Some(format!("dx does not ask for the user step {missing}"))
}

fn incomplete(events: &[Event]) -> Option<String> {
    events
        .iter()
        .filter(|event| matches!(event.name.as_str(), "phase_finished" | "command_finished"))
        .any(|event| event.results_complete != Some(true))
        .then(|| "the results do not say that they are complete".to_owned())
}

fn refused(events: &[Event], past_failed_builds: bool) -> Option<String> {
    let refused = events.iter().find(|event| {
        event.effect.as_deref() == Some("refused")
            && !(past_failed_builds && event.reason.as_deref() == Some(INCOMPLETE_COLLECTION))
    })?;
    Some(format!(
        "dx did not write a fix to {}: {}",
        refused.path.as_deref().unwrap_or("a file"),
        refused.reason.as_deref().unwrap_or("no reason")
    ))
}

fn unexplained(events: &[Event], status: ExitStatus) -> Option<String> {
    if status.code() != Some(1i32) {
        return Some(format!("findings do not explain the {status}"));
    }
    let mut red = events
        .iter()
        .filter(|event| event.name == "phase_finished" && event.exit_code != Some(0i32))
        .peekable();
    if red.peek().is_none() {
        return Some("the check fails, but none of its phases does".to_owned());
    }
    red.find(|phase| {
        let name = phase.phase.as_deref().unwrap_or_default();
        name.rsplit('/').next() == Some("generate")
            || phase.exit_code != Some(1i32)
            || !events
                .iter()
                .any(|event| event.is_problem() && event.correlation == phase.correlation)
    })
    .map(|phase| {
        format!(
            "findings do not explain why the phase {} fails",
            phase.phase.as_deref().unwrap_or("without a name")
        )
    })
}

fn failure(stdout: &str, stderr: &str, status: ExitStatus) -> String {
    let events: Vec<Event> = parse_events(stdout).filter_map(Result::ok).collect();
    events
        .iter()
        .find(|event| event.is_failure())
        .or_else(|| {
            events
                .iter()
                .find(|event| event.name == "diagnostic" && event.severity == "error")
        })
        .or_else(|| {
            events
                .iter()
                .find(|event| event.code.as_deref() == Some("wiring_failed"))
        })
        .map(Event::text)
        .or_else(|| {
            let (cause, _hint) = stderr.rsplit_once("\nnext: ").unwrap_or((stderr, ""));
            cause
                .lines()
                .rfind(|line| line.starts_with("dx: ") || line.starts_with("fatal: "))
                .or_else(|| cause.lines().rfind(|line| !line.trim().is_empty()))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| {
            status
                .code()
                .map_or_else(|| status.to_string(), |code| format!("exit code {code}"))
        })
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

fn rule_of(target: &str) -> &str {
    let target = target.strip_suffix("_deploy.jar").unwrap_or(target);
    target
        .rsplit_once("_upstream")
        .map_or(target, |(rule, _part)| rule)
}

fn allow_rule(root: &Path, rule: &str, mnemonic: Option<&str>) -> Result<Option<String>, String> {
    let Some((package, name)) = rule
        .strip_prefix("//")
        .and_then(|label| label.split_once(':'))
    else {
        return Ok(Some(format!("{rule} is not a target of the repository")));
    };
    let dir = root.join(package);
    let inner = ["_test_app", "_cuda", "_bin_cuda", "_bin"];
    let outer = inner.iter().filter_map(|part| name.strip_suffix(part));
    for candidate in std::iter::once(name).chain(outer) {
        for file in ["BUILD.bazel", "BUILD"] {
            let path = dir.join(file);
            if !path.is_file() {
                continue;
            }
            let text = read(&path)?;
            let build = ModuleFile::parse_build(&text)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            let call = build
                .calls()
                .iter()
                .find(|call| call.str("name") == Some(candidate));
            if let Some(call) = call {
                return match allowed(&text, &build, call, mnemonic) {
                    Ok(allowed) => write(&path, allowed.as_bytes()).map(|()| None),
                    Err(error) => Ok(Some(format!("{rule}: {error}"))),
                };
            }
        }
    }
    Ok(Some(format!("no BUILD file declares {rule}")))
}

fn allowed(
    text: &str,
    build: &ModuleFile,
    call: &Call,
    mnemonic: Option<&str>,
) -> Result<String, String> {
    let loaded = loaded_calls(text).map_err(|error| error.to_string())?;
    let (file, allow) = loaded
        .iter()
        .find(|(_, rule)| *rule == call.name)
        .and_then(|(file, _)| {
            Some((
                file,
                dx_families::allow_warnings(file.get(file.find("//")?..)?, mnemonic)?,
            ))
        })
        .ok_or_else(|| {
            format!(
                "dx knows no setting that allows the warnings of {}",
                call.name
            )
        })?;
    let AllowWarnings { value, .. } = allow;
    let attribute = allow.attribute_of(&call.name);
    let options = format!("{}_warnings", call.str("name").unwrap_or_default());
    let setting = match value {
        AllowValue::Flags(flags) => {
            let flags: Vec<String> = flags.iter().map(|flag| starlark_string(flag)).collect();
            format!("[{}]", flags.join(", "))
        }
        AllowValue::Switch(_) => "False".to_owned(),
        AllowValue::Target { .. } => starlark_string(&format!(":{options}")),
    };
    let written = call
        .named
        .iter()
        .zip(&call.named_spans)
        .find(|((key, _), _)| key == attribute)
        .and_then(|(_, span)| Some((span.end, text.get(span.clone())?)));
    if let Some((end, written)) = written {
        if written.ends_with(&setting) {
            return Ok(text.to_owned());
        }
        if !matches!(value, AllowValue::Flags(_)) {
            return Err(format!("its {attribute} is set to another value"));
        }
        let mut allowed = text.to_owned();
        allowed.insert_str(end, &format!(" + {setting}"));
        return Ok(allowed);
    }
    let allowed = build
        .add_attributes(&[NewAttribute {
            line: call.line,
            name: attribute.to_owned(),
            text: setting,
        }])
        .map_err(|error| error.to_string())?;
    let AllowValue::Target { attributes, rule } = value else {
        return Ok(allowed);
    };
    let load = if loaded.iter().any(|(_, known)| known == rule) {
        String::new()
    } else {
        format!("load(\"{file}\", \"{rule}\")\n")
    };
    let inside: Vec<String> = attributes
        .iter()
        .map(|(key, set)| format!("    {key} = {},", starlark_string(set)))
        .collect();
    Ok(format!(
        "{load}{allowed}\n{rule}(\n    name = \"{options}\",\n{}\n)\n",
        inside.join("\n")
    ))
}

fn add_line(path: &Path, line: &str) -> Result<(), String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    write(path, format!("{line}\n\n{text}").as_bytes())
}

fn append(path: &Path) -> Result<File, String> {
    File::options()
        .append(true)
        .open(path)
        .map_err(|error| format!("open {}: {error}", path.display()))
}
