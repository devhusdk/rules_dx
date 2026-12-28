mod child_exits;
mod command;
mod export;
mod moved_locks;
mod pull_request;
mod report;
#[cfg(test)]
mod tests;

pub(super) use command::program;

use crate::chosen::choose_beside_builtins;
use crate::dep_edit::configured_kind;
use crate::github::Forge;
use crate::github::GitHub;
use crate::github::OpenPr;
use crate::patch_drop;
use crate::patch_drop::PatchDrops;
use crate::update_outdated::Builtins;
use crate::update_outdated::Collected;
use crate::update_outdated::builtin_registry;
use crate::update_outdated::collect;
use crate::update_outdated::emit_unknown;
use crate::update_outdated::registry_fetch;
use crate::update_outdated::registry_for;
use crate::update_outdated::split_builtin;
use alloc::collections::BTreeMap;
use child_exits::ChildExits;
use chrono::Datelike as _;
use command::tail;
use core::cell::Cell;
use core::cell::RefCell;
use core::mem;
use core::time::Duration;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::dependency_sets::ResolvedSet;
use dx_adopt::dependency_sets::Selection;
use dx_audit::advisory;
use dx_audit::advisory_live;
use dx_audit::vuln;
use dx_audit::vuln::Advisory;
use dx_error::code::ErrorCode;
use dx_error::{DxError, EXIT_INFRA, ErrorKind};
use dx_exec_core::audit_policy;
use dx_exec_core::common::Dispatch;
use dx_exec_core::common::Env;
use dx_exec_core::common::emit_built;
use dx_exec_core::common::report_dx_error;
use dx_exec_core::common::{Failure, report_failure};
use dx_output::OutputMode;
use dx_output::command_started;
use dx_plan::args;
use dx_plan::args::Invocation;
use dx_process_core::capture;
use dx_update::discover::Candidate;
use dx_update::discover::Fetch;
use dx_update::discover::Findings;
use dx_update::discover::Registry;
use dx_update::patch_fix;
use dx_update::policy::Level;
use dx_update::policy::Policy;
use dx_update::policy::filter;
use dx_update::pr::Item;
use dx_update::pr::Scope;
use dx_update::pr::pick_tags;
use dx_update::pr::plan;
use pull_request::publish;
use report::emit_skip;
use report::report_end;
use report::report_outcome;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;

pub(super) const BOT_NAME: &str = "github-actions[bot]";
pub(super) const BOT_EMAIL: &str = "41898282+github-actions[bot]@users.noreply.github.com";

const DEFAULT_MIN_AGE: u32 = 7;

const DEFAULT_MAX_PRS: usize = 5;

const NETWORK_TIMEOUT: Duration = Duration::from_secs(600);
pub(super) const WORKFLOW_SKIP: &str = "skipped: token cannot push workflow files";

pub(super) const ACTIONS_PR_REFUSAL: &str = "not permitted to create or approve pull requests";

const AUTO_MERGE_HINT: &str = "turn on Allow auto-merge or pass --automerge=none";

pub(crate) struct Tools {
    pub forge: Box<dyn Forge>,
    pub git: PathBuf,
}

impl Tools {
    pub(super) fn system(root: &Path) -> Self {
        let git = capture::git_program().to_path_buf();
        Self {
            forge: Box::new(GitHub::from_env(root, &git)),
            git,
        }
    }
}

struct Rules<'run> {
    automerge: Option<Level>,
    day: usize,
    export: Option<PathBuf>,
    fetch: &'run dyn Fetch,
    fixes_advisory: &'run dyn Fn(&Candidate) -> bool,
    max_prs: usize,
    patches: PatchDrops,
    report: &'run dyn Fn(&Outcome),
    sets: Vec<ResolvedSet>,
}

type Step<'input> = dyn FnMut(&[String]) -> Result<(), DxError> + 'input;

struct Outcome {
    branch: String,
    result: Result<String, DxError>,
}

struct Advisories<'input> {
    ecosystems: &'input BTreeMap<String, Ecosystem>,
    found: Findings,
    loaded: BTreeMap<&'static str, Vec<Advisory>>,
    source: Option<String>,
    workspace: &'input Path,
}

impl Advisories<'_> {
    fn fixed(&mut self, candidate: &Candidate) -> bool {
        let Some(family) = self
            .ecosystems
            .get(&candidate.set)
            .and_then(|ecosystem| ecosystem.advisory_family())
        else {
            return false;
        };
        let advisories = self.loaded.entry(family).or_insert_with(|| {
            advisory_live::load_advisories(
                self.workspace,
                family,
                &candidate.set,
                false,
                self.source.as_deref(),
            )
            .unwrap_or_else(|error| {
                self.found
                    .fail(&candidate.set, &candidate.package, &DxError::from(&error));
                Vec::new()
            })
        });
        vuln::fixes_advisory(
            advisories,
            &candidate.package,
            &candidate.current,
            &candidate.latest,
        )
    }
}

struct Target<'input> {
    base: &'input str,
    existing: Option<&'input OpenPr>,
    locks: &'input [String],
    rules: &'input Rules<'input>,
    sha: &'input str,
}

pub(crate) fn execute_update_pr(
    invocation: &Invocation,
    env: Env<'_>,
    dispatch: Dispatch<'_>,
) -> i32 {
    let fetch = registry_fetch(env.workspace, &invocation.bazel_head());
    let tools = Tools::system(env.workspace);
    run(invocation, env, &fetch, &tools, dispatch)
}

fn run(
    invocation: &Invocation,
    env: Env<'_>,
    fetch: &(dyn Fetch + Sync),
    tools: &Tools,
    dispatch: Dispatch<'_>,
) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        tree,
        pid,
        nonce,
        out,
        err,
        ci,
        audit_today,
        actions,
        proc_root,
        edit_commit_json,
    } = env;
    let export = match invocation
        .export
        .as_deref()
        .map(|dir| export::directory(workspace, dir))
        .transpose()
    {
        Ok(export) => export,
        Err(problem) => {
            return report_failure(
                invocation.output,
                out,
                err,
                &Failure::invalid_arguments(&problem),
            );
        }
    };
    let (mut builtins, selectors) = split_builtin(&invocation.targets);
    if invocation.targets.is_empty() {
        builtins.leave_modules();
    }
    let chosen = match choose_beside_builtins(invocation, tree, query_runner, &selectors) {
        Ok(chosen) => chosen,
        Err(failure) => return report_failure(invocation.output, out, err, &failure),
    };
    let json = invocation.output == OutputMode::Json;
    if json && let Err(exit) = emit_built(out, command_started("update", "default")) {
        return exit;
    }
    if let Err(exit) = chosen.emit_gaps(invocation.output, out) {
        return exit;
    }
    let resolved = &chosen.targets;
    let Collected {
        mut found,
        registries,
        ecosystems,
        unsupported: _unsupported,
    } = collect(
        workspace,
        &invocation.bazel_startup_options,
        resolved,
        &builtins,
        false,
        fetch,
    );
    let min_age = invocation.min_age.unwrap_or(DEFAULT_MIN_AGE);
    let cutoff = cutoff_date(min_age, audit_today);
    let policy = Policy {
        allow_major: invocation.allow_major,
        cutoff,
    };
    let bcr: Vec<&Candidate> = found
        .candidates
        .iter()
        .filter(|candidate| registry_for(&registries, candidate) == Some(Registry::Bcr))
        .collect();
    let (patches, checked) = patch_drop::find(
        runner,
        &invocation.bazel_startup_options,
        workspace,
        temp_dir,
        &bcr,
    );
    if let Err(error) = checked {
        found.fail(patch_fix::UPSTREAM_TARGET, "", &error);
    }
    let today = audit_policy::today_utc(audit_today);
    let day = day_number(&today);
    let advisories = RefCell::new(Advisories {
        workspace,
        source: advisory::source_base(),
        ecosystems: &ecosystems,
        loaded: BTreeMap::new(),
        found: Findings::default(),
    });
    let fixes_advisory = |candidate: &Candidate| advisories.borrow_mut().fixed(candidate);
    let (kept, skipped) = filter(&found.candidates, &policy, &mut |candidate| {
        patches.urgent(candidate) || fixes_advisory(candidate)
    });
    found.merge(mem::take(&mut advisories.borrow_mut().found));
    if let Err(exit) = emit_unknown(out, &found.unknown, json) {
        return exit;
    }
    for skip in &skipped {
        if let Err(exit) = emit_skip(out, json, &skip.candidate, &skip.reason) {
            return exit;
        }
    }
    let items = match build_items(&kept, (&registries, &ecosystems), tools, json, out) {
        Ok(items) => items,
        Err(exit) => return exit,
    };
    let console = RefCell::new((out, err));
    let written = Cell::new(Ok(()));
    let report = |outcome: &Outcome| {
        let (ref mut out_now, ref mut err_now) = *console.borrow_mut();
        let result = report_outcome(*out_now, *err_now, outcome, json);
        written.set(written.get().and(result));
    };
    let rules = Rules {
        automerge: Level::limit(invocation.automerge.as_deref().unwrap_or("patch")),
        day,
        export,
        fetch,
        fixes_advisory: &fixes_advisory,
        max_prs: invocation.max_prs.map_or(DEFAULT_MAX_PRS, usize::from),
        patches,
        report: &report,
        sets: resolved.iter().map(|target| target.set.clone()).collect(),
    };
    let plans = plan(&items, &package_set_names(resolved, &builtins));
    let locks = lock_paths(resolved);
    let full_sets = full_set_names(resolved, &builtins);
    let scope = scope_of(full_sets, &found);
    let mut step = |words: &[String]| -> Result<(), DxError> {
        let inner = args::parse(words).map_err(|error| DxError::failure(format!("{error:?}")))?;
        let mut step_out = Vec::new();
        let mut step_err = Vec::new();
        let children = ChildExits::new(runner);
        let code = dispatch(
            &inner,
            Env {
                workspace,
                runner: &children,
                query_runner,
                temp_dir,
                tree,
                pid,
                nonce,
                out: &mut step_out,
                err: &mut step_err,
                ci,
                audit_today,
                actions,
                proc_root,
                edit_commit_json,
            },
        );
        if code == 0i32 {
            return Ok(());
        }
        let kind = if code == EXIT_INFRA && !children.program_returned_infra_code() {
            ErrorKind::Infra
        } else {
            ErrorKind::Failure
        };
        let mut text = String::from_utf8_lossy(&step_err).into_owned();
        text.push_str(&String::from_utf8_lossy(&step_out));
        Err(DxError::new(
            kind,
            format!("dx {} exited {code}: {}", words.join(" "), tail(&text)),
        ))
    };
    let published = publish(workspace, tools, &plans, &scope, &rules, &locks, &mut step);
    let (end_out, end_err) = console.into_inner();
    if let Err(exit) = written.get() {
        return exit;
    }
    let outcomes = match published {
        Ok(outcomes) => outcomes,
        Err(reason) => {
            return report_dx_error(
                invocation.output,
                end_out,
                end_err,
                ErrorCode::UpdatePrFailed,
                &reason,
            );
        }
    };
    found.merge(mem::take(&mut advisories.borrow_mut().found));
    report_end(end_out, end_err, &outcomes, &found, json)
}

fn day_number(today: &str) -> usize {
    chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d")
        .ok()
        .and_then(|date| usize::try_from(date.num_days_from_ce()).ok())
        .unwrap_or_default()
}

fn scope_of(full_sets: Vec<String>, found: &Findings) -> Scope {
    let pending = found
        .errors
        .iter()
        .map(|error| error.set.as_str())
        .chain(found.candidates.iter().map(|ch| ch.set.as_str()));
    Scope::new(full_sets).without(pending)
}

fn lock_paths(resolved: &[dependency_sets::ResolvedTarget]) -> Vec<String> {
    resolved
        .iter()
        .flat_map(|target| target.set.locks.iter().cloned())
        .collect()
}

fn package_set_names(
    resolved: &[dependency_sets::ResolvedTarget],
    builtins: &Builtins,
) -> Vec<String> {
    resolved
        .iter()
        .filter(|target| matches!(target.request, Selection::Packages(_)))
        .map(|target| target.set.name.clone())
        .chain(builtins.package_sets())
        .collect()
}

fn full_set_names(
    resolved: &[dependency_sets::ResolvedTarget],
    builtins: &Builtins,
) -> Vec<String> {
    resolved
        .iter()
        .filter(|target| matches!(target.request, Selection::Full))
        .map(|target| target.set.name.clone())
        .chain(builtins.full_sets())
        .collect()
}

fn cutoff_date(min_age: u32, audit_today: Option<&str>) -> Option<String> {
    (min_age > 0)
        .then(|| {
            let today = audit_policy::today_utc(audit_today);
            let date = chrono::NaiveDate::parse_from_str(&today, "%Y-%m-%d").ok()?;
            let back = date.checked_sub_days(chrono::Days::new(u64::from(min_age)))?;
            Some(back.format("%Y-%m-%d").to_string())
        })
        .flatten()
}

fn build_items(
    kept: &[Candidate],
    (registries, ecosystems): (&BTreeMap<String, Registry>, &BTreeMap<String, Ecosystem>),
    tools: &Tools,
    json: bool,
    out: &mut dyn Write,
) -> Result<Vec<Item>, i32> {
    let mut items: Vec<Item> = Vec::new();
    let mut listings: BTreeMap<String, String> = BTreeMap::new();
    for candidate in kept {
        let by_hand = builtin_registry(candidate).is_none()
            && ecosystems
                .get(&candidate.set)
                .is_some_and(|&ecosystem| configured_kind(ecosystem, true).is_none());
        if by_hand {
            emit_skip(out, json, candidate, &"dx cannot edit this set")?;
            continue;
        }
        let Some(registry) = registry_for(registries, candidate) else {
            emit_skip(out, json, candidate, &"no registry")?;
            continue;
        };
        let mut candidate_owned = candidate.clone();
        let untagged = if let (Some(repo), None) =
            (candidate_owned.repo.as_ref(), candidate_owned.tags.as_ref())
        {
            let listing = listings
                .entry(repo.clone())
                .or_insert_with(|| tools.forge.tag_listing(repo).unwrap_or_default());
            candidate_owned.tags = pick_tags(
                listing,
                &candidate_owned.package,
                &candidate_owned.current,
                &candidate_owned.latest,
            );
            candidate_owned.tags.is_none()
        } else {
            false
        };
        items.push(Item {
            candidate: candidate_owned,
            registry,
            untagged,
        });
    }
    Ok(items)
}
