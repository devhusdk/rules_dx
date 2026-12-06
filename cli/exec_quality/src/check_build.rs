#[cfg(test)]
#[path = "check_build_tests.rs"]
mod tests;
use crate::run_build;
use alloc::collections::BTreeSet;
use dx_bep::{Foreign, aspect_key, target_key};
use dx_exec_core::common::{
    BAZEL_INTERRUPTED, Env, PhaseKind, own_account, read_output_events, resolve_failed, server_died,
};
use dx_output::ActionCounts;
use dx_plan::args::{Command, QualityRequest, UmbrellaRequest};
use dx_plan::plan::{
    Consumer, OUTPUT_GROUP, Selection, bundle_event_key, bundles, plan_shared_build,
};
use dx_plan::resolve::{ResolvedScope, resolve};
use std::path::PathBuf;

use std::rc::Rc;

/// The `SharedChecks` struct.
pub struct SharedChecks {
    build: Option<SharedBuild>,
    notified: bool,
    pending: Vec<QualityRequest>,
}

struct SharedBuild {
    bazel_options: Vec<String>,
    bep: PathBuf,
    code: i32,
    events: Option<Rc<dx_bep::OutputEvents>>,
    failing: Option<BTreeSet<Failing>>,
    members: Vec<Member>,
    unread: usize,
}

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
    pub foreign: Foreign,
}

impl SharedChecks {
    fn discard(&mut self) {
        if let Some(build) = self.build.take() {
            dx_atomic_fs::discard_file(&build.bep);
        }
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

    /// The `new` function.
    #[inline]
    #[must_use]
    pub fn new(request: &UmbrellaRequest) -> Self {
        let pending = [Command::Format, Command::Lint, Command::Typecheck]
            .into_iter()
            .filter(|phase| !request.selects_nothing(*phase))
            .filter_map(|phase| request.phase_quality_request(phase, Vec::new()).ok())
            .collect();
        Self {
            build: None,
            notified: false,
            pending,
        }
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
        self.pending
            .retain(|pending| pending.command != raw.command);
        let mut actions = None;
        let joins = self
            .build
            .as_ref()
            .is_some_and(|build| build.serves(request, resolved));
        if !joins {
            self.discard();
            let mut members = vec![(raw.command, resolved.clone())];
            members.extend(
                self.pending
                    .iter()
                    .filter(|pending| same_build(pending, raw))
                    .filter_map(|pending| {
                        let scope = member_scope(pending, request, env)?;
                        shares_build(&scope, resolved).then_some((pending.command, scope))
                    }),
            );
            match SharedBuild::run(&members, request, env, kind)? {
                Some((build, counts)) => {
                    self.build = Some(build);
                    actions = counts;
                }
                None => return Ok(None),
            }
        }
        Ok(self.build.as_ref().map(|build| SharedRead {
            bep: build.bep.clone(),
            events: build.events.clone(),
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
    ) -> Result<Option<(Self, Option<ActionCounts>)>, i32> {
        let commands: Vec<Command> = members.iter().map(|(command, _)| *command).collect();
        let Some(scope) = union_scope(members) else {
            return Ok(None);
        };
        let extensions = match crate::quality_marks(&scope.targets, request, env) {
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
        let consumer = Some(Consumer {
            extensions: &extensions,
        });
        let bep = env
            .temp_dir
            .join(format!("dx-bep-{}-{}-shared.json", env.pid, env.nonce));
        let Some(bep_text) = bep.to_str() else {
            return Ok(None);
        };
        let Ok(plan) = plan_shared_build(
            &commands,
            &scope,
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
        let mut actions = None;
        let code = run_build(request, env, kind, &plan.argv, &bep, &mut actions)?;
        let events = read_output_events(&bep).ok().map(Rc::new);
        let failing = failing_targets(events.as_deref(), code, env);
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
            unread: commands.len(),
        };
        Ok(Some((build, actions)))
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

fn member_scope(
    pending: &QualityRequest,
    request: &QualityRequest,
    env: &Env<'_>,
) -> Option<ResolvedScope> {
    let startup = &request.bazel_startup_options;
    resolve(&pending.targets, env.workspace, env.query_runner, startup).ok()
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
