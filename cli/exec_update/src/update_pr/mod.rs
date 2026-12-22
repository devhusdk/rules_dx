mod command;
mod export;
mod pull_request;
mod report;
#[cfg(test)]
mod tests;

pub(super) use command::program;

use crate::github::Forge;
use crate::github::GitHub;
use crate::github::OpenPr;
use crate::patch_drop;
use crate::patch_drop::PatchDrops;
use crate::update_outdated::Builtins;
use crate::update_outdated::Collected;
use crate::update_outdated::collect;
use crate::update_outdated::registry_fetch;
use crate::update_outdated::registry_for;
use crate::update_outdated::split_builtin;
use alloc::collections::BTreeMap;
use command::tail;
use core::time::Duration;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::dependency_sets::Selection;
use dx_audit::advisory;
use dx_audit::advisory_live;
use dx_audit::vuln;
use dx_audit::vuln::Advisory;
use dx_error::DxError;
use dx_error::code::ErrorCode;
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
use dx_update::discover::LookupError;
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
use report::report_outcomes;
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
    export: Option<PathBuf>,
    fetch: &'run dyn Fetch,
    max_prs: usize,
    patches: PatchDrops,
}

type Step<'input> = dyn FnMut(&[String]) -> Result<(), DxError> + 'input;

struct Outcome {
    branch: String,
    result: Result<String, DxError>,
}

struct Advisories<'input> {
    ecosystems: &'input BTreeMap<String, Ecosystem>,
    errors: Vec<LookupError>,
    loaded: BTreeMap<&'static str, Vec<Advisory>>,
    today: String,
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
            let base = advisory::source_base();
            advisory_live::load_advisories(
                self.workspace,
                family,
                &candidate.set,
                &self.today,
                false,
                base.as_deref(),
            )
            .unwrap_or_else(|error| {
                self.errors.push(LookupError {
                    set: candidate.set.clone(),
                    package: candidate.package.clone(),
                    reason: error.to_string(),
                });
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
    let only_builtins = !invocation.targets.is_empty() && selectors.is_empty();
    let resolved = match load_resolved(workspace, &selectors, only_builtins) {
        Ok(resolved) => resolved,
        Err(failure) => return report_failure(invocation.output, out, err, &failure),
    };
    let json = invocation.output == OutputMode::Json;
    if json && let Err(exit) = emit_built(out, command_started("update", "default")) {
        return exit;
    }
    let Collected {
        mut found,
        registries,
        ecosystems,
        unsupported: _unsupported,
    } = collect(
        workspace,
        &invocation.bazel_startup_options,
        &resolved,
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
        found.errors.push(LookupError {
            set: patch_fix::UPSTREAM_TARGET.to_owned(),
            package: String::new(),
            reason: error.to_string(),
        });
    }
    let mut advisories = Advisories {
        workspace,
        today: audit_policy::today_utc(audit_today),
        ecosystems: &ecosystems,
        loaded: BTreeMap::new(),
        errors: Vec::new(),
    };
    let (kept, skipped) = filter(&found.candidates, &policy, &mut |candidate| {
        patches.urgent(candidate) || advisories.fixed(candidate)
    });
    found.errors.append(&mut advisories.errors);
    for skip in &skipped {
        if let Err(exit) = emit_skip(out, json, &skip.candidate, &skip.reason) {
            return exit;
        }
    }
    let rules = Rules {
        automerge: Level::limit(invocation.automerge.as_deref().unwrap_or("patch")),
        export,
        fetch,
        max_prs: invocation.max_prs.map_or(DEFAULT_MAX_PRS, usize::from),
        patches,
    };
    let items = match build_items(&kept, &registries, tools, json, out) {
        Ok(items) => items,
        Err(exit) => return exit,
    };
    let plans = plan(&items, &package_set_names(&resolved, &builtins));
    let locks = lock_paths(&resolved);
    let full_sets = full_set_names(&resolved, &builtins);
    let scope = scope_of(full_sets, &found);
    let mut step = |words: &[String]| -> Result<(), DxError> {
        let inner = args::parse(words).map_err(|error| DxError::failure(format!("{error:?}")))?;
        let mut step_out = Vec::new();
        let mut step_err = Vec::new();
        let code = dispatch(
            &inner,
            Env {
                workspace,
                runner,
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
        Err(step_failure(words, code, &step_err, &step_out))
    };
    let outcomes = match publish(workspace, tools, &plans, &scope, &rules, &locks, &mut step) {
        Ok(outcomes) => outcomes,
        Err(reason) => {
            return report_dx_error(
                invocation.output,
                out,
                err,
                ErrorCode::UpdatePrFailed,
                &reason,
            );
        }
    };
    report_outcomes(out, err, &outcomes, &found.errors, json)
}

fn step_failure(words: &[String], code: i32, step_err: &[u8], step_out: &[u8]) -> DxError {
    let mut text = String::from_utf8_lossy(step_err).into_owned();
    text.push_str(&String::from_utf8_lossy(step_out));
    DxError::failure(format!(
        "dx {} exited {code}: {}",
        words.join(" "),
        tail(&text)
    ))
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

fn load_resolved(
    workspace: &Path,
    selectors: &[String],
    only_builtins: bool,
) -> Result<Vec<dependency_sets::ResolvedTarget>, Failure> {
    if only_builtins {
        return Ok(Vec::new());
    }
    match dependency_sets::load(workspace) {
        Ok(Some(registry)) => dependency_sets::resolve(&registry, selectors)
            .map_err(|error| Failure::dependency_sets(&error)),
        Ok(None) if selectors.is_empty() => Ok(Vec::new()),
        Ok(None) => Err(Failure::invalid_arguments(&super::update::no_sets_message(
            workspace,
        ))),
        Err(error) => Err(Failure::dependency_sets(&error)),
    }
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
    registries: &BTreeMap<String, Registry>,
    tools: &Tools,
    json: bool,
    out: &mut dyn Write,
) -> Result<Vec<Item>, i32> {
    let mut items: Vec<Item> = Vec::new();
    let mut listings: BTreeMap<String, String> = BTreeMap::new();
    for candidate in kept {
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
