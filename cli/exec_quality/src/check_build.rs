#[cfg(test)]
#[path = "check_build_tests.rs"]
mod tests;
use crate::results::Collected;
use crate::{LaunchedBuild, Marked, finished_build, launch_build};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_adopt::SourceTree;
use dx_bep::{Foreign, aspect_key, target_key};
use dx_error::notice::NoticeCode;
use dx_exec_core::common::{
    BAZEL_INTERRUPTED, BAZEL_NO_TESTS, BAZEL_TESTS_FAILED, BazelEnd, BuildReadout, Env, FileChange,
    PhaseKind, emit_built, host_failed, own_account, resolve_failed, stopped_bazel,
};
use dx_lcov::SOURCES_ASPECT;
use dx_output::{
    ActionCounts, DiagnosticEvent, MnemonicCpu, NoticeEvent, OutputMode, notice_event,
};
use dx_plan::args::{Command, Invocation, QualityRequest, UmbrellaRequest, every_test_covered};
use dx_plan::plan::{
    QUALITY_COMMANDS, Selection, plan_checks_with_tests, plan_shared_build, results_group,
};
use dx_plan::resolve::{
    QueryRunner, ResolveError, ResolvedScope, ScopedSources, exclude_inert, resolve_for_check,
};
use dx_process_core::{interrupted, lifecycle::deadline_passed};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use std::rc::Rc;

#[derive(Debug)]
pub struct SharedChecks {
    build: Option<SharedBuild>,
    memo: ScopeMemo,
    pending: Vec<QualityRequest>,
    tests: Option<JoinedTests>,
    timing: Option<BuildTiming>,
}

#[derive(Debug, Default)]
pub(crate) struct Notified {
    pub(crate) bound_configs: bool,
    pub(crate) skipped: BTreeSet<(String, String)>,
    pub(crate) unchecked: bool,
    pub(crate) unplaced: bool,
    pub(crate) unplaced_fails: bool,
    pub(crate) unread: BTreeSet<String>,
}

impl Notified {
    pub(crate) fn warn_unread(
        &mut self,
        output: OutputMode,
        out: &mut dyn Write,
        err: &mut dyn Write,
        unread: &BTreeMap<String, String>,
    ) -> Result<(), i32> {
        for (path, reason) in unread {
            if !self.unread.insert(path.clone()) {
                continue;
            }
            let message = format!(
                "skipped {path}, which git does not track: {reason}; make it readable or delete it"
            );
            dx_output::write_stderr(
                err,
                format_args!("dx: {}: {message}\n", NoticeCode::UnreadableFile.name()),
            );
            if output == OutputMode::Json {
                emit_built(
                    out,
                    notice_event(&NoticeEvent {
                        path: Some(path.clone()),
                        ..NoticeEvent::warning(NoticeCode::UnreadableFile, message)
                    }),
                )?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct QualityFindings {
    pub changes: Vec<FileChange>,
    pub conflicts: BTreeSet<String>,
    pub mixed_originals: BTreeSet<String>,
    pub original_digests: BTreeMap<String, [u8; 32]>,
    pub status: Vec<DiagnosticEvent>,
}

#[derive(Debug, Default)]
pub(crate) struct Capture {
    enabled: bool,
    findings: Option<QualityFindings>,
}

impl Capture {
    pub(crate) fn record(&mut self, collected: &Collected, status: &[DiagnosticEvent]) {
        if self.enabled {
            self.findings = Some(QualityFindings {
                changes: collected.changes.clone(),
                conflicts: collected
                    .conflicts
                    .iter()
                    .map(|conflict| conflict.path.clone())
                    .collect(),
                mixed_originals: collected.mixed_originals.clone(),
                original_digests: collected.original_digests.clone(),
                status: status.to_vec(),
            });
        }
    }
}

#[derive(Debug)]
pub struct UmbrellaChecks {
    capture: Capture,
    notified: Notified,
    shared: SharedChecks,
}

impl UmbrellaChecks {
    #[inline]
    #[must_use]
    pub fn capturing(request: &UmbrellaRequest) -> Self {
        Self {
            capture: Capture {
                enabled: true,
                findings: None,
            },
            ..Self::verifying(request, &QUALITY_COMMANDS)
        }
    }

    #[inline]
    #[must_use]
    pub const fn has_unplaced_files(&self) -> bool {
        self.notified.unplaced_fails
    }

    #[inline]
    #[must_use]
    pub fn holds_stopped(&self, command: Command) -> bool {
        self.shared.holds_stopped(command)
    }

    #[inline]
    #[must_use]
    pub fn new(request: &UmbrellaRequest) -> Self {
        Self {
            capture: Capture::default(),
            notified: Notified::default(),
            shared: SharedChecks::new(joined_phases(request)),
        }
    }

    #[inline]
    pub fn replan(&mut self, request: &UmbrellaRequest) {
        self.shared = SharedChecks::new(joined_phases(request));
        self.shared.tests = request.tests.as_deref().and_then(JoinedTests::planned);
    }

    #[inline]
    pub fn sources_changed(&mut self) {
        self.shared.restart();
    }

    pub(crate) const fn split(&mut self) -> (&mut SharedChecks, &mut Notified, &mut Capture) {
        (&mut self.shared, &mut self.notified, &mut self.capture)
    }

    #[inline]
    pub const fn take_findings(&mut self) -> Option<QualityFindings> {
        self.capture.findings.take()
    }

    #[inline]
    pub fn take_tests(&mut self) -> Option<TestRun> {
        self.shared.tests.take()?.run
    }

    #[inline]
    #[must_use]
    pub fn testless(&self, test: &Invocation) -> bool {
        test.command == Command::Test
            && test.targets == ["//..."]
            && test.raw_bazel_options().is_empty()
            && self
                .shared
                .memo
                .marks
                .get(&(test.targets.clone(), test.bazel_startup_options.clone()))
                .is_some_and(|marked| marked.inert.no_test_rules())
    }

    #[inline]
    pub const fn take_timing(&mut self) -> Option<BuildTiming> {
        self.shared.take_timing()
    }

    #[inline]
    #[must_use]
    pub fn verifying(request: &UmbrellaRequest, phases: &[Command]) -> Self {
        Self {
            capture: Capture::default(),
            notified: Notified::default(),
            shared: SharedChecks::new(
                phases
                    .iter()
                    .filter_map(|phase| request.verify_quality_request(*phase).ok())
                    .collect(),
            ),
        }
    }
}

fn joined_phases(request: &UmbrellaRequest) -> Vec<QualityRequest> {
    QUALITY_COMMANDS
        .into_iter()
        .filter(|phase| !request.applies() || *phase != Command::Format)
        .filter_map(|phase| request.phase_quality_request(phase, Vec::new()).ok())
        .collect()
}

const TEST_FILTER: &str = "--test_filter";

type JoinedRun = (Command, Vec<String>);

#[derive(Debug)]
struct JoinedTests {
    command: Command,
    run: Option<TestRun>,
    targets: Vec<String>,
}

impl JoinedTests {
    fn planned(test: &Invocation) -> Option<Self> {
        let filtered = test.raw_bazel_options().iter().any(|option| {
            option
                .strip_prefix(TEST_FILTER)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
        });
        (!filtered).then(|| Self {
            command: test.command,
            run: None,
            targets: test.targets.clone(),
        })
    }

    fn options(&self, checks: &[String]) -> Vec<String> {
        if self.command == Command::Coverage {
            every_test_covered(checks)
        } else {
            checks.to_vec()
        }
    }
}

#[derive(Debug)]
pub struct TestRun {
    pub code: i32,
    pub events: Rc<EventFile>,
    pub foreign: Foreign,
    pub started: Instant,
    pub stopped: bool,
}

#[derive(Debug)]
pub struct EventFile(PathBuf);

impl EventFile {
    #[inline]
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for EventFile {
    #[inline]
    fn drop(&mut self) {
        dx_atomic_fs::discard_file(&self.0);
    }
}

const TOP_MNEMONICS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildTiming {
    pub actions: Option<ActionCounts>,
    pub configured_targets: Option<u64>,
    pub critical_path_ms: Option<u64>,
    pub finished: bool,
    pub mnemonics: Vec<MnemonicCpu>,
    pub wall: Duration,
}

type ScopeKey = (Vec<String>, Vec<String>);

#[derive(Debug, Default)]
pub(crate) struct ScopeMemo {
    ahead: Vec<Vec<String>>,
    marks: BTreeMap<ScopeKey, Marked>,
    resolved: BTreeMap<ScopeKey, ResolvedScope>,
    sources: BTreeMap<Vec<String>, ScopedSources>,
}

impl ScopeMemo {
    fn ahead_of(pending: &[QualityRequest]) -> Self {
        Self {
            ahead: pending
                .iter()
                .map(|request| request.targets.clone())
                .collect(),
            ..Self::default()
        }
    }

    pub(crate) fn marks(
        &mut self,
        targets: &[String],
        startup: &[String],
        tree: &SourceTree,
        runner: &dyn QueryRunner,
    ) -> Result<Marked, ResolveError> {
        let key = (targets.to_vec(), startup.to_vec());
        if let Some(known) = self.marks.get(&key) {
            return Ok(known.clone());
        }
        self.learn_ahead(targets, startup, tree, runner);
        let sources = self.sources.entry(startup.to_vec()).or_default();
        let found = crate::mark_scope(sources, targets, startup, tree, runner)?;
        drop(self.marks.insert(key, found.clone()));
        Ok(found)
    }

    fn learn_ahead(
        &mut self,
        targets: &[String],
        startup: &[String],
        tree: &SourceTree,
        runner: &dyn QueryRunner,
    ) {
        let mut union: BTreeSet<String> = targets.iter().cloned().collect();
        let wanted = union.len();
        for pending in core::mem::take(&mut self.ahead) {
            if let Ok(scope) = self.resolve(&pending, startup, tree, runner) {
                union.extend(scope.targets);
            }
        }
        if union.len() > wanted {
            let union: Vec<String> = union.into_iter().collect();
            drop(self.marks(&union, startup, tree, runner));
        }
    }

    pub(crate) fn resolve(
        &mut self,
        targets: &[String],
        startup: &[String],
        tree: &SourceTree,
        runner: &dyn QueryRunner,
    ) -> Result<ResolvedScope, ResolveError> {
        let key = (targets.to_vec(), startup.to_vec());
        if let Some(known) = self.resolved.get(&key) {
            return Ok(known.clone());
        }
        let found = resolve_for_check(targets, tree, runner, startup)?;
        drop(self.resolved.insert(key, found.clone()));
        Ok(found)
    }
}

#[derive(Debug)]
struct SharedBuild {
    bazel_options: Vec<String>,
    bep: Rc<EventFile>,
    code: i32,
    events: Option<Rc<dx_bep::OutputEvents>>,
    failing: Option<BTreeSet<Failing>>,
    failures: Option<Rc<dx_bep::BuildFailures>>,
    members: Vec<Member>,
    stopped: bool,
    unbuilt_tests: BTreeSet<String>,
    unread: usize,
}

#[derive(Debug)]
struct Member {
    checks: BTreeMap<String, String>,
    command: Command,
    resolved: ResolvedScope,
}

type Failing = (Option<String>, Option<String>);
type SharedRun = (Result<SharedBuild, i32>, BuildReadout);

pub(crate) struct SharedRead {
    pub actions: Option<ActionCounts>,
    pub bep: PathBuf,
    pub code: i32,
    pub events: Option<Rc<dx_bep::OutputEvents>>,
    pub failures: Option<Rc<dx_bep::BuildFailures>>,
    pub foreign: Foreign,
    pub stopped: bool,
}

impl SharedChecks {
    pub(crate) fn forget(&mut self, command: Command) {
        self.pending.retain(|pending| pending.command != command);
    }

    pub(crate) fn finish_read(&mut self) {
        if let Some(build) = &mut self.build {
            build.unread = build.unread.saturating_sub(1);
            if build.unread == 0 {
                self.build = None;
            }
        }
    }

    fn holds_stopped(&self, command: Command) -> bool {
        if matches!(command, Command::Test | Command::Coverage) {
            return self
                .tests
                .as_ref()
                .and_then(|tests| tests.run.as_ref())
                .is_some_and(|run| run.stopped);
        }
        self.plans(command)
            && self.build.as_ref().is_some_and(|build| {
                build.stopped && build.members.iter().any(|member| member.command == command)
            })
    }

    pub(crate) const fn memo_mut(&mut self) -> &mut ScopeMemo {
        &mut self.memo
    }

    fn new(pending: Vec<QualityRequest>) -> Self {
        Self {
            build: None,
            memo: ScopeMemo::ahead_of(&pending),
            pending,
            tests: None,
            timing: None,
        }
    }

    fn plans(&self, command: Command) -> bool {
        self.pending
            .iter()
            .any(|pending| pending.command == command)
    }

    fn restart(&mut self) {
        self.build = None;
        if let Some(tests) = &mut self.tests {
            tests.run = None;
        }
        self.memo = ScopeMemo::ahead_of(&self.pending);
    }

    const fn take_timing(&mut self) -> Option<BuildTiming> {
        self.timing.take()
    }

    pub(crate) fn read(
        &mut self,
        raw: &QualityRequest,
        request: &QualityRequest,
        resolved: &ResolvedScope,
        env: &mut Env<'_>,
        kind: &mut PhaseKind,
    ) -> Result<Option<SharedRead>, i32> {
        if !self.plans(raw.command) {
            return Ok(None);
        }
        self.forget(raw.command);
        let mut actions = None;
        let joins = self
            .build
            .as_ref()
            .is_some_and(|build| build.serves(request, resolved));
        if !joins {
            let started = Instant::now();
            self.build = None;
            let memo = &mut self.memo;
            let joined = self
                .tests
                .as_ref()
                .filter(|tests| tests.run.is_none())
                .filter(|tests| {
                    memo.resolve(
                        &tests.targets,
                        &request.bazel_startup_options,
                        env.tree,
                        env.query_runner,
                    )
                    .is_ok_and(|scope| {
                        scope.targets == resolved.targets && scope.excluded == resolved.excluded
                    })
                })
                .map(|tests| (tests.command, tests.options(&request.bazel_options)));
            let mut members = vec![(raw.command, resolved.clone())];
            members.extend(
                self.pending
                    .iter()
                    .filter(|pending| same_build(pending, raw))
                    .filter_map(|pending| {
                        let scope = memo
                            .resolve(
                                &pending.targets,
                                &request.bazel_startup_options,
                                env.tree,
                                env.query_runner,
                            )
                            .ok()?;
                        shares_build(&scope, resolved).then_some((pending.command, scope))
                    }),
            );
            let prior = env.actions.take_phase();
            let ran = SharedBuild::run((&members, joined.as_ref()), request, env, kind, memo);
            let ran_actions = env.actions.take_phase();
            env.actions.restore_phase(prior);
            let Some((build, readout)) = ran? else {
                return Ok(None);
            };
            let totals = readout.totals.unwrap_or_default();
            self.timing = Some(BuildTiming {
                actions: ran_actions,
                configured_targets: totals.configured_targets,
                critical_path_ms: totals.critical_path_ms,
                finished: build
                    .as_ref()
                    .is_ok_and(|done| !done.stopped && done.code != BAZEL_INTERRUPTED),
                mnemonics: totals
                    .mnemonics
                    .into_iter()
                    .filter(|row| row.cpu_ms > 0)
                    .take(TOP_MNEMONICS)
                    .map(|row| MnemonicCpu {
                        cpu_ms: row.cpu_ms,
                        executed: row.executed,
                        mnemonic: row.mnemonic,
                    })
                    .collect(),
                wall: started.elapsed(),
            });
            let build = build?;
            if let Some(tests) = &mut self.tests
                && joined.is_some()
            {
                tests.run = Some(TestRun {
                    code: build.tests_code(),
                    events: Rc::clone(&build.bep),
                    foreign: Foreign {
                        labels: build.check_labels(),
                        ..Foreign::default()
                    },
                    started,
                    stopped: build.stopped,
                });
            }
            self.build = Some(build);
            actions = readout.counts;
        }
        Ok(self.build.as_ref().map(|build| SharedRead {
            bep: build.bep.path().to_path_buf(),
            events: build.events.clone(),
            failures: build.failures.clone(),
            foreign: build.foreign(request.command),
            code: build.phase_code(request.command),
            actions,
            stopped: build.stopped,
        }))
    }
}

impl SharedBuild {
    fn check_labels(&self) -> BTreeSet<String> {
        self.members
            .iter()
            .flat_map(|member| member.checks.keys().cloned())
            .collect()
    }

    fn foreign(&self, command: Command) -> Foreign {
        let (own, others): (Vec<&Member>, Vec<&Member>) = self
            .members
            .iter()
            .partition(|member| member.command == command);
        let own_labels: BTreeSet<String> = own
            .iter()
            .flat_map(|member| target_keys(&member.resolved).unwrap_or_default())
            .chain(own.iter().flat_map(|member| member.checks.keys().cloned()))
            .collect();
        Foreign {
            aspects: BTreeSet::from([SOURCES_ASPECT.to_owned()]),
            labels: others
                .iter()
                .flat_map(|member| target_keys(&member.resolved).unwrap_or_default())
                .chain(self.check_labels())
                .filter(|label| !own_labels.contains(label))
                .collect(),
            owners: own
                .iter()
                .flat_map(|member| member.checks.clone())
                .collect(),
            unbuilt_tests: self.unbuilt_tests.clone(),
        }
    }

    fn phase_code(&self, command: Command) -> i32 {
        if self.code == 0i32 {
            return 0;
        }
        let foreign = self.foreign(command);
        let owns = |(label, aspect): &Failing| !foreign.covers(label.as_deref(), aspect.as_deref());
        match &self.failing {
            Some(failing) if !failing.iter().any(owns) => 0,
            Some(_) | None => self.code,
        }
    }

    fn run(
        (members, joined): (&[(Command, ResolvedScope)], Option<&JoinedRun>),
        request: &QualityRequest,
        env: &mut Env<'_>,
        kind: &mut PhaseKind,
        memo: &mut ScopeMemo,
    ) -> Result<Option<SharedRun>, i32> {
        let Some(scope) = union_scope(members) else {
            return Ok(None);
        };
        let marked = match memo.marks(
            &scope.targets,
            &request.bazel_startup_options,
            env.tree,
            env.query_runner,
        ) {
            Ok(marked) => marked,
            Err(error) => {
                return Err(resolve_failed(
                    request.common.output,
                    env.out,
                    env.err,
                    &error,
                ));
            }
        };
        let mut checks = Vec::new();
        for (command, resolved) in members {
            match marked.select(resolved, *command) {
                Ok(selected) => checks.push(selected.owners),
                Err(error) => {
                    return Err(resolve_failed(
                        request.common.output,
                        env.out,
                        env.err,
                        &error,
                    ));
                }
            }
        }
        let check_labels: Vec<String> = checks
            .iter()
            .flat_map(|owners| owners.keys().cloned())
            .collect();
        let kept = match joined {
            Some((Command::Coverage, _)) => scope,
            Some(_) => exclude_inert(scope, &marked.inert.without_tests()),
            None => exclude_inert(scope, &marked.inert),
        };
        let file = EventFile(
            env.temp_dir
                .join(format!("dx-bep-{}-{}-shared.bin", env.pid, env.nonce)),
        );
        let bep = file.path();
        let Some(bep_text) = bep.to_str() else {
            return Ok(None);
        };
        let selection = Selection {
            checks: &check_labels,
            unsafe_fixes: request.unsafe_fixes,
            online: request.online,
        };
        let startup = &request.bazel_startup_options;
        let planned = match joined {
            Some((tests, options)) => {
                plan_checks_with_tests(*tests, &kept, options, bep_text, startup, selection)
            }
            None => plan_shared_build(&kept, &request.bazel_options, bep_text, startup, selection),
        };
        let Ok(plan) = planned else {
            return Ok(None);
        };
        let LaunchedBuild {
            events,
            failures,
            ran,
            readout,
        } = launch_build(request, env, &plan.argv, bep);
        let cancelled = interrupted().is_some() && !deadline_passed();
        let stopped = ran == Ok(BazelEnd::Signalled) && events.is_some() && !cancelled;
        let code = if stopped {
            stopped_bazel().exit
        } else {
            match finished_build(ran, request, env, kind, bep) {
                Ok(code) => code,
                Err(exit) => return Ok(Some((Err(exit), readout))),
            }
        };
        let failing = if stopped {
            None
        } else {
            failing_targets(events.as_deref(), code, request, env)
        };
        let failures = failures
            .filter(|_| code != 0i32)
            .map(|found| {
                if stopped {
                    found.without_cancelled()
                } else {
                    found
                }
            })
            .map(Rc::new);
        let resolved_members = members
            .iter()
            .zip(checks)
            .map(|((command, resolved), checks)| Member {
                checks,
                command: *command,
                resolved: resolved.clone(),
            })
            .collect();
        let unbuilt_tests = match (joined, events.as_deref()) {
            (Some(_), Some(events)) => events.unbuilt_tests(),
            _ => BTreeSet::new(),
        };
        let build = Self {
            bep: Rc::new(file),
            events,
            members: resolved_members,
            bazel_options: request.bazel_options.clone(),
            code,
            failing,
            failures,
            stopped,
            unbuilt_tests,
            unread: members.len(),
        };
        Ok(Some((Ok(build), readout)))
    }

    fn tests_code(&self) -> i32 {
        if matches!(self.code, 0i32 | BAZEL_TESTS_FAILED | BAZEL_NO_TESTS) {
            return self.code;
        }
        let (Some(failing), Some(events)) = (&self.failing, &self.events) else {
            return self.code;
        };
        let tests = events.tests();
        let checks = self.check_labels();
        let is_check = |label: &Option<String>| {
            label
                .as_deref()
                .and_then(target_key)
                .is_some_and(|key| checks.contains(&key))
        };
        if tests.aborted > 0
            || failing
                .iter()
                .any(|failure| tests_own(failure) && !is_check(&failure.0))
        {
            self.code
        } else if tests.failed > 0 {
            BAZEL_TESTS_FAILED
        } else if tests.finished == 0 {
            BAZEL_NO_TESTS
        } else {
            0
        }
    }

    fn serves(&self, request: &QualityRequest, resolved: &ResolvedScope) -> bool {
        self.members
            .iter()
            .any(|member| member.command == request.command && member.resolved == *resolved)
            && self.bazel_options == request.bazel_options
    }
}

fn tests_own((_, aspect): &Failing) -> bool {
    aspect.as_deref().is_none_or(|key| key == SOURCES_ASPECT)
}

fn same_build(left_value: &QualityRequest, second: &QualityRequest) -> bool {
    left_value.mode == second.mode
        && left_value.bazel_options == second.bazel_options
        && left_value.bazel_startup_options == second.bazel_startup_options
        && left_value.unsafe_fixes == second.unsafe_fixes
        && left_value.online == second.online
}

fn shares_build(scope: &ResolvedScope, leader: &ResolvedScope) -> bool {
    scope == leader || (target_keys(scope).is_some() && target_keys(leader).is_some())
}

fn target_keys(resolved: &ResolvedScope) -> Option<BTreeSet<String>> {
    if !resolved.excluded.is_empty() {
        return None;
    }
    resolved
        .targets
        .iter()
        .map(|target| target_key(target))
        .collect()
}

fn union_scope(members: &[(Command, ResolvedScope)]) -> Option<ResolvedScope> {
    let (_, first) = members.first()?;
    if members.iter().all(|(_, resolved)| resolved == first) {
        return Some(first.clone());
    }
    let mut targets: Vec<String> = members
        .iter()
        .flat_map(|(_, resolved)| resolved.targets.iter().cloned())
        .collect();
    targets.sort();
    targets.dedup();
    let mut kept: Vec<String> = members
        .iter()
        .flat_map(|(_, resolved)| resolved.kept.iter().cloned())
        .collect();
    kept.sort();
    kept.dedup();
    Some(ResolvedScope {
        scope: dx_process::Scope::Labels(targets.clone()),
        targets,
        excluded: Vec::new(),
        kept,
    })
}

fn failing_targets(
    events: Option<&dx_bep::OutputEvents>,
    code: i32,
    request: &QualityRequest,
    env: &Env<'_>,
) -> Option<BTreeSet<Failing>> {
    if code == 0i32 {
        return Some(BTreeSet::new());
    }
    if host_failed(code) || code == BAZEL_INTERRUPTED {
        return None;
    }
    let group = results_group(request.unsafe_fixes);
    let account = own_account(events?, group, env.workspace, &Foreign::default()).ok()?;
    let key = |label: Option<&String>, aspect: Option<&String>| {
        (
            label.cloned(),
            aspect.map(|aspect| aspect_key(aspect).to_owned()),
        )
    };
    let failing: BTreeSet<Failing> = account
        .targets
        .iter()
        .filter(|target| !target.success)
        .map(|target| key(Some(&target.label), target.aspect.as_ref()))
        .chain(
            account
                .missing_events()
                .map(|gap| key(gap.label.as_ref(), gap.aspect.as_ref())),
        )
        .collect();
    (!failing.is_empty() || matches!(code, BAZEL_TESTS_FAILED | BAZEL_NO_TESTS)).then_some(failing)
}
