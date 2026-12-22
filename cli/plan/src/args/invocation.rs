use dx_output::{ColorMode, OutputMode, Threshold, dx_text_visible};
use dx_platform_names::PLATFORM_NAMES;
use dx_process_core::bazel_prints::QUIET_EVENT_FILTERS;
use dx_process_core::state_loss;

use super::Command;
use super::build_mode::{BuildMode, resolve_build_mode, split_after_last_config};
use crate::args::Agent;
use crate::args::Ci;
use crate::plan;
use std::path::Path;

pub const AGENT_QUIET_FLAGS: [&str; 6] = [
    "--show_progress_rate_limit=60",
    "--noshow_loading_progress",
    "--noshow_timestamps",
    "--curses=no",
    QUIET_EVENT_FILTERS,
    "--test_summary=none",
];

pub const DISCARD_ANALYSIS_FLAGS: [&str; 3] = [
    "--notrack_incremental_state",
    "--nokeep_state_after_build",
    "--discard_analysis_cache",
];

#[must_use]
#[inline]
pub fn stamp_options(options: &[String]) -> Vec<String> {
    let remembered = dx_path::state::quality_set_option("");
    options
        .iter()
        .filter(|option| {
            let option = option.as_str();
            !AGENT_QUIET_FLAGS.contains(&option)
                && !DISCARD_ANALYSIS_FLAGS.contains(&option)
                && !option.starts_with(&remembered)
        })
        .cloned()
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportRequest {
    pub destination: String,
    pub format: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationMode {
    Apply,
    Check,
}

impl OperationMode {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Apply => "apply",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommonOptions {
    pub color: ColorMode,
    pub include_edits: bool,
    pub max_findings: Option<u32>,
    pub output: OutputMode,
    pub quiet: bool,
    pub reports: Vec<ReportRequest>,
    pub verbose: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmbrellaOrigin {
    pub command: Command,
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityRequest {
    pub bazel_options: Vec<String>,
    pub bazel_startup_options: Vec<String>,
    pub command: Command,
    pub common: CommonOptions,
    pub fail_on: Threshold,
    pub mode: OperationMode,
    pub online: bool,
    pub origin: Option<UmbrellaOrigin>,
    pub platforms: Vec<String>,
    pub targets: Vec<String>,
    pub unsafe_fixes: bool,
    pub workspace: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerateRequest {
    pub bazel_options: Vec<String>,
    pub bazel_startup_options: Vec<String>,
    pub common: CommonOptions,
    pub mode: OperationMode,
    pub targets: Vec<String>,
    pub workspace: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmbrellaRequest {
    pub apply: bool,
    pub bazel_options: Vec<String>,
    pub bazel_startup_options: Vec<String>,
    pub command: Command,
    pub common: CommonOptions,
    pub coverage: Option<Box<Invocation>>,
    pub fail_on: Threshold,
    pub generate_bazel_options: Vec<String>,
    pub mode: OperationMode,
    pub targets: Vec<String>,
    pub test: Option<Box<Invocation>>,
    pub unsafe_fixes: bool,
    pub workspace: Option<String>,
}

impl CommonOptions {
    #[must_use]
    #[inline]
    pub const fn chatty(&self) -> bool {
        dx_text_visible(&self.output) && !self.quiet
    }
}

impl QualityRequest {
    #[must_use]
    #[inline]
    pub fn applies(&self) -> bool {
        self.mode == OperationMode::Apply
    }

    #[must_use]
    #[inline]
    pub fn chatty(&self) -> bool {
        self.common.chatty()
    }

    #[must_use]
    #[inline]
    pub fn guards_build_output(&self) -> bool {
        self.command == Command::Lint && self.origin.is_none() && !self.applies()
    }

    #[must_use]
    #[inline]
    pub const fn operation(&self) -> OperationMode {
        self.mode
    }
}

impl GenerateRequest {
    #[must_use]
    #[inline]
    pub fn applies(&self) -> bool {
        self.mode == OperationMode::Apply
    }

    #[must_use]
    #[inline]
    pub fn bazel_head(&self) -> dx_process::BazelHead {
        let mut options = vec![BuildMode::default_for(Command::Generate).config_flag()];
        options.extend(self.bazel_options.iter().cloned());
        dx_process::BazelHead::new(
            options,
            plan::shared_settings("build"),
            self.bazel_startup_options.clone(),
        )
    }

    #[must_use]
    #[inline]
    pub fn chatty(&self) -> bool {
        self.common.chatty()
    }
    #[must_use]
    #[inline]
    pub const fn operation(&self) -> OperationMode {
        self.mode
    }
}

impl UmbrellaRequest {
    #[must_use]
    #[inline]
    pub fn applies(&self) -> bool {
        self.mode == OperationMode::Apply
    }

    const fn common_with(&self, reports: Vec<ReportRequest>) -> CommonOptions {
        CommonOptions {
            output: self.common.output,
            include_edits: self.common.include_edits,
            max_findings: self.common.max_findings,
            reports,
            quiet: self.common.quiet,
            verbose: self.common.verbose,
            color: self.common.color,
        }
    }

    fn generate_request(
        &self,
        mode: OperationMode,
        reports: Vec<ReportRequest>,
    ) -> GenerateRequest {
        GenerateRequest {
            mode,
            targets: self.targets.clone(),
            bazel_options: self.generate_bazel_options.clone(),
            bazel_startup_options: self.bazel_startup_options.clone(),
            workspace: self.workspace.clone(),
            common: self.common_with(reports),
        }
    }
    #[must_use]
    #[inline]
    pub const fn operation(&self) -> OperationMode {
        self.mode
    }

    fn origin(&self) -> UmbrellaOrigin {
        UmbrellaOrigin {
            command: self.command,
            targets: self.targets.clone(),
        }
    }

    #[must_use]
    #[inline]
    pub fn phase_generate_request(&self, reports: Vec<ReportRequest>) -> GenerateRequest {
        self.generate_request(self.mode, reports)
    }

    #[inline]
    pub fn phase_quality_request(
        &self,
        phase: Command,
        reports: Vec<ReportRequest>,
    ) -> Result<QualityRequest, dx_error::DxError> {
        self.quality_request(phase, self.mode, reports)
    }

    fn quality_request(
        &self,
        phase: Command,
        mode: OperationMode,
        reports: Vec<ReportRequest>,
    ) -> Result<QualityRequest, dx_error::DxError> {
        if !matches!(phase, Command::Lint | Command::Typecheck | Command::Format) {
            return Err(dx_error::DxError::usage(format!(
                "umbrella phase {} is not a quality request",
                phase.name()
            )));
        }
        Ok(QualityRequest {
            command: phase,
            mode,
            targets: self.targets.clone(),
            bazel_options: self.bazel_options.clone(),
            bazel_startup_options: self.bazel_startup_options.clone(),
            workspace: self.workspace.clone(),
            common: self.common_with(reports),
            fail_on: self.fail_on,
            origin: Some(self.origin()),
            platforms: Vec::new(),
            unsafe_fixes: self.unsafe_fixes,
            online: false,
        })
    }

    #[must_use]
    #[inline]
    pub fn verify_generate_request(&self) -> GenerateRequest {
        self.generate_request(OperationMode::Check, Vec::new())
    }

    #[inline]
    pub fn verify_quality_request(
        &self,
        phase: Command,
    ) -> Result<QualityRequest, dx_error::DxError> {
        let mut request = self.quality_request(phase, OperationMode::Check, Vec::new())?;
        request.unsafe_fixes = false;
        Ok(request)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub accept: Vec<String>,
    pub accept_license: Vec<String>,
    pub add_missing: bool,
    pub agent: bool,
    pub agents: Vec<Agent>,
    pub allow_major: bool,
    pub app_args: Vec<String>,
    pub apply: bool,
    pub automerge: Option<String>,
    pub bases: bool,
    pub bazel_options: Vec<String>,
    pub bazel_startup_options: Vec<String>,
    pub bench_compare: Option<String>,
    pub bench_regression: Option<u32>,
    pub budget: Option<String>,
    pub bundle: Option<String>,
    pub capabilities: bool,
    pub cases: bool,
    pub check: bool,
    pub ci: Option<Ci>,
    pub clean_bazel: bool,
    pub color: ColorMode,
    pub command: Command,
    pub coverage: bool,
    pub coverage_minimums: dx_config::CoverageConfig,
    pub create: Option<String>,
    pub debug: bool,
    pub disk: bool,
    pub download_age: Option<u32>,
    pub expires: Option<String>,
    pub expunge: bool,
    pub fail_on: Threshold,
    pub files: bool,
    pub force: bool,
    pub frozen: bool,
    pub here: bool,
    pub host: Option<String>,
    pub include_edits: bool,
    pub jobs: Option<u16>,
    pub max_findings: Option<u32>,
    pub max_prs: Option<u16>,
    pub min_age: Option<u32>,
    pub no_generate: bool,
    pub offline: bool,
    pub online: bool,
    pub open: bool,
    pub outdated: bool,
    pub output: OutputMode,
    pub path_only: bool,
    pub piped: bool,
    pub plan_only: bool,
    pub platform: Option<String>,
    pub platforms: Vec<String>,
    pub poll: bool,
    pub port: Option<u16>,
    pub pr: bool,
    pub prune: bool,
    pub quiet: bool,
    pub reason: Option<String>,
    pub release: bool,
    pub repo: Option<String>,
    pub reports: Vec<ReportRequest>,
    pub serve: bool,
    pub targets: Vec<String>,
    pub timings: bool,
    pub to: Option<String>,
    pub unsafe_fixes: bool,
    pub vendor: Option<String>,
    pub verbose: bool,
    pub verify: Option<String>,
    pub workspace: Option<String>,
}

impl Invocation {
    #[must_use]
    #[inline]
    pub fn agent_quiet_flags(&self) -> Vec<String> {
        let agent_json = self.agent && self.output == OutputMode::Json;
        if (agent_json || self.piped) && !self.verbose {
            AGENT_QUIET_FLAGS
                .iter()
                .map(|flag| (*flag).to_owned())
                .collect()
        } else {
            Vec::new()
        }
    }

    #[must_use]
    #[inline]
    pub fn app_args(&self) -> &[String] {
        &self.app_args
    }

    #[must_use]
    #[inline]
    pub fn applies(&self) -> bool {
        self.operation() == OperationMode::Apply
    }

    #[must_use]
    #[inline]
    pub fn bazel_head(&self) -> dx_process::BazelHead {
        dx_process::BazelHead::new(
            vec![self.build_mode().config_flag()],
            plan::shared_settings("build"),
            self.bazel_startup_options.clone(),
        )
    }

    #[must_use]
    #[inline]
    pub fn build_mode(&self) -> BuildMode {
        resolve_build_mode(
            self.build_mode_flag(),
            None,
            BuildMode::default_for(self.command),
        )
    }

    #[must_use]
    #[inline]
    pub const fn build_mode_flag(&self) -> Option<BuildMode> {
        if self.debug {
            Some(BuildMode::Debug)
        } else if self.release {
            Some(BuildMode::Release)
        } else {
            None
        }
    }

    #[must_use]
    #[inline]
    pub const fn chatty(&self) -> bool {
        dx_text_visible(&self.output) && !self.quiet
    }

    #[must_use]
    #[inline]
    pub fn common_options(&self) -> CommonOptions {
        CommonOptions {
            output: self.output,
            include_edits: self.include_edits,
            max_findings: self.max_findings,
            reports: self.reports.clone(),
            quiet: self.quiet,
            verbose: self.verbose,
            color: self.color,
        }
    }

    fn coverage_reports(&self) -> Vec<ReportRequest> {
        self.reports
            .iter()
            .filter(|report| matches!(report.format.as_str(), "lcov" | "sources"))
            .cloned()
            .chain(self.results_reports(".coverage"))
            .collect()
    }

    fn test_reports(&self) -> Vec<ReportRequest> {
        self.reports
            .iter()
            .filter(|report| report.format == "results")
            .cloned()
            .collect()
    }

    fn results_reports(&self, infix: &str) -> impl Iterator<Item = ReportRequest> {
        self.reports
            .iter()
            .filter(|report| report.format == "results")
            .map(move |report| {
                let path = Path::new(&report.destination);
                let stem = path
                    .file_stem()
                    .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
                let name = path.extension().map_or_else(
                    || format!("{stem}{infix}"),
                    |extension| format!("{stem}{infix}.{}", extension.to_string_lossy()),
                );
                ReportRequest {
                    format: report.format.clone(),
                    destination: path.with_file_name(name).to_string_lossy().into_owned(),
                }
            })
    }

    #[inline]
    pub fn build_for_platform(&mut self) {
        let Some(platform) = &self.platform else {
            return;
        };
        let label = if PLATFORM_NAMES.contains(&platform.as_str()) {
            plan::rules_dx_label(&format!("platforms:{platform}"))
        } else {
            platform.clone()
        };
        self.bazel_options.insert(0, format!("--platforms={label}"));
        state_loss::expect_switch("--platforms");
    }

    #[inline]
    pub fn discard_analysis_state(&mut self) {
        self.bazel_options
            .extend(DISCARD_ANALYSIS_FLAGS.map(str::to_owned));
    }
    #[must_use]
    #[inline]
    pub fn edits_version(&self) -> bool {
        self.command == Command::Update
            && matches!(self.targets.as_slice(), [_, version] if is_version(version))
    }

    #[inline]
    pub fn generate_request(&self) -> Result<GenerateRequest, dx_error::DxError> {
        if self.command != Command::Generate {
            return Err(dx_error::DxError::usage(format!(
                "option \"--command\" is not supported by dx {}: want generate",
                self.command.name()
            )));
        }
        Ok(GenerateRequest {
            mode: self.operation(),
            targets: self.targets.clone(),
            bazel_options: self.quiet_bazel_options(),
            bazel_startup_options: self.bazel_startup_options.clone(),
            workspace: self.workspace.clone(),
            common: self.common_options(),
        })
    }

    #[must_use]
    #[inline]
    pub fn operation(&self) -> OperationMode {
        if self.apply
            || self.command == Command::Sync
            || self.command == Command::Lock && !self.check
        {
            OperationMode::Apply
        } else {
            OperationMode::Check
        }
    }

    #[inline]
    pub fn quality_request(&self) -> Result<QualityRequest, dx_error::DxError> {
        if !matches!(
            self.command,
            Command::Lint | Command::Typecheck | Command::Format
        ) {
            return Err(dx_error::DxError::usage(format!(
                "option \"--command\" is not supported by dx {}: want lint|typecheck|format",
                self.command.name()
            )));
        }
        Ok(QualityRequest {
            command: self.command,
            mode: self.operation(),
            targets: self.targets.clone(),
            bazel_options: self.quiet_bazel_options(),
            bazel_startup_options: self.bazel_startup_options.clone(),
            workspace: self.workspace.clone(),
            common: self.common_options(),
            fail_on: self.fail_on,
            origin: None,
            platforms: self.platforms.clone(),
            unsafe_fixes: self.unsafe_fixes,
            online: self.online,
        })
    }

    #[must_use]
    #[inline]
    pub fn quiet_bazel_options(&self) -> Vec<String> {
        let (through_config, rest) = split_after_last_config(&self.bazel_options);
        [through_config, &self.agent_quiet_flags(), rest].concat()
    }

    #[must_use]
    #[inline]
    pub fn raw_bazel_options(&self) -> &[String] {
        &self.bazel_options
    }

    #[must_use]
    #[inline]
    pub fn whole_repo(&self) -> bool {
        self.targets.iter().all(|scope| scope == "//...")
    }

    fn test_phase(
        &self,
        command: Command,
        reports: Vec<ReportRequest>,
        bazel_options: Vec<String>,
    ) -> Box<Self> {
        let mut phase = self.clone();
        phase.command = command;
        phase.apply = false;
        phase.reports = reports;
        phase.include_edits = false;
        phase.max_findings = None;
        phase.unsafe_fixes = false;
        phase.coverage = false;
        phase.targets = vec!["//...".to_owned()];
        phase.bazel_options = bazel_options;
        Box::new(phase)
    }

    fn coverage_options(&self) -> Vec<String> {
        let mut options = super::exclude_tags(&self.bazel_options, &super::COVERAGE_EXCLUDED_TAGS);
        options.push("--allow_analysis_cache_discard".to_owned());
        options
    }

    #[inline]
    pub fn umbrella_request(&self) -> Result<UmbrellaRequest, dx_error::DxError> {
        if self.command != Command::Check {
            return Err(dx_error::DxError::usage(format!(
                "option \"--command\" is not supported by dx {}: want check",
                self.command.name()
            )));
        }
        let test_options = if self.coverage {
            super::require_tags(&self.bazel_options, &super::COVERAGE_EXCLUDED_TAGS)
        } else {
            None
        };
        let (test, coverage) = if self.applies() || !self.whole_repo() {
            (None, None)
        } else if let Some(test_options) = test_options {
            (
                Some(self.test_phase(Command::Test, self.test_reports(), test_options)),
                Some(self.test_phase(
                    Command::Coverage,
                    self.coverage_reports(),
                    self.coverage_options(),
                )),
            )
        } else {
            (
                Some(self.test_phase(
                    Command::Test,
                    self.test_reports(),
                    self.bazel_options.clone(),
                )),
                None,
            )
        };
        Ok(UmbrellaRequest {
            command: self.command,
            mode: self.operation(),
            apply: self.apply,
            targets: self.targets.clone(),
            test,
            coverage,
            bazel_options: self.quiet_bazel_options(),
            generate_bazel_options: self.quiet_bazel_options(),
            bazel_startup_options: self.bazel_startup_options.clone(),
            workspace: self.workspace.clone(),
            common: self.common_options(),
            fail_on: self.fail_on,
            unsafe_fixes: self.unsafe_fixes,
        })
    }
}

#[inline]
pub fn here_scope(workspace: &Path, cwd: &Path) -> Result<String, dx_error::DxError> {
    use std::path::Component;
    let rel = cwd.strip_prefix(workspace).ok().ok_or_else(|| dx_error::DxError::usage({
        format!(
            "current directory {} is outside workspace {}: --here needs a directory under the workspace",
            cwd.display(),
            workspace.display()
        )
    }))?;
    if rel.as_os_str().is_empty() {
        return Ok("//...".to_owned());
    }
    let mut parts: Vec<String> = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(part) => {
                let text = part.to_str().ok_or_else(|| {
                    dx_error::DxError::usage({
                        format!(
                            "current directory {} is not valid UTF-8: --here needs a UTF-8 path",
                            cwd.display()
                        )
                    })
                })?;
                for piece in dx_path::posix(Path::new(&text)).split('/') {
                    if !piece.is_empty() && piece != "." {
                        parts.push(piece.to_owned());
                    }
                }
            }
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) | Component::ParentDir => {
                return Err(dx_error::DxError::usage(format!(
                    "current directory {} is outside workspace {}: --here needs a directory under the workspace",
                    cwd.display(),
                    workspace.display()
                )));
            }
        }
    }
    if parts.is_empty() {
        return Ok("//...".to_owned());
    }
    Ok(parts.join("/"))
}

#[inline]
pub fn apply_here(
    invocation: &Invocation,
    workspace: &Path,
    cwd: &Path,
) -> Result<Invocation, dx_error::DxError> {
    if !invocation.here {
        return Ok(invocation.clone());
    }
    let (owner, at) = here_owner(invocation);
    if !owner.supports_here() {
        return Err(dx_error::DxError::usage(format!(
            "option \"--here\" is not supported by dx {}",
            owner.name()
        )));
    }
    let scope = here_scope(workspace, cwd)?;
    let mut next = invocation.clone();
    if next.targets.len() > at {
        return Err(dx_error::DxError::usage(
            "option \"--here\" cannot be combined with explicit scopes".to_owned(),
        ));
    }
    next.targets.truncate(at);
    next.targets.push(scope);
    next.here = false;
    Ok(next)
}

#[must_use]
#[inline]
pub fn bare_scope_note(invocation: &Invocation, workspace: &Path, cwd: &Path) -> Option<String> {
    if invocation.here || !invocation.chatty() {
        return None;
    }
    let (owner, at) = here_owner(invocation);
    if !owner.supports_here() || invocation.targets.len() > at {
        return None;
    }
    let dir = here_scope(workspace, cwd)
        .ok()
        .filter(|dir| dir != "//...")?;
    Some(format!(
        "dx: {} //... (cwd is {dir}; pass --here for //{dir}/...)",
        owner.name()
    ))
}

fn here_owner(invocation: &Invocation) -> (Command, usize) {
    if invocation.command == Command::Watch
        && let Some(wrapped) = invocation
            .targets
            .first()
            .map(String::as_str)
            .and_then(Command::parse)
    {
        return (wrapped, 1);
    }
    (invocation.command, 0)
}

pub(crate) fn is_version(word: &str) -> bool {
    let digits = word.strip_prefix('v').unwrap_or(word);
    let sha = word.len() >= 7 && word.chars().all(|ch| ch.is_ascii_hexdigit());
    (sha || digits.starts_with(|ch: char| ch.is_ascii_digit())) && !word.contains([':', '/', '@'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args;
    use crate::args::COVERAGE_EXCLUDED_TAGS;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn update_heads_carry_startup_and_the_default_build_mode() {
        let mut invocation = invocation_for(Command::Update, &[]);
        invocation.bazel_startup_options = vec!["--output_base=/ob".to_owned()];
        let head = invocation.bazel_head();
        assert_eq!(head.startup, vec!["--output_base=/ob".to_owned()]);
        assert_eq!(head.options, vec!["--config=dx_build_dev".to_owned()]);
        assert_eq!(head.settings, plan::shared_settings("build"));
        assert_ne!(head.settings, Vec::<String>::new());
    }

    #[test]
    fn generate_heads_carry_the_callers_bazel_options_after_the_build_mode() {
        let mut invocation = invocation_for(Command::Generate, &[]);
        invocation.bazel_startup_options = vec!["--output_base=/ob".to_owned()];
        invocation.bazel_options = vec!["--config=ci".to_owned(), "--jobs=3".to_owned()];
        let head = invocation
            .generate_request()
            .expect("generate")
            .bazel_head();
        assert_eq!(head.startup, vec!["--output_base=/ob".to_owned()]);
        assert_eq!(
            head.options,
            vec![
                "--config=dx_build_dev".to_owned(),
                "--config=ci".to_owned(),
                "--jobs=3".to_owned(),
            ]
        );
        assert_eq!(head.settings, plan::shared_settings("build"));
    }

    fn invocation_for(command: Command, targets: &[&str]) -> Invocation {
        Invocation {
            command,
            apply: false,
            debug: false,
            release: false,
            workspace: None,
            quiet: false,
            verbose: false,
            color: ColorMode::Auto,
            output: OutputMode::Text { quiet: false },
            reports: Vec::new(),
            fail_on: Threshold::Warning,
            poll: false,
            include_edits: false,
            max_findings: None,
            unsafe_fixes: false,
            online: false,
            platform: None,
            platforms: Vec::new(),
            coverage_minimums: dx_config::CoverageConfig::default(),
            targets: targets.iter().map(ToString::to_string).collect(),
            bazel_options: Vec::new(),
            app_args: Vec::new(),
            agents: Vec::new(),
            ci: None,
            no_generate: false,
            accept_license: Vec::new(),
            to: None,
            here: true,
            plan_only: false,
            serve: false,
            port: None,
            host: None,
            open: false,
            offline: false,
            vendor: None,
            frozen: false,
            outdated: false,
            prune: false,
            clean_bazel: false,
            check: false,
            expunge: false,
            add_missing: false,
            pr: false,
            automerge: None,
            min_age: None,
            allow_major: false,
            max_prs: None,
            reason: None,
            accept: Vec::new(),
            expires: None,
            verify: None,
            repo: None,
            bundle: None,
            cases: false,
            create: None,
            force: false,
            disk: false,
            bases: false,
            download_age: None,
            capabilities: false,
            files: false,
            timings: false,
            coverage: false,
            budget: None,
            jobs: None,
            bench_regression: None,
            bench_compare: None,
            path_only: false,
            agent: false,
            piped: false,
            bazel_startup_options: Vec::new(),
        }
    }

    #[test]
    fn operation_authorizes_only_explicit_apply() {
        let bare = invocation_for(Command::Check, &[]);
        assert!(!bare.apply);
        assert_eq!(bare.operation(), OperationMode::Check);
        assert!(!bare.applies());
        let mut apply = invocation_for(Command::Check, &[]);
        apply.apply = true;
        assert_eq!(apply.operation(), OperationMode::Apply);
        assert!(apply.applies());
        assert_eq!(OperationMode::Check.name(), "check");
        assert_eq!(OperationMode::Apply.name(), "apply");
    }

    #[test]
    fn results_report_goes_to_both_test_phases_under_distinct_paths() {
        let mut check = invocation_for(Command::Check, &["//..."]);
        check.coverage = true;
        check.reports = vec![ReportRequest {
            format: "results".to_owned(),
            destination: "out/timings.json".to_owned(),
        }];
        let request = check.umbrella_request().expect("umbrella");
        let destinations = |phase: &Invocation| {
            phase
                .reports
                .iter()
                .map(|report| PathBuf::from(&report.destination))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            destinations(&request.test.expect("test phase")),
            [Path::new("out/timings.json")]
        );
        assert_eq!(
            destinations(&request.coverage.expect("coverage phase")),
            [Path::new("out/timings.coverage.json")]
        );
    }

    #[test]
    fn full_repo_check_tests_everything_unless_applying() {
        for scope in [&[][..], &["//..."], &["//...", "//..."]] {
            let mut check = invocation_for(Command::Check, scope);
            let request = check.umbrella_request().expect("umbrella");
            let test = request.test.expect("test phase");
            assert_eq!(test.command, Command::Test, "{scope:?}");
            assert_eq!(test.targets, ["//..."], "{scope:?}");
            assert!(request.coverage.is_none(), "{scope:?}");

            check.coverage = true;
            let covered = check.umbrella_request().expect("umbrella");
            assert!(covered.test.is_some(), "{scope:?}");
            let coverage = covered.coverage.expect("coverage phase");
            assert_eq!(coverage.targets, ["//..."], "{scope:?}");

            check.coverage = false;
            check.apply = true;
            let fix = check.umbrella_request().expect("umbrella");
            assert!(fix.test.is_none(), "{scope:?}");
        }
        for scope in [&["//a/..."][..], &["//...", "//a:x"]] {
            let narrowed = invocation_for(Command::Check, scope)
                .umbrella_request()
                .expect("umbrella");
            assert!(narrowed.test.is_none(), "{scope:?}");
        }
    }

    #[test]
    fn full_repo_coverage_splits_the_tests_by_their_coverage_tags() {
        let mut check = invocation_for(Command::Check, &["//..."]);
        check.coverage = true;
        check.bazel_options = vec!["--test_tag_filters=-audit".to_owned()];
        check.reports = vec![ReportRequest {
            format: "lcov".to_owned(),
            destination: "lcov.dat".to_owned(),
        }];
        let request = check.umbrella_request().expect("umbrella");
        let coverage = request.coverage.expect("coverage phase");
        assert_eq!(coverage.command, Command::Coverage);
        assert_eq!(coverage.targets, ["//..."]);
        assert_eq!(coverage.reports, check.reports);
        assert_eq!(
            coverage.bazel_options,
            [
                format!(
                    "--test_tag_filters=-audit,-{}",
                    COVERAGE_EXCLUDED_TAGS.join(",-")
                ),
                "--allow_analysis_cache_discard".to_owned(),
            ]
        );
        let test = request.test.expect("test phase");
        assert_eq!(test.command, Command::Test);
        assert_eq!(test.targets, ["//..."]);
        assert_eq!(test.reports, []);
        assert_eq!(
            test.bazel_options,
            [format!(
                "--test_tag_filters={},-audit",
                COVERAGE_EXCLUDED_TAGS.join(",")
            )]
        );
    }

    #[test]
    fn full_repo_coverage_runs_each_test_once_under_a_user_include_filter() {
        let mut check = invocation_for(Command::Check, &["//..."]);
        check.coverage = true;
        check.bazel_options = vec!["--test_tag_filters=foo".to_owned()];
        let request = check.umbrella_request().expect("umbrella");
        let test = request.test.expect("test phase");
        assert_eq!(test.bazel_options, check.bazel_options);
        assert!(request.coverage.is_none());
    }

    #[test]
    fn umbrella_phases_carry_the_user_scope() {
        let mut fix = invocation_for(Command::Check, &["//a/..."]);
        fix.apply = true;
        let request = fix.umbrella_request().expect("umbrella");
        let phase = request
            .phase_quality_request(Command::Format, Vec::new())
            .expect("phase");
        assert_eq!(
            phase.origin,
            Some(UmbrellaOrigin {
                command: Command::Check,
                targets: vec!["//a/...".to_owned()],
            })
        );
        for verify in [
            request
                .verify_quality_request(Command::Lint)
                .expect("verify"),
            request
                .phase_quality_request(Command::Typecheck, Vec::new())
                .expect("phase"),
        ] {
            assert_eq!(verify.targets, vec!["//a/...".to_owned()]);
            assert_eq!(
                verify.origin.map(|origin| origin.command),
                Some(Command::Check)
            );
        }
        assert_eq!(
            request.verify_generate_request().targets,
            vec!["//a/...".to_owned()]
        );

        let direct = invocation_for(Command::Lint, &["//a/..."]);
        assert_eq!(direct.quality_request().expect("quality").origin, None);
    }

    #[test]
    fn only_a_lint_command_of_its_own_guards_build_output() {
        let direct = invocation_for(Command::Lint, &["//a/..."]);
        assert!(
            direct
                .quality_request()
                .expect("quality")
                .guards_build_output()
        );
        let mut fix = invocation_for(Command::Lint, &["//a/..."]);
        fix.apply = true;
        assert!(
            !fix.quality_request()
                .expect("quality")
                .guards_build_output()
        );
        let check = invocation_for(Command::Check, &["//a/..."])
            .umbrella_request()
            .expect("umbrella");
        for phase in [
            check
                .phase_quality_request(Command::Lint, Vec::new())
                .expect("phase"),
            check.verify_quality_request(Command::Lint).expect("verify"),
        ] {
            assert!(!phase.guards_build_output(), "{phase:?}");
        }
    }

    #[test]
    fn chatty_needs_plain_text_output_and_no_quiet() {
        assert!(invocation_for(Command::Lint, &[]).chatty());
        for output in [
            OutputMode::Text { quiet: true },
            OutputMode::Diff,
            OutputMode::Json,
        ] {
            let mut got = invocation_for(Command::Lint, &[]);
            got.output = output;
            assert!(!got.chatty(), "{output:?} prints no dx text");
        }
        let mut quiet = invocation_for(Command::Lint, &[]);
        quiet.quiet = true;
        assert!(!quiet.chatty(), "--quiet prints no dx text");
    }

    #[test]
    fn here_scope_maps_cwd_to_directory_spelling() {
        let workspace = Path::new("/ws");
        assert_eq!(
            here_scope(workspace, Path::new("/ws")),
            Ok("//...".to_owned())
        );
        assert_eq!(
            here_scope(workspace, Path::new("/ws/cli/cli")),
            Ok("cli/cli".to_owned())
        );
        drop(here_scope(workspace, Path::new("/other")).unwrap_err());
    }

    #[test]
    fn apply_here_under_watch_scopes_the_wrapped_command() {
        let workspace = Path::new("/ws");
        let subdir = Path::new("/ws/sub");

        let resolved = apply_here(
            &invocation_for(Command::Watch, &["test"]),
            workspace,
            subdir,
        )
        .expect("resolves");
        assert!(!resolved.here);
        assert_eq!(resolved.command, Command::Watch);
        assert_eq!(resolved.targets, vec!["test".to_owned(), "sub".to_owned()]);

        let refused = apply_here(&invocation_for(Command::Watch, &["run"]), workspace, subdir)
            .expect_err("run takes no --here");
        assert!(
            refused
                .message()
                .starts_with("option \"--here\" is not supported by dx run")
        );

        let combined = apply_here(
            &invocation_for(Command::Watch, &["test", "//a:one"]),
            workspace,
            subdir,
        )
        .expect_err("explicit scope");
        assert_eq!(
            combined.message(),
            "option \"--here\" cannot be combined with explicit scopes"
        );
    }

    #[test]
    fn apply_here_consumes_flag_into_explicit_targets() {
        let workspace = Path::new("/ws");
        let subdir = Path::new("/ws/cli/cli");
        let root = Path::new("/ws");

        let resolved =
            apply_here(&invocation_for(Command::Lint, &[]), workspace, subdir).expect("resolves");
        assert!(!resolved.here);
        assert_eq!(resolved.targets, vec!["cli/cli".to_owned()]);

        let resolved_second =
            apply_here(&invocation_for(Command::Lint, &[]), workspace, root).expect("resolves");
        assert_eq!(resolved_second.targets, vec!["//...".to_owned()]);

        let resolved_third = apply_here(&invocation_for(Command::Security, &[]), workspace, subdir)
            .expect("resolves");
        assert_eq!(resolved_third.targets, vec!["cli/cli".to_owned()]);
        let resolved_fourth =
            apply_here(&invocation_for(Command::License, &[]), workspace, root).expect("resolves");
        assert_eq!(resolved_fourth.targets, vec!["//...".to_owned()]);

        drop(
            apply_here(
                &invocation_for(Command::Lint, &["//a:one"]),
                workspace,
                subdir,
            )
            .unwrap_err(),
        );
        drop(
            apply_here(
                &invocation_for(Command::Security, &["//a:one"]),
                workspace,
                subdir,
            )
            .unwrap_err(),
        );
        drop(apply_here(&invocation_for(Command::Clean, &[]), workspace, subdir).unwrap_err());
        drop(
            apply_here(
                &invocation_for(Command::Lint, &[]),
                workspace,
                Path::new("/other"),
            )
            .unwrap_err(),
        );

        let scratch = dx_test_scratch::tempdir("dx-here-bazel-run-");
        let ws = scratch.path().join("ws");
        fs::create_dir_all(ws.join("cli/cli")).expect("dirs");
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        let resolved_fifth = apply_here(
            &invocation_for(Command::Lint, &[]),
            &dx_process::bazel_run_dir(Some(ws.as_os_str()), &runfiles),
            &dx_process::bazel_run_dir(Some(ws.join("cli/cli").as_os_str()), &runfiles),
        )
        .expect("resolves");
        assert_eq!(resolved_fifth.targets, vec!["cli/cli".to_owned()]);
        scratch.close().expect("cleanup");

        let mut plain = invocation_for(Command::Lint, &[]);
        plain.here = false;
        let resolved_sixth = apply_here(&plain, workspace, subdir).expect("passthrough");
        assert_eq!(resolved_sixth.targets, Vec::<String>::new());
        assert!(!resolved_sixth.here);
    }

    #[test]
    fn bare_scope_note_only_below_the_root() {
        let workspace = Path::new("/ws");
        let sub = Path::new("/ws/services/api");
        let mut bare = invocation_for(Command::Test, &[]);
        bare.here = false;
        assert_eq!(
            bare_scope_note(&bare, workspace, sub).as_deref(),
            Some("dx: test //... (cwd is services/api; pass --here for //services/api/...)")
        );
        assert_eq!(bare_scope_note(&bare, workspace, workspace), None);
        let mut targeted = invocation_for(Command::Test, &["//a:one"]);
        targeted.here = false;
        assert_eq!(bare_scope_note(&targeted, workspace, sub), None);
        let mut quiet = bare.clone();
        quiet.quiet = true;
        assert_eq!(bare_scope_note(&quiet, workspace, sub), None);
        let mut json = bare.clone();
        json.output = OutputMode::Json;
        assert_eq!(bare_scope_note(&json, workspace, sub), None);
        let mut here = bare;
        here.here = true;
        assert_eq!(bare_scope_note(&here, workspace, sub), None);
    }

    #[test]
    fn here_scope_canonicalizes_and_bare_stays_repo_wide() {
        let workspace = Path::new("/ws");
        assert_eq!(
            here_scope(workspace, Path::new("/ws")),
            Ok("//...".to_owned())
        );
        assert_eq!(
            here_scope(workspace, Path::new("/ws/cli/cli")),
            Ok("cli/cli".to_owned())
        );
        assert_eq!(
            here_scope(workspace, Path::new("/ws/cli/cli/")),
            Ok("cli/cli".to_owned())
        );
        assert_eq!(
            here_scope(workspace, Path::new("/ws/./cli/cli")),
            Ok("cli/cli".to_owned())
        );
        let mut bare = invocation_for(Command::Lint, &[]);
        bare.here = false;
        let resolved = apply_here(&bare, workspace, Path::new("/ws/cli/cli")).expect("passthrough");
        assert!(
            resolved.targets.is_empty(),
            "bare subdir must stay empty (=//...)"
        );
        assert!(
            args::parse(&["lint".to_owned(), "--cwd".to_owned()]).is_err(),
            "--cwd is not an option"
        );
    }

    fn parsed(words: &[&str]) -> Invocation {
        args::parse(&words.iter().map(ToString::to_string).collect::<Vec<_>>()).expect("parse")
    }

    #[test]
    fn watch_poll_is_watchs_own_flag_and_stays_off_the_wrapped_command() {
        let polled = parsed(&["watch", "test", "--poll", "//a:one"]);
        assert_eq!(polled.command, Command::Watch);
        assert!(polled.poll);
        assert_eq!(polled.targets, ["test", "//a:one"]);
        assert!(parsed(&["watch", "--poll", "test", "//a:one"]).poll);
        assert!(!parsed(&["watch", "test", "//a:one"]).poll);
        drop(args::parse(&["build", "--poll"]).unwrap_err());
    }

    #[test]
    fn quality_request_accepts_only_the_quality_family() {
        for command in ["lint", "typecheck", "format"] {
            let request = parsed(&[command, "//a:one"])
                .quality_request()
                .expect("quality family");
            assert_eq!(request.command.name(), command);
            assert_eq!(request.mode, OperationMode::Check);
            assert_eq!(request.targets, vec!["//a:one".to_owned()]);
        }
        drop(parsed(&["check"]).quality_request().unwrap_err());
        drop(parsed(&["generate"]).quality_request().unwrap_err());
        drop(parsed(&["build", "//a:one"]).quality_request().unwrap_err());
    }

    #[test]
    fn quality_request_carries_mode_scopes_and_severity() {
        let request = parsed(&[
            "lint",
            "--apply",
            "--fail-on=error",
            "//a:one",
            "--",
            "--jobs=4",
        ])
        .quality_request()
        .expect("apply request");
        assert_eq!(request.mode, OperationMode::Apply);
        assert!(request.applies());
        assert_eq!(request.targets, vec!["//a:one".to_owned()]);
        assert_eq!(request.bazel_options, vec!["--jobs=4".to_owned()]);
        assert_eq!(
            request.fail_on,
            Threshold::Error,
            "severity rides the typed request"
        );
    }

    #[test]
    fn quality_request_has_no_unrelated_fields() {
        let request = parsed(&["lint", "//a:one"])
            .quality_request()
            .expect("request");
        let debug = format!("{request:?}");
        for unrelated in ["serve", "offline", "frozen", "coverage_minimums"] {
            assert!(
                !debug.contains(unrelated),
                "typed quality request cannot represent {unrelated}: {debug}"
            );
        }
    }

    #[test]
    fn generate_and_umbrella_requests_validate_their_commands() {
        let generate = parsed(&["generate"]).generate_request().expect("generate");
        assert_eq!(generate.mode, OperationMode::Check);
        drop(parsed(&["lint"]).generate_request().unwrap_err());
        let umbrella = parsed(&["check", "//..."])
            .umbrella_request()
            .expect("umbrella");
        assert_eq!(umbrella.command, Command::Check);
        assert_eq!(umbrella.targets, vec!["//...".to_owned()]);
        drop(parsed(&["lint"]).umbrella_request().unwrap_err());
        drop(parsed(&["generate"]).umbrella_request().unwrap_err());
    }

    fn agent(words: &[&str]) -> Invocation {
        let mut invocation = parsed(words);
        invocation.agent = true;
        invocation
    }

    fn quiet_flags() -> Vec<String> {
        AGENT_QUIET_FLAGS.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn piped_runs_are_quiet_unless_verbose() {
        let mut inv = parsed(&["build"]);
        assert_eq!(inv.quiet_bazel_options(), Vec::<String>::new());
        inv.piped = true;
        assert_eq!(inv.quiet_bazel_options(), quiet_flags());
        inv.verbose = true;
        assert_eq!(inv.quiet_bazel_options(), Vec::<String>::new());
    }

    #[test]
    fn raw_bazel_options_never_carry_agent_quiet_flags() {
        let session = agent(&["build", "--output=json", "--", "--jobs=4"]);
        assert_eq!(session.raw_bazel_options(), ["--jobs=4".to_owned()]);
        let mut want = quiet_flags();
        want.push("--jobs=4".to_owned());
        assert_eq!(session.quiet_bazel_options(), want);
        let plain = parsed(&["build", "--", "--jobs=4"]);
        assert_eq!(plain.raw_bazel_options(), plain.quiet_bazel_options());
    }

    #[test]
    fn a_callers_config_does_not_override_the_quiet_flags() {
        for config in [&["--config=ci"][..], &["--config", "ci"]] {
            let session = |before: &[&str]| {
                let mut words = vec!["test", "--output=json", "--"];
                words.extend(before);
                words.extend(config);
                words.push("--jobs=4");
                agent(&words).quiet_bazel_options()
            };
            for before in [&[][..], &["--keep_going"], &["--config=first"]] {
                let mut want: Vec<String> = before
                    .iter()
                    .chain(config)
                    .map(ToString::to_string)
                    .collect();
                want.extend(quiet_flags());
                want.push("--jobs=4".to_owned());
                assert_eq!(session(before), want);
            }
        }
    }

    #[test]
    fn stamp_options_leave_the_callers_options() {
        let remembered = dx_path::state::quality_set_option("rust");
        let mut session = agent(&["build", "--output=json", "--", "--jobs=4"]);
        session.bazel_options.insert(0, remembered);
        session.discard_analysis_state();
        assert_eq!(
            stamp_options(&session.quiet_bazel_options()),
            ["--jobs=4".to_owned()]
        );
    }

    #[test]
    fn agent_quiet_flags_need_an_agent_json_session() {
        assert_eq!(
            agent(&["build", "--output=json"]).agent_quiet_flags(),
            quiet_flags()
        );
        assert_eq!(
            agent(&["build", "--output=text"]).agent_quiet_flags().len(),
            0
        );
        assert_eq!(
            parsed(&["build", "--output=json"])
                .agent_quiet_flags()
                .len(),
            0
        );
    }

    #[test]
    fn piped_requests_carry_quiet_flags_until_verbose() {
        let mut inv = parsed(&["generate", "--", "--jobs=4"]);
        inv.piped = true;
        let mut want = quiet_flags();
        want.push("--jobs=4".to_owned());
        assert_eq!(
            inv.generate_request().expect("generate").bazel_options,
            want
        );
        inv.verbose = true;
        assert_eq!(
            inv.generate_request().expect("generate").bazel_options,
            vec!["--jobs=4".to_owned()]
        );
    }

    #[test]
    fn agent_quiet_generate_request_puts_quiet_flags_before_the_callers_options() {
        let generate = agent(&["generate", "--output=json", "--", "--jobs=4"])
            .generate_request()
            .expect("generate");
        let mut want = quiet_flags();
        want.push("--jobs=4".to_owned());
        assert_eq!(generate.bazel_options, want);
        let plain = parsed(&["generate", "--output=json", "--", "--jobs=4"])
            .generate_request()
            .expect("generate");
        assert_eq!(plain.bazel_options, vec!["--jobs=4".to_owned()]);
    }

    #[test]
    fn agent_quiet_umbrella_generate_phase_gets_the_flags_once() {
        let umbrella = agent(&["check", "--output=json", "//a:one"])
            .umbrella_request()
            .expect("umbrella");
        assert_eq!(
            umbrella.phase_generate_request(Vec::new()).bazel_options,
            quiet_flags()
        );
        assert_eq!(
            umbrella.verify_generate_request().bazel_options,
            quiet_flags()
        );
    }

    #[test]
    fn umbrella_phases_derive_typed_requests_without_resets() {
        let umbrella = parsed(&["check", "--apply", "--fail-on=error", "//a:one"])
            .umbrella_request()
            .expect("fix apply");
        assert_eq!(umbrella.mode, OperationMode::Apply);
        let phase = umbrella
            .phase_quality_request(Command::Lint, Vec::new())
            .expect("lint phase");
        assert_eq!(phase.command, Command::Lint);
        assert_eq!(phase.mode, OperationMode::Apply);
        assert_eq!(phase.targets, vec!["//a:one".to_owned()]);
        assert_eq!(phase.fail_on, Threshold::Error);
        drop(
            umbrella
                .phase_quality_request(Command::Generate, Vec::new())
                .unwrap_err(),
        );
        let generate = umbrella.phase_generate_request(Vec::new());
        assert_eq!(generate.mode, OperationMode::Apply);
        assert_eq!(generate.targets, vec!["//a:one".to_owned()]);
    }

    #[test]
    fn umbrella_verification_is_always_read_only() {
        let umbrella = parsed(&["check", "--apply", "//a:one"])
            .umbrella_request()
            .expect("fix apply");
        let recheck = umbrella
            .verify_quality_request(Command::Lint)
            .expect("recheck");
        assert_eq!(recheck.mode, OperationMode::Check);
        assert!(!recheck.applies());
        assert_eq!(recheck.common.reports, Vec::<ReportRequest>::new());
        let generate = umbrella.verify_generate_request();
        assert_eq!(generate.mode, OperationMode::Check);
        assert!(!generate.applies());
    }
}
