use dx_output::{ColorMode, OutputMode, Threshold, dx_text_visible};

use super::Command;
use super::build_mode::{BuildMode, resolve_build_mode};
use crate::args::Agent;
use crate::args::Ci;
use crate::plan;
use core::time::Duration;
use dx_adopt::defaults::BuildSlots;
use std::path::Path;

/// Agent quiet flags.
pub const AGENT_QUIET_FLAGS: [&str; 6] = [
    "--noshow_progress",
    "--noshow_loading_progress",
    "--noshow_timestamps",
    "--curses=no",
    "--ui_event_filters=-info,-debug",
    "--test_summary=none",
];

/// Affected handoff.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AffectedHandoff {
    /// Base.
    pub base: Option<String>,
    /// Coverage tests.
    pub coverage_tests: Vec<String>,
    /// Format.
    pub format: Vec<String>,
    /// Generate.
    pub generate: Vec<String>,
    /// Lint.
    pub lint: Vec<String>,
    /// Tests.
    pub tests: Vec<String>,
    /// Typecheck.
    pub typecheck: Vec<String>,
    /// Whole repo tests.
    pub whole_repo_tests: bool,
    /// Writable.
    pub writable: Option<Vec<String>>,
}

/// Report request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportRequest {
    /// Destination.
    pub destination: String,
    /// Format.
    pub format: String,
}

/// Operation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationMode {
    /// Apply.
    Apply,
    /// Check.
    Check,
}

impl OperationMode {
    /// Name.
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Apply => "apply",
        }
    }
}

/// Common options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommonOptions {
    /// Color.
    pub color: ColorMode,
    /// Include edits.
    pub include_edits: bool,
    /// Max findings.
    pub max_findings: Option<u32>,
    /// Output.
    pub output: OutputMode,
    /// Quiet.
    pub quiet: bool,
    /// Reports.
    pub reports: Vec<ReportRequest>,
    /// Verbose.
    pub verbose: bool,
}

/// Hint scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HintScope {
    /// Affected.
    Affected,
    /// Targets.
    Targets(Vec<String>),
}

/// Umbrella origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmbrellaOrigin {
    /// Command.
    pub command: Command,
    /// Scope.
    pub scope: HintScope,
}

/// Quality request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityRequest {
    /// Bazel options.
    pub bazel_options: Vec<String>,
    /// Bazel startup options.
    pub bazel_startup_options: Vec<String>,
    /// Command.
    pub command: Command,
    /// Common.
    pub common: CommonOptions,
    /// Fail on.
    pub fail_on: Threshold,
    /// Mode.
    pub mode: OperationMode,
    /// Online.
    pub online: bool,
    /// Origin.
    pub origin: Option<UmbrellaOrigin>,
    /// Host platform keys to lint for; empty lints for this host.
    pub platforms: Vec<String>,
    /// Targets.
    pub targets: Vec<String>,
    /// Unsafe fixes.
    pub unsafe_fixes: bool,
    /// Workspace.
    pub workspace: Option<String>,
    /// Writable.
    pub writable: Option<Vec<String>>,
}

/// Generate request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerateRequest {
    /// Bazel options.
    pub bazel_options: Vec<String>,
    /// Bazel startup options.
    pub bazel_startup_options: Vec<String>,
    /// Common.
    pub common: CommonOptions,
    /// Mode.
    pub mode: OperationMode,
    /// Targets.
    pub targets: Vec<String>,
    /// Workspace.
    pub workspace: Option<String>,
    /// Writable.
    pub writable: Option<Vec<String>>,
}

/// Umbrella request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmbrellaRequest {
    /// Apply.
    pub apply: bool,
    /// Bazel options.
    pub bazel_options: Vec<String>,
    /// Bazel startup options.
    pub bazel_startup_options: Vec<String>,
    /// Command.
    pub command: Command,
    /// Commits base.
    pub commits_base: Option<String>,
    /// Common.
    pub common: CommonOptions,
    /// Coverage.
    pub coverage: Option<Box<Invocation>>,
    /// Fail on.
    pub fail_on: Threshold,
    /// Format targets.
    pub format_targets: Vec<String>,
    /// Generate targets.
    pub generate_targets: Vec<String>,
    /// Lint targets.
    pub lint_targets: Vec<String>,
    /// Mode.
    pub mode: OperationMode,
    /// Scope.
    pub scope: HintScope,
    /// Targets.
    pub targets: Vec<String>,
    /// Test.
    pub test: Option<Box<Invocation>>,
    /// Typecheck targets.
    pub typecheck_targets: Vec<String>,
    /// Unsafe fixes.
    pub unsafe_fixes: bool,
    /// Workspace.
    pub workspace: Option<String>,
    /// Writable.
    pub writable: Option<Vec<String>>,
}

impl CommonOptions {
    /// Chatty.
    #[must_use]
    #[inline]
    pub const fn chatty(&self) -> bool {
        dx_text_visible(&self.output) && !self.quiet
    }
}

impl QualityRequest {
    /// Applies.
    #[must_use]
    #[inline]
    pub fn applies(&self) -> bool {
        self.mode == OperationMode::Apply
    }

    /// Chatty.
    #[must_use]
    #[inline]
    pub fn chatty(&self) -> bool {
        self.common.chatty()
    }
    /// Operation.
    #[must_use]
    #[inline]
    pub const fn operation(&self) -> OperationMode {
        self.mode
    }
}

impl GenerateRequest {
    /// Applies.
    #[must_use]
    #[inline]
    pub fn applies(&self) -> bool {
        self.mode == OperationMode::Apply
    }

    /// Bazel head.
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

    /// Chatty.
    #[must_use]
    #[inline]
    pub fn chatty(&self) -> bool {
        self.common.chatty()
    }
    /// Operation.
    #[must_use]
    #[inline]
    pub const fn operation(&self) -> OperationMode {
        self.mode
    }
}

impl UmbrellaRequest {
    /// Applies.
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
            targets: self.generate_targets.clone(),
            bazel_options: self.bazel_options.clone(),
            bazel_startup_options: self.bazel_startup_options.clone(),
            workspace: self.workspace.clone(),
            common: self.common_with(reports),
            writable: self.writable.clone(),
        }
    }
    /// Operation.
    #[must_use]
    #[inline]
    pub const fn operation(&self) -> OperationMode {
        self.mode
    }

    fn origin(&self) -> UmbrellaOrigin {
        UmbrellaOrigin {
            command: self.command,
            scope: self.scope.clone(),
        }
    }

    /// Phase generate request.
    #[must_use]
    #[inline]
    pub fn phase_generate_request(&self, reports: Vec<ReportRequest>) -> GenerateRequest {
        self.generate_request(self.mode, reports)
    }

    /// Phase quality request.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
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
            targets: if phase == Command::Format {
                self.format_targets.clone()
            } else if phase == Command::Lint {
                self.lint_targets.clone()
            } else {
                self.typecheck_targets.clone()
            },
            bazel_options: self.bazel_options.clone(),
            bazel_startup_options: self.bazel_startup_options.clone(),
            workspace: self.workspace.clone(),
            common: self.common_with(reports),
            fail_on: self.fail_on,
            origin: Some(self.origin()),
            platforms: Vec::new(),
            unsafe_fixes: self.unsafe_fixes,
            online: false,
            writable: self.writable.clone(),
        })
    }

    /// Selects nothing.
    #[must_use]
    #[inline]
    pub fn selects_nothing(&self, phase: Command) -> bool {
        let targets = if phase == Command::Format {
            &self.format_targets
        } else if phase == Command::Lint {
            &self.lint_targets
        } else if phase == Command::Typecheck {
            &self.typecheck_targets
        } else if phase == Command::Generate {
            &self.generate_targets
        } else {
            return false;
        };
        self.scope == HintScope::Affected && targets.is_empty()
    }

    /// Verify generate request.
    #[must_use]
    #[inline]
    pub fn verify_generate_request(&self) -> GenerateRequest {
        self.generate_request(OperationMode::Check, Vec::new())
    }

    /// Verify quality request.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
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
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent on/off options, one per command line flag"
)]
/// Invocation.
pub struct Invocation {
    /// Accept.
    pub accept: Vec<String>,
    /// Accept license.
    pub accept_license: Vec<String>,
    /// Add missing.
    pub add_missing: bool,
    /// Affected.
    pub affected: bool,
    /// Affected handoff.
    pub affected_handoff: Option<AffectedHandoff>,
    /// Agent.
    pub agent: bool,
    /// Agents.
    pub agents: Vec<Agent>,
    /// Allow major.
    pub allow_major: bool,
    /// App args.
    pub app_args: Vec<String>,
    /// Apply.
    pub apply: bool,
    /// Automerge.
    pub automerge: Option<String>,
    /// Base.
    pub base: Option<String>,
    /// Bases.
    pub bases: bool,
    /// Bazel options.
    pub bazel_options: Vec<String>,
    /// Bazel startup options.
    pub bazel_startup_options: Vec<String>,
    /// Bench compare.
    pub bench_compare: Option<String>,
    /// Bench regression.
    pub bench_regression: Option<u32>,
    /// Budget.
    pub budget: Option<String>,
    /// Build slots.
    pub build_slots: Option<BuildSlots>,
    /// Build slots wait.
    pub build_slots_wait: Option<Duration>,
    /// Bundle.
    pub bundle: Option<String>,
    /// Capabilities.
    pub capabilities: bool,
    /// Cases.
    pub cases: bool,
    /// Check.
    pub check: bool,
    /// Ci.
    pub ci: Option<Ci>,
    /// Clean bazel.
    pub clean_bazel: bool,
    /// Color.
    pub color: ColorMode,
    /// Command.
    pub command: Command,
    /// Coverage.
    pub coverage: bool,
    /// Coverage minimums.
    pub coverage_minimums: dx_config::CoverageConfig,
    /// Create.
    pub create: Option<String>,
    /// Debug.
    pub debug: bool,
    /// Disk.
    pub disk: bool,
    /// Download age.
    pub download_age: Option<u32>,
    /// Expires.
    pub expires: Option<String>,
    /// Expunge.
    pub expunge: bool,
    /// Fail on.
    pub fail_on: Threshold,
    /// Files.
    pub files: bool,
    /// Force.
    pub force: bool,
    /// Frozen.
    pub frozen: bool,
    /// Here.
    pub here: bool,
    /// Host.
    pub host: Option<String>,
    /// Include edits.
    pub include_edits: bool,
    /// Jobs.
    pub jobs: Option<u16>,
    /// Lint closure.
    pub lint_closure: bool,
    /// Max findings.
    pub max_findings: Option<u32>,
    /// Max prs.
    pub max_prs: Option<u16>,
    /// Min age.
    pub min_age: Option<u32>,
    /// No generate.
    pub no_generate: bool,
    /// Offline.
    pub offline: bool,
    /// Online.
    pub online: bool,
    /// Open.
    pub open: bool,
    /// Outdated.
    pub outdated: bool,
    /// Output.
    pub output: OutputMode,
    /// Path only.
    pub path_only: bool,
    /// Piped.
    pub piped: bool,
    /// Plan only.
    pub plan_only: bool,
    /// Platforms.
    pub platforms: Vec<String>,
    /// Poll.
    pub poll: bool,
    /// Port.
    pub port: Option<u16>,
    /// Pr.
    pub pr: bool,
    /// Prune.
    pub prune: bool,
    /// Quiet.
    pub quiet: bool,
    /// Reason.
    pub reason: Option<String>,
    /// Release.
    pub release: bool,
    /// Repo.
    pub repo: Option<String>,
    /// Reports.
    pub reports: Vec<ReportRequest>,
    /// Serve.
    pub serve: bool,
    /// Since.
    pub since: Option<String>,
    /// Targets.
    pub targets: Vec<String>,
    /// Timings.
    pub timings: bool,
    /// To.
    pub to: Option<String>,
    /// Unsafe fixes.
    pub unsafe_fixes: bool,
    /// Vendor.
    pub vendor: Option<String>,
    /// Verbose.
    pub verbose: bool,
    /// Verify.
    pub verify: Option<String>,
    /// Workspace.
    pub workspace: Option<String>,
}

impl Invocation {
    /// Agent quiet flags.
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

    /// Analysis only.
    #[inline]
    pub fn analysis_only(&mut self) {
        self.bazel_options.push("--nobuild".to_owned());
    }

    /// App args.
    #[must_use]
    #[inline]
    pub fn app_args(&self) -> &[String] {
        &self.app_args
    }

    /// Applies.
    #[must_use]
    #[inline]
    pub fn applies(&self) -> bool {
        self.operation() == OperationMode::Apply
    }

    /// Bazel head.
    #[must_use]
    #[inline]
    pub fn bazel_head(&self) -> dx_process::BazelHead {
        dx_process::BazelHead::new(
            vec![self.build_mode().config_flag()],
            plan::shared_settings("build"),
            self.bazel_startup_options.clone(),
        )
    }

    /// Build mode.
    #[must_use]
    #[inline]
    pub fn build_mode(&self) -> BuildMode {
        resolve_build_mode(
            self.build_mode_flag(),
            None,
            BuildMode::default_for(self.command),
        )
    }

    /// Build mode flag.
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

    /// Chatty.
    #[must_use]
    #[inline]
    pub const fn chatty(&self) -> bool {
        dx_text_visible(&self.output) && !self.quiet
    }

    /// Common options.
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
            .collect()
    }

    /// Discard analysis state.
    #[inline]
    pub fn discard_analysis_state(&mut self) {
        self.bazel_options.extend(
            ["--notrack_incremental_state", "--nokeep_state_after_build"].map(str::to_owned),
        );
    }
    /// Edits version.
    #[must_use]
    #[inline]
    pub fn edits_version(&self) -> bool {
        self.command == Command::Update
            && matches!(self.targets.as_slice(), [_, version] if is_version(version))
    }

    /// Generate request.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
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
            writable: self.writable(),
        })
    }

    /// Is affected plan.
    #[must_use]
    #[inline]
    pub const fn is_affected_plan(&self) -> bool {
        self.affected_handoff.is_some()
    }

    /// Operation.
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

    /// Quality request.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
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
            writable: self.writable(),
        })
    }

    /// Quiet bazel options.
    #[must_use]
    #[inline]
    pub fn quiet_bazel_options(&self) -> Vec<String> {
        let mut options = self.agent_quiet_flags();
        options.extend(self.bazel_options.iter().cloned());
        options
    }

    /// Raw bazel options.
    #[must_use]
    #[inline]
    pub fn raw_bazel_options(&self) -> &[String] {
        &self.bazel_options
    }

    /// Started mode.
    #[must_use]
    #[inline]
    pub fn started_mode(&self) -> &'static str {
        if self.command.supports_apply() && !self.applies() {
            "check"
        } else {
            "default"
        }
    }

    fn test_phase(
        &self,
        command: Command,
        tests: &[String],
        reports: Vec<ReportRequest>,
        bazel_options: Vec<String>,
    ) -> Option<Box<Self>> {
        if tests.is_empty() {
            return None;
        }
        let mut phase = self.clone();
        phase.command = command;
        phase.apply = false;
        phase.reports = reports;
        phase.include_edits = false;
        phase.max_findings = None;
        phase.unsafe_fixes = false;
        phase.coverage = false;
        phase.targets = tests.to_vec();
        phase.bazel_options = bazel_options;
        phase.affected_handoff = None;
        Some(Box::new(phase))
    }

    /// Umbrella request.
    #[inline]
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn umbrella_request(&self) -> Result<UmbrellaRequest, dx_error::DxError> {
        if self.command != Command::Check {
            return Err(dx_error::DxError::usage(format!(
                "option \"--command\" is not supported by dx {}: want check",
                self.command.name()
            )));
        }
        let affected = self.is_affected_plan();
        let (test, coverage) = match self.affected_handoff.as_ref() {
            Some(handoff) if !self.applies() => (
                self.test_phase(
                    Command::Test,
                    &handoff.tests,
                    Vec::new(),
                    self.bazel_options.clone(),
                ),
                self.test_phase(
                    Command::Coverage,
                    &handoff.coverage_tests,
                    self.coverage_reports(),
                    super::exclude_tags(&self.bazel_options, &super::COVERAGE_EXCLUDED_TAGS),
                ),
            ),
            None if !self.applies() && self.targets == ["//..."] && self.coverage => {
                super::require_tags(&self.bazel_options, &super::COVERAGE_EXCLUDED_TAGS)
                    .map_or_else(
                        || {
                            (
                                self.test_phase(
                                    Command::Test,
                                    &self.targets,
                                    Vec::new(),
                                    self.bazel_options.clone(),
                                ),
                                None,
                            )
                        },
                        |test_options| {
                            (
                                self.test_phase(
                                    Command::Test,
                                    &self.targets,
                                    Vec::new(),
                                    test_options,
                                ),
                                self.test_phase(
                                    Command::Coverage,
                                    &self.targets,
                                    self.coverage_reports(),
                                    super::exclude_tags(
                                        &self.bazel_options,
                                        &super::COVERAGE_EXCLUDED_TAGS,
                                    ),
                                ),
                            )
                        },
                    )
            }
            None if !self.applies() && self.targets == ["//..."] => (
                self.test_phase(
                    Command::Test,
                    &self.targets,
                    Vec::new(),
                    self.bazel_options.clone(),
                ),
                None,
            ),
            _ => (None, None),
        };
        Ok(UmbrellaRequest {
            command: self.command,
            mode: self.operation(),
            apply: self.apply,
            targets: self.targets.clone(),
            scope: if affected {
                HintScope::Affected
            } else {
                HintScope::Targets(self.targets.clone())
            },
            generate_targets: self
                .affected_handoff
                .as_ref()
                .map_or_else(|| self.targets.clone(), |handoff| handoff.generate.clone()),
            format_targets: self
                .affected_handoff
                .as_ref()
                .map_or_else(|| self.targets.clone(), |handoff| handoff.format.clone()),
            lint_targets: self
                .affected_handoff
                .as_ref()
                .map_or_else(|| self.targets.clone(), |handoff| handoff.lint.clone()),
            typecheck_targets: self
                .affected_handoff
                .as_ref()
                .map_or_else(|| self.targets.clone(), |handoff| handoff.typecheck.clone()),
            test,
            coverage,
            commits_base: self
                .affected_handoff
                .as_ref()
                .and_then(|handoff| handoff.base.clone()),
            bazel_options: self.quiet_bazel_options(),
            bazel_startup_options: self.bazel_startup_options.clone(),
            workspace: self.workspace.clone(),
            common: self.common_options(),
            fail_on: self.fail_on,
            unsafe_fixes: self.unsafe_fixes,
            writable: self.writable(),
        })
    }

    fn writable(&self) -> Option<Vec<String>> {
        let handoff = self.affected_handoff.as_ref()?;
        handoff.writable.clone()
    }
}

/// Here scope.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Apply here.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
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

/// Bare scope note.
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
    use crate::args::TagFilter;
    use crate::plan;
    use std::fs;
    use std::path::Path;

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
        use dx_output::{ColorMode, OutputMode, Threshold};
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
            build_slots: None,
            build_slots_wait: None,
            poll: false,
            include_edits: false,
            max_findings: None,
            unsafe_fixes: false,
            online: false,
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
            affected: false,
            since: None,
            base: None,
            lint_closure: false,
            plan_only: false,
            affected_handoff: None,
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
    fn affected_phases_write_only_the_handed_off_paths() {
        let mut check = invocation_for(Command::Check, &["//a:x"]);
        let writable = vec!["a/BUILD.bazel".to_owned(), "a/x.rs".to_owned()];
        check.affected_handoff = Some(AffectedHandoff {
            writable: Some(writable.clone()),
            ..AffectedHandoff::default()
        });
        let request = check.umbrella_request().expect("umbrella");
        for phase in [Command::Format, Command::Lint, Command::Typecheck] {
            assert_eq!(
                request
                    .phase_quality_request(phase, Vec::new())
                    .expect("phase")
                    .writable,
                Some(writable.clone())
            );
        }
        let plain = invocation_for(Command::Check, &["//a:x"]);
        assert_eq!(
            plain
                .umbrella_request()
                .expect("umbrella")
                .phase_quality_request(Command::Lint, Vec::new())
                .expect("phase")
                .writable,
            None
        );
    }

    #[test]
    fn coverage_handoff_splits_the_tests_into_two_phases() {
        let mut check = invocation_for(Command::Check, &["//a:x"]);
        check.bazel_options = vec!["--test_tag_filters=-audit".to_owned()];
        check.reports = vec![
            ReportRequest {
                format: "sarif".to_owned(),
                destination: "check.sarif".to_owned(),
            },
            ReportRequest {
                format: "lcov".to_owned(),
                destination: "lcov.dat".to_owned(),
            },
        ];
        check.affected_handoff = Some(AffectedHandoff {
            tests: vec!["//a:plain_test".to_owned()],
            coverage_tests: vec!["//a:x_test".to_owned()],
            ..AffectedHandoff::default()
        });
        let request = check.umbrella_request().expect("umbrella");
        let test = request.test.expect("test phase");
        assert_eq!(test.command, Command::Test);
        assert_eq!(test.targets, ["//a:plain_test"]);
        assert_eq!(test.reports, []);
        let coverage = request.coverage.expect("coverage phase");
        assert_eq!(coverage.command, Command::Coverage);
        assert_eq!(coverage.targets, ["//a:x_test"]);
        assert_eq!(coverage.reports, check.reports[1..]);
        assert_eq!(
            coverage.bazel_options,
            [format!(
                "--test_tag_filters=-audit,-{}",
                COVERAGE_EXCLUDED_TAGS.join(",-")
            )]
        );
    }

    #[test]
    fn empty_test_lists_plan_no_test_phase() {
        let mut check = invocation_for(Command::Check, &["//a:x"]);
        check.affected_handoff = Some(AffectedHandoff::default());
        let request = check.umbrella_request().expect("umbrella");
        assert!(request.test.is_none());
        assert!(request.coverage.is_none());
    }

    #[test]
    fn full_repo_check_tests_everything_unless_applying() {
        let check = invocation_for(Command::Check, &["//..."]);
        let request = check.umbrella_request().expect("umbrella");
        let test = request.test.expect("test phase");
        assert_eq!(test.command, Command::Test);
        assert_eq!(test.targets, ["//..."]);
        assert!(request.coverage.is_none());

        let narrowed = invocation_for(Command::Check, &["//a/..."]);
        assert!(
            narrowed
                .umbrella_request()
                .expect("umbrella")
                .test
                .is_none()
        );

        let mut fix = invocation_for(Command::Check, &["//..."]);
        fix.apply = true;
        let request_second = fix.umbrella_request().expect("umbrella");
        assert!(request_second.test.is_none());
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
        let test = request.test.expect("test phase");
        assert_eq!(test.command, Command::Test);
        assert_eq!(test.targets, ["//..."]);
        assert_eq!(test.reports, []);
        let tags = |options: &[String]| TagFilter::from_options(options);
        for excluded in COVERAGE_EXCLUDED_TAGS {
            let carrying = vec![excluded.to_owned()];
            assert!(tags(&test.bazel_options).admits(&carrying), "{excluded}");
            assert!(
                !tags(&coverage.bazel_options).admits(&carrying),
                "{excluded}"
            );
        }
        let plain = vec!["small".to_owned()];
        assert!(!tags(&test.bazel_options).admits(&plain));
        assert!(tags(&coverage.bazel_options).admits(&plain));
        let audit = vec!["audit".to_owned(), "no-coverage".to_owned()];
        assert!(!tags(&test.bazel_options).admits(&audit));
        assert!(!tags(&coverage.bazel_options).admits(&audit));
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
        let mut affected = invocation_for(Command::Check, &["//a:x", "//a:y", "//b:user"]);
        affected.affected_handoff = Some(AffectedHandoff {
            generate: vec!["//a/...".to_owned()],
            format: vec!["//a:x".to_owned()],
            lint: vec!["//a:x".to_owned(), "//a:y".to_owned()],
            typecheck: vec!["//a:x".to_owned(), "//b:user".to_owned()],
            ..AffectedHandoff::default()
        });
        let request = affected.umbrella_request().expect("umbrella");
        assert_eq!(request.scope, HintScope::Affected);
        let phase = request
            .phase_quality_request(Command::Format, Vec::new())
            .expect("phase");
        assert_eq!(
            phase.origin,
            Some(UmbrellaOrigin {
                command: Command::Check,
                scope: HintScope::Affected,
            })
        );
        assert_eq!(phase.targets, vec!["//a:x".to_owned()]);
        assert_eq!(
            request
                .verify_quality_request(Command::Format)
                .expect("verify")
                .targets,
            vec!["//a:x".to_owned()]
        );
        assert_eq!(
            request
                .phase_quality_request(Command::Lint, Vec::new())
                .expect("phase")
                .targets,
            vec!["//a:x".to_owned(), "//a:y".to_owned()]
        );
        assert_eq!(
            request
                .verify_quality_request(Command::Lint)
                .expect("verify")
                .targets,
            vec!["//a:x".to_owned(), "//a:y".to_owned()]
        );
        assert_eq!(
            request
                .phase_quality_request(Command::Typecheck, Vec::new())
                .expect("phase")
                .targets,
            vec!["//a:x".to_owned(), "//b:user".to_owned()]
        );
        assert_eq!(
            request.phase_generate_request(Vec::new()).targets,
            vec!["//a/...".to_owned()]
        );
        assert_eq!(
            request.verify_generate_request().targets,
            vec!["//a/...".to_owned()]
        );

        let mut fix = invocation_for(Command::Check, &["//a/..."]);
        fix.apply = true;
        let request_second = fix.umbrella_request().expect("umbrella");
        assert_eq!(
            request_second.scope,
            HintScope::Targets(vec!["//a/...".to_owned()])
        );
        let verify = request_second
            .verify_quality_request(Command::Lint)
            .expect("verify");
        assert_eq!(
            verify.origin.map(|origin| origin.command),
            Some(Command::Check)
        );

        let direct = invocation_for(Command::Lint, &["//a/..."]);
        assert_eq!(direct.quality_request().expect("quality").origin, None);
    }

    #[test]
    fn affected_phases_with_no_targets_select_nothing() {
        let mut affected = invocation_for(Command::Check, &["//svc:bin"]);
        affected.affected_handoff = Some(AffectedHandoff::default());
        let request = affected.umbrella_request().expect("umbrella");
        assert!(request.selects_nothing(Command::Format));
        assert!(request.selects_nothing(Command::Lint));
        assert!(request.selects_nothing(Command::Typecheck));
        assert!(request.selects_nothing(Command::Generate));
        let plain = invocation_for(Command::Check, &[]);
        let request_second = plain.umbrella_request().expect("umbrella");
        assert!(!request_second.selects_nothing(Command::Lint));
    }

    #[test]
    fn affected_fix_scopes_generate_apply_and_verify_to_packages() {
        let mut fix = invocation_for(Command::Check, &["//a:x", "//b:y"]);
        fix.apply = true;
        let want = vec!["//a/...".to_owned(), "//b/...".to_owned()];
        fix.affected_handoff = Some(AffectedHandoff {
            generate: want.clone(),
            ..AffectedHandoff::default()
        });
        let request = fix.umbrella_request().expect("umbrella");
        let phase = request.phase_generate_request(Vec::new());
        assert_eq!(phase.mode, OperationMode::Apply);
        assert_eq!(phase.targets, want);
        let verify = request.verify_generate_request();
        assert_eq!(verify.mode, OperationMode::Check);
        assert_eq!(verify.targets, want);
    }

    #[test]
    fn affected_repo_scope_keeps_generate_repo_wide() {
        let mut check = invocation_for(Command::Check, &["//..."]);
        check.affected_handoff = Some(AffectedHandoff {
            generate: vec!["//...".to_owned()],
            ..AffectedHandoff::default()
        });
        let request = check.umbrella_request().expect("umbrella");
        assert_eq!(
            request.phase_generate_request(Vec::new()).targets,
            vec!["//...".to_owned()]
        );
        assert_eq!(
            request.verify_generate_request().targets,
            vec!["//...".to_owned()]
        );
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

        let scratch = dx_test_scratch::scratch("dx-here-bazel-run-").unwrap();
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
    fn analysis_only_stops_the_build_after_analysis() {
        let mut build = parsed(&["build", "--", "--jobs=4"]);
        build.analysis_only();
        assert_eq!(build.raw_bazel_options(), ["--jobs=4", "--nobuild"]);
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
