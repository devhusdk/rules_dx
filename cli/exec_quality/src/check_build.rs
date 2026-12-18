#[cfg(test)]
#[path = "check_build_tests.rs"]
mod tests;
use crate::run_build;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_bep::{Foreign, aspect_key, target_key};
use dx_exec_core::common::{
    BAZEL_INTERRUPTED, BuildReadout, Env, PhaseKind, own_account, read_output_events,
    resolve_failed, server_died,
};
use dx_exec_reports::build_failures::read_build_failures;
use dx_output::{ActionCounts, MnemonicCpu};
use dx_path::state::QUALITY_MARKS;
use dx_plan::args::{Command, QualityRequest, UmbrellaRequest};
use dx_plan::plan::{
    Consumer, OUTPUT_GROUP, QUALITY_COMMANDS, Selection, bundle_event_key, bundles,
    plan_shared_build,
};
use dx_plan::resolve::{
    QueryRunner, ResolveError, ResolvedScope, ScopedSources, exclude_inert, resolve,
};
use dx_source_stamp::SourceStamp;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use std::rc::Rc;

#[derive(Debug)]
pub struct SharedChecks {
    build: Option<SharedBuild>,
    memo: ScopeMemo,
    notified: bool,
    pending: Vec<QualityRequest>,
    timing: Option<BuildTiming>,
}

const TOP_MNEMONICS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildTiming {
    pub actions: Option<ActionCounts>,
    pub critical_path_ms: Option<u64>,
    pub mnemonics: Vec<MnemonicCpu>,
    pub wall: Duration,
}

type ScopeKey = (Vec<String>, Vec<String>);

pub(crate) struct ScopeQuery<'query> {
    pub(crate) options: &'query [String],
    pub(crate) runner: &'query dyn QueryRunner,
    pub(crate) startup: &'query [String],
    pub(crate) vars: Vec<(OsString, OsString)>,
    pub(crate) workspace: &'query Path,
}

impl<'query> ScopeQuery<'query> {
    pub(crate) fn of(request: &'query QualityRequest, env: &'query Env<'_>) -> Self {
        Self {
            options: &request.bazel_options,
            runner: env.query_runner,
            startup: &request.bazel_startup_options,
            vars: env.runner.vars(),
            workspace: env.workspace,
        }
    }

    fn stamp(&self, targets: &[String]) -> SourceStamp {
        let key = [
            QUALITY_MARKS.to_owned(),
            serde_json::json!([targets, self.options, self.startup]).to_string(),
        ];
        SourceStamp::new(
            self.workspace,
            QUALITY_MARKS,
            &key,
            self.startup,
            self.options,
            self.vars.clone(),
        )
    }
}

#[derive(Debug, Default)]
pub(crate) struct ScopeMemo {
    ahead: Vec<Vec<String>>,
    marks: BTreeMap<ScopeKey, BTreeSet<String>>,
    resolved: BTreeMap<ScopeKey, ResolvedScope>,
    sources: BTreeMap<Vec<String>, ScopedSources>,
}

impl ScopeMemo {
    pub(crate) fn marks(
        &mut self,
        targets: &[String],
        query: &ScopeQuery<'_>,
    ) -> Result<BTreeSet<String>, ResolveError> {
        let key = (targets.to_vec(), query.startup.to_vec());
        if let Some(known) = self.marks.get(&key) {
            return Ok(known.clone());
        }
        let stamp = query.stamp(targets);
        let recorded = stamp
            .read()
            .and_then(|body| String::from_utf8(body).ok())
            .map(|text| text.lines().map(str::to_owned).collect());
        let found = if let Some(recorded) = recorded {
            recorded
        } else {
            self.learn_ahead(targets, query);
            let sources = self.sources.entry(query.startup.to_vec()).or_default();
            let (found, settled) = crate::quality_marks(
                sources,
                targets,
                query.startup,
                query.workspace,
                query.runner,
            )?;
            if settled {
                let lines: Vec<&str> = found.iter().map(String::as_str).collect();
                stamp.write(lines.join("\n").as_bytes());
            }
            found
        };
        drop(self.marks.insert(key, found.clone()));
        Ok(found)
    }

    fn learn_ahead(&mut self, targets: &[String], query: &ScopeQuery<'_>) {
        let mut union: BTreeSet<String> = targets.iter().cloned().collect();
        let wanted = union.len();
        for pending in core::mem::take(&mut self.ahead) {
            if let Ok(scope) = self.resolve(&pending, query.startup, query.workspace, query.runner)
            {
                union.extend(scope.targets);
            }
        }
        if union.len() > wanted {
            let union: Vec<String> = union.into_iter().collect();
            drop(self.marks(&union, query));
        }
    }

    pub(crate) fn resolve(
        &mut self,
        targets: &[String],
        startup: &[String],
        workspace: &Path,
        runner: &dyn QueryRunner,
    ) -> Result<ResolvedScope, ResolveError> {
        let key = (targets.to_vec(), startup.to_vec());
        if let Some(known) = self.resolved.get(&key) {
            return Ok(known.clone());
        }
        let found = resolve(targets, workspace, runner, startup)?;
        drop(self.resolved.insert(key, found.clone()));
        Ok(found)
    }
}

#[derive(Debug)]
struct SharedBuild {
    bazel_options: Vec<String>,
    bep: PathBuf,
    code: i32,
    events: Option<Rc<dx_bep::OutputEvents>>,
    failing: Option<BTreeSet<Failing>>,
    failures: Option<Rc<dx_bep::BuildFailures>>,
    members: Vec<Member>,
    unread: usize,
}

#[derive(Debug)]
struct Member {
    aspects: BTreeSet<String>,
    command: Command,
    resolved: ResolvedScope,
}

type Failing = (Option<String>, Option<String>);

pub(crate) struct SharedRead {
    pub actions: Option<ActionCounts>,
    pub bep: PathBuf,
    pub code: i32,
    pub events: Option<Rc<dx_bep::OutputEvents>>,
    pub failures: Option<Rc<dx_bep::BuildFailures>>,
    pub foreign: Foreign,
}

impl SharedChecks {
    fn discard(&mut self) {
        if let Some(build) = self.build.take() {
            dx_atomic_fs::discard_file(&build.bep);
        }
    }

    pub(crate) fn forget(&mut self, command: Command) {
        self.pending.retain(|pending| pending.command != command);
    }

    pub(crate) fn finish_read(&mut self) {
        if let Some(build) = &mut self.build {
            build.unread = build.unread.saturating_sub(1);
            if build.unread == 0 {
                self.discard();
            }
        }
    }

    pub(crate) const fn mark_notified(&mut self) {
        self.notified = true;
    }

    pub(crate) const fn memo_mut(&mut self) -> &mut ScopeMemo {
        &mut self.memo
    }

    #[inline]
    #[must_use]
    pub fn new(request: &UmbrellaRequest) -> Self {
        let pending: Vec<QualityRequest> = QUALITY_COMMANDS
            .into_iter()
            .filter_map(|phase| request.phase_quality_request(phase, Vec::new()).ok())
            .collect();
        Self {
            build: None,
            memo: ScopeMemo {
                ahead: pending
                    .iter()
                    .map(|pending| pending.targets.clone())
                    .collect(),
                ..ScopeMemo::default()
            },
            notified: false,
            pending,
            timing: None,
        }
    }

    #[inline]
    pub const fn take_timing(&mut self) -> Option<BuildTiming> {
        self.timing.take()
    }

    pub(crate) const fn notified(&self) -> bool {
        self.notified
    }

    pub(crate) fn read(
        &mut self,
        raw: &QualityRequest,
        request: &QualityRequest,
        resolved: &ResolvedScope,
        env: &mut Env<'_>,
        kind: &mut PhaseKind,
    ) -> Result<Option<SharedRead>, i32> {
        self.forget(raw.command);
        let mut actions = None;
        let joins = self
            .build
            .as_ref()
            .is_some_and(|build| build.serves(request, resolved));
        if !joins {
            let started = Instant::now();
            self.discard();
            let memo = &mut self.memo;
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
                                env.workspace,
                                env.query_runner,
                            )
                            .ok()?;
                        shares_build(&scope, resolved).then_some((pending.command, scope))
                    }),
            );
            let prior = env.actions.take_phase();
            let ran = SharedBuild::run(&members, request, env, kind, memo);
            let ran_actions = env.actions.take_phase();
            env.actions.restore_phase(prior);
            match ran? {
                Some((build, readout)) => {
                    let totals = readout.totals.unwrap_or_default();
                    self.timing = Some(BuildTiming {
                        actions: ran_actions,
                        critical_path_ms: totals.critical_path_ms,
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
                    self.build = Some(build);
                    actions = readout.counts;
                }
                None => return Ok(None),
            }
        }
        Ok(self.build.as_ref().map(|build| SharedRead {
            bep: build.bep.clone(),
            events: build.events.clone(),
            failures: build.failures.clone(),
            foreign: build.foreign(request.command),
            code: build.phase_code(request.command),
            actions,
        }))
    }
}

impl Drop for SharedChecks {
    #[inline]
    fn drop(&mut self) {
        self.discard();
    }
}

impl SharedBuild {
    fn foreign(&self, command: Command) -> Foreign {
        let (own, others): (Vec<&Member>, Vec<&Member>) = self
            .members
            .iter()
            .partition(|member| member.command == command);
        let own_aspects: BTreeSet<&String> = own
            .iter()
            .flat_map(|member| member.aspects.iter())
            .collect();
        let own_labels: BTreeSet<String> = own
            .iter()
            .flat_map(|member| target_keys(&member.resolved).unwrap_or_default())
            .collect();
        Foreign {
            aspects: others
                .iter()
                .flat_map(|member| member.aspects.iter())
                .filter(|aspect| !own_aspects.contains(aspect))
                .cloned()
                .collect(),
            labels: others
                .iter()
                .flat_map(|member| target_keys(&member.resolved).unwrap_or_default())
                .filter(|label| !own_labels.contains(label))
                .collect(),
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
        members: &[(Command, ResolvedScope)],
        request: &QualityRequest,
        env: &mut Env<'_>,
        kind: &mut PhaseKind,
        memo: &mut ScopeMemo,
    ) -> Result<Option<(Self, BuildReadout)>, i32> {
        let commands: Vec<Command> = members.iter().map(|(command, _)| *command).collect();
        let Some(scope) = union_scope(members) else {
            return Ok(None);
        };
        let extensions = match memo.marks(&scope.targets, &ScopeQuery::of(request, env)) {
            Ok(extensions) => extensions,
            Err(error) => {
                return Err(resolve_failed(
                    request.common.output,
                    env.out,
                    env.err,
                    &error,
                ));
            }
        };
        let inert_free = match exclude_inert(
            scope,
            env.workspace,
            env.query_runner,
            &request.bazel_startup_options,
        ) {
            Ok(inert_free) => inert_free,
            Err(error) => {
                return Err(resolve_failed(
                    request.common.output,
                    env.out,
                    env.err,
                    &error,
                ));
            }
        };
        let consumer = Some(Consumer {
            extensions: &extensions,
        });
        let bep = env
            .temp_dir
            .join(format!("dx-bep-{}-{}-shared.bin", env.pid, env.nonce));
        let Some(bep_text) = bep.to_str() else {
            return Ok(None);
        };
        let Ok(plan) = plan_shared_build(
            &commands,
            &inert_free,
            &request.bazel_options,
            bep_text,
            &request.bazel_startup_options,
            Selection {
                consumer,
                unsafe_fixes: request.unsafe_fixes,
                online: request.online,
            },
        ) else {
            return Ok(None);
        };
        let (code, readout) = run_build(request, env, kind, &plan.argv, &bep)?;
        let events = read_output_events(&bep).ok().map(Rc::new);
        let failing = failing_targets(events.as_deref(), code, env);
        let failures = (code != 0i32)
            .then(|| read_build_failures(&bep))
            .flatten()
            .map(Rc::new);
        let resolved_members = members
            .iter()
            .map(|(command, resolved)| Member {
                command: *command,
                aspects: bundles(&[*command], consumer)
                    .aspects
                    .into_iter()
                    .filter_map(bundle_event_key)
                    .collect(),
                resolved: resolved.clone(),
            })
            .collect();
        let build = Self {
            bep,
            events,
            members: resolved_members,
            bazel_options: request.bazel_options.clone(),
            code,
            failing,
            failures,
            unread: commands.len(),
        };
        Ok(Some((build, readout)))
    }

    fn serves(&self, request: &QualityRequest, resolved: &ResolvedScope) -> bool {
        self.members
            .iter()
            .any(|member| member.command == request.command && member.resolved == *resolved)
            && self.bazel_options == request.bazel_options
    }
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
    env: &Env<'_>,
) -> Option<BTreeSet<Failing>> {
    if code == 0i32 {
        return Some(BTreeSet::new());
    }
    if server_died(code) || code == BAZEL_INTERRUPTED {
        return None;
    }
    let account = own_account(events?, OUTPUT_GROUP, env.workspace, &Foreign::default()).ok()?;
    if account.problem.is_some() || !account.ended {
        return None;
    }
    let key = |label: Option<&String>, aspect: Option<&String>| {
        (
            label.cloned(),
            aspect.map(|aspect| aspect_key(aspect).to_owned()),
        )
    };
    let missing =
        |gap: &&dx_bep::EventGap| !gap.is_skipped() && gap.aborted.as_deref() != Some("NO_BUILD");
    let failing: BTreeSet<Failing> = account
        .targets
        .iter()
        .filter(|target| !target.success)
        .map(|target| key(Some(&target.label), target.aspect.as_ref()))
        .chain(
            account
                .gaps
                .iter()
                .filter(missing)
                .map(|gap| key(gap.label.as_ref(), gap.aspect.as_ref())),
        )
        .collect();
    (!failing.is_empty()).then_some(failing)
}
