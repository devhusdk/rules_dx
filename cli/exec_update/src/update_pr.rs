use super::github::{Forge, GitHub, OpenPr};
use super::patch_drop::{self, PatchDrops};
use super::update_outdated::{
    Builtins, Collected, collect, registry_fetch, registry_for, split_builtin,
};
use alloc::collections::BTreeMap;
use core::fmt::Display;
use core::time::Duration;
use dx_adopt::dependency_sets::{self, Ecosystem, Selection};
use dx_audit::advisory;
use dx_audit::vuln;
use dx_audit::vuln::Advisory;
use dx_error::DxError;
use dx_exec_core::audit_policy;
use dx_exec_core::common::{
    Dispatch, Env, check_stdout_write, emit_built, pre_exec, report_dx_error,
};
use dx_output::{
    FinishedCounts, NoticeEvent, OutputMode, command_finished, command_started, error_event,
    notice_event,
};
use dx_plan::args;
use dx_plan::args::Invocation;
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use dx_process_core::capture::RunOptions;
use dx_update::discover::containers;
use dx_update::discover::github;
use dx_update::discover::{Candidate, Fetch, Findings, LookupError, Registry};
use dx_update::patch_fix;
use dx_update::pins;
use dx_update::policy::{Level, Policy, automerge, filter};
use dx_update::pr::{GroupPlan, Item, Scope, body, leave_out, lock_numstat, pick_tags, plan};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const CODE_UPDATE_PR: &str = "update_pr";
pub(crate) const CODE_UPDATE_PR_FAILED: &str = "update_pr_failed";
pub(crate) const CODE_UPDATE_PR_SKIPPED: &str = "update_pr_skipped";
pub(crate) const CODE_UPDATE_PR_LOOKUP: &str = "update_pr_lookup_failed";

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

struct Rules {
    automerge: Option<Level>,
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
            dx_exec_audit::load_advisories(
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
    existing: Option<u64>,
    locks: &'input [String],
    rules: &'input Rules,
    sha: &'input str,
}

pub(crate) fn execute_update_pr(
    invocation: &Invocation,
    env: Env<'_>,
    dispatch: Dispatch<'_>,
) -> i32 {
    let fetch = registry_fetch();
    let tools = Tools::system(env.workspace);
    run(invocation, env, fetch.as_ref(), &tools, dispatch)
}

fn run(
    invocation: &Invocation,
    env: Env<'_>,
    fetch: &dyn Fetch,
    tools: &Tools,
    dispatch: Dispatch<'_>,
) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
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
    let (builtins, selectors) = split_builtin(&invocation.targets);
    let only_builtins = !invocation.targets.is_empty() && selectors.is_empty();
    let resolved = match load_resolved(workspace, &selectors, only_builtins) {
        Ok(resolved) => resolved,
        Err(message) => return pre_exec(invocation.output, out, err, &message),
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
    } = collect(workspace, &resolved, &builtins, false, fetch);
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
    let (patches, checked) = patch_drop::find(runner, workspace, temp_dir, &bcr);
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
        max_prs: invocation.max_prs.map_or(DEFAULT_MAX_PRS, usize::from),
        patches,
    };
    let items = match build_items(&kept, &registries, tools, json, out) {
        Ok(items) => items,
        Err(exit) => return exit,
    };
    let plans = plan(&items, &package_set_names(&resolved));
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
            return report_dx_error(invocation.output, out, err, CODE_UPDATE_PR_FAILED, &reason);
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

fn package_set_names(resolved: &[dependency_sets::ResolvedTarget]) -> Vec<String> {
    resolved
        .iter()
        .filter(|target| matches!(target.request, Selection::Packages(_)))
        .map(|target| target.set.name.clone())
        .collect()
}

fn full_set_names(
    resolved: &[dependency_sets::ResolvedTarget],
    builtins: &Builtins,
) -> Vec<String> {
    let mut full_sets: Vec<String> = resolved
        .iter()
        .filter(|target| matches!(target.request, Selection::Full))
        .map(|target| target.set.name.clone())
        .collect();
    if builtins.selects_all_actions() {
        full_sets.push(github::ACTIONS_SET.to_owned());
    }
    if builtins.selects_all_containers() {
        full_sets.push(containers::SET.to_owned());
    }
    if builtins.selects_all_pins() {
        full_sets.push(pins::SET.to_owned());
    }
    full_sets
}

fn report_outcomes(
    out: &mut dyn Write,
    err: &mut dyn Write,
    outcomes: &[Outcome],
    errors: &[LookupError],
    json: bool,
) -> i32 {
    let failed = outcomes.iter().any(|outcome| outcome.result.is_err());
    let exit = i32::from(failed || !errors.is_empty());
    for error in errors {
        dx_output::write_stderr(
            err,
            format_args!(
                "dx: {CODE_UPDATE_PR_LOOKUP}: {}:{} ({})\n",
                error.set, error.package, error.reason
            ),
        );
    }
    if let Err(code) = emit(out, outcomes, json, exit) {
        return code;
    }
    exit
}

fn load_resolved(
    workspace: &Path,
    selectors: &[String],
    only_builtins: bool,
) -> Result<Vec<dependency_sets::ResolvedTarget>, String> {
    if only_builtins {
        return Ok(Vec::new());
    }
    match dependency_sets::load(workspace) {
        Ok(Some(registry)) => {
            dependency_sets::resolve(&registry, selectors).map_err(|error| error.to_string())
        }
        Ok(None) if selectors.is_empty() => Ok(Vec::new()),
        Ok(None) => Err(super::update::no_sets_message(workspace)),
        Err(error) => Err(error.to_string()),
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

fn emit_skip(
    out: &mut dyn Write,
    json: bool,
    ch: &Candidate,
    reason: &dyn Display,
) -> Result<(), i32> {
    let line = format!(
        "skipped {}:{} {} -> {}: {}",
        ch.set, ch.package, ch.current, ch.latest, reason
    );
    if json {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![format!("{}:{}", ch.set, ch.package)]),
                ..NoticeEvent::info(CODE_UPDATE_PR_SKIPPED, line)
            }),
        )
    } else {
        check_stdout_write(writeln!(out, "{line}"))
    }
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

pub(super) fn tail(text: &str) -> String {
    let text_trimmed = text.trim();
    let start = text_trimmed.len().saturating_sub(300);
    (start..=text_trimmed.len())
        .find_map(|i| text_trimmed.get(i..))
        .unwrap_or_default()
        .to_owned()
}
fn emit(out: &mut dyn Write, outcomes: &[Outcome], json: bool, exit: i32) -> Result<(), i32> {
    if outcomes.is_empty() && !json {
        return check_stdout_write(writeln!(out, "nothing is outdated"));
    }
    for outcome in outcomes {
        match (outcome.result.as_ref(), json) {
            (Ok(message), true) => emit_built(
                out,
                notice_event(&NoticeEvent {
                    scope: Some(vec![outcome.branch.clone()]),
                    ..NoticeEvent::info(CODE_UPDATE_PR, format!("{}: {message}", outcome.branch))
                }),
            )?,
            (Err(reason), true) => emit_built(
                out,
                error_event(
                    CODE_UPDATE_PR_FAILED,
                    &format!("{}: {reason}", outcome.branch),
                    None,
                    None,
                    Some("execute"),
                ),
            )?,
            (Ok(message), false) => {
                check_stdout_write(writeln!(out, "{}: {message}", outcome.branch))?;
            }
            (Err(reason), false) => {
                check_stdout_write(writeln!(out, "{}: failed: {reason}", outcome.branch))?;
            }
        }
    }
    if json {
        emit_built(
            out,
            Ok(command_finished(
                exit,
                &FinishedCounts {
                    results_complete: Some(exit == 0i32),
                    ..FinishedCounts::default()
                },
            )),
        )?;
    }
    Ok(())
}

pub(super) fn program(program: &Path, root: &Path, args: &[&str]) -> Result<String, DxError> {
    let label = format!("{} {}", program.display(), args.join(" "));
    capture::run_checked_with(
        Command::new(program).args(args).current_dir(root),
        NETWORK_TIMEOUT,
        RunOptions::default().with_foreground(),
    )
    .map(|output| output.stdout_text())
    .map_err(|error| {
        if let RunError::Failed { stderr, .. } = &error {
            DxError::failure(format!("{label} failed: {}", tail(stderr)))
        } else {
            DxError::infra(format!("{label}: {error}"))
        }
    })
}

pub(super) fn enable_auto_merge(forge: &dyn Forge, number: u64) -> String {
    match forge.set_auto_merge(number, true) {
        Ok(()) => String::new(),
        Err(error) => format!("; auto-merge not enabled: {error} ({AUTO_MERGE_HINT})"),
    }
}

fn refused_workflow(stderr: &str) -> bool {
    let text = stderr.to_lowercase();
    text.contains("refusing to allow") && text.contains("workflow")
}

pub(super) fn push(tools: &Tools, root: &Path, branch: &str) -> Result<bool, DxError> {
    let args = ["push", "--force-with-lease", "origin", branch];
    let label = format!("{} {}", tools.git.display(), args.join(" "));
    let result = capture::run_checked_with(
        Command::new(&tools.git).args(args).current_dir(root),
        NETWORK_TIMEOUT,
        RunOptions::default().with_foreground(),
    );
    match result {
        Ok(_) => Ok(true),
        Err(RunError::Failed {
            stderr,
            code: _code,
            command: _command,
        }) => {
            if refused_workflow(&stderr) {
                return Ok(false);
            }
            Err(DxError::failure(format!(
                "{label} failed: {}",
                tail(&stderr)
            )))
        }
        Err(other) => Err(DxError::infra(format!("{label}: {other}"))),
    }
}

fn publish(
    root: &Path,
    tools: &Tools,
    plans: &[GroupPlan],
    scope: &Scope,
    rules: &Rules,
    locks: &[String],
    step: &mut Step<'_>,
) -> Result<Vec<Outcome>, DxError> {
    let git = |args: &[&str]| program(&tools.git, root, args);
    if !git(&["status", "--porcelain"])?.trim().is_empty() {
        return Err(DxError::failure(
            "the working tree has changes; commit or stash them first",
        ));
    }
    let base = git(&["rev-parse", "--abbrev-ref", "HEAD"])?
        .trim()
        .to_owned();
    if base == "HEAD" {
        return Err(DxError::failure(
            "HEAD is detached; check out a branch first",
        ));
    }
    let sha = git(&["rev-parse", "HEAD"])?.trim().to_owned();
    let mut open = open_update_prs(tools, &base)?;
    let heads: Vec<String> = open
        .iter()
        .map(|head_row| {
            let (_, ref head) = *head_row;
            head.clone()
        })
        .collect();
    let plans_next = leave_out(plans, &heads);
    let (stale, kept): (Vec<_>, Vec<_>) = open.into_iter().partition(|head_row| {
        let (_, ref head) = *head_row;
        scope.covers(head)
            && !plans_next
                .iter()
                .any(|path_value| path_value.branch == *head)
    });
    open = kept;
    let mut outcomes = Vec::new();
    for group in &plans_next {
        let existing = open
            .iter()
            .find(|head_row| {
                let (_, ref head) = **head_row;
                *head == group.branch
            })
            .map(|number_row| {
                let (ref number, _) = *number_row;
                *number
            });
        if existing.is_none() && open.len() >= rules.max_prs {
            outcomes.push(Outcome {
                branch: group.branch.clone(),
                result: Ok(format!("skipped: --max-prs={} reached", rules.max_prs)),
            });
            continue;
        }
        let ctx = Target {
            base: &base,
            sha: &sha,
            existing,
            rules,
            locks,
        };
        let result = publish_one(root, tools, group, &ctx, step);
        if existing.is_none() && result.as_ref().is_ok_and(|text| text.starts_with("opened")) {
            open.push((0, group.branch.clone()));
        }
        if result.is_err() {
            for args in [&["reset", "--hard", &sha][..], &["clean", "-fd"][..]] {
                if let Err(error) = git(args) {
                    tracing::warn!(%error, ?args, "cannot reset the worktree after a failed group");
                }
            }
        }
        outcomes.push(Outcome {
            branch: group.branch.clone(),
            result,
        });
    }
    let _unused1 = git(&["checkout", &base])?;
    for (number, head) in stale {
        let result = tools
            .forge
            .close(number, &head, "dx update: no updates left for this group.")
            .map(|()| format!("closed #{number}"));
        outcomes.push(Outcome {
            branch: head,
            result,
        });
    }
    Ok(outcomes)
}

pub(super) fn open_update_prs(tools: &Tools, base: &str) -> Result<Vec<(u64, String)>, DxError> {
    Ok(tools
        .forge
        .list_open(base)?
        .into_iter()
        .filter(|pr| pr.head.starts_with("dx-update/") && !pr.cross_repository)
        .map(
            |OpenPr {
                 number,
                 head,
                 cross_repository: _cross_repository,
             }| (number, head),
        )
        .collect())
}

fn apply_updates(
    root: &Path,
    group: &GroupPlan,
    patches: &PatchDrops,
    step: &mut Step<'_>,
) -> Result<(), DxError> {
    let mut sets: Vec<&str> = Vec::new();
    for item in &group.items {
        let ch = &item.candidate;
        patches.drop_fixed(root, ch)?;
        step(&[
            "update".to_owned(),
            format!("{}:{}", ch.set, ch.package),
            ch.latest.clone(),
            "--apply".to_owned(),
        ])?;
        let builtin = ch.set == github::ACTIONS_SET
            || ch.set == pins::SET
            || ch.set == containers::SET
            || (ch.set == github::BAZELVERSION_SET && ch.package == github::BAZELVERSION_PACKAGE);
        if !builtin && !sets.contains(&ch.set.as_str()) {
            sets.push(&ch.set);
        }
    }
    for set in sets {
        step(&["update".to_owned(), "--apply".to_owned(), set.to_owned()])?;
    }
    if group
        .items
        .iter()
        .any(|item| patches.patched(&item.candidate))
    {
        step(&["run".to_owned(), patch_fix::README_TARGET.to_owned()])?;
    }
    step(&["check".to_owned(), "--affected".to_owned()])?;
    step(&["test".to_owned(), "--affected".to_owned()])?;
    Ok(())
}

fn commit_all(
    git: &dyn Fn(&[&str]) -> Result<String, DxError>,
    group: &GroupPlan,
) -> Result<(), DxError> {
    let identity = git(&["config", "user.email"]).map_or(true, |email| email.trim().is_empty());
    let mut commit = Vec::new();
    if identity {
        commit.extend([
            "-c".to_owned(),
            format!("user.name={BOT_NAME}"),
            "-c".to_owned(),
            format!("user.email={BOT_EMAIL}"),
        ]);
    }
    commit.extend(["commit".to_owned(), "-m".to_owned(), group.title.clone()]);
    let commit_ref: Vec<&str> = commit.iter().map(String::as_str).collect();
    let _unused2 = git(&commit_ref)?;
    Ok(())
}

fn refresh_tracking(git: &dyn Fn(&[&str]) -> Result<String, DxError>, branch: &str) {
    let tracking = format!("refs/remotes/origin/{branch}");
    let fetched = git(&[
        "fetch",
        "origin",
        &format!("+refs/heads/{branch}:{tracking}"),
    ]);
    if fetched.is_err()
        && let Err(error) = git(&["update-ref", "-d", &tracking])
    {
        tracing::info!(%error, %tracking, "cannot delete the stale tracking ref");
    }
}

fn remote_unchanged(
    git: &dyn Fn(&[&str]) -> Result<String, DxError>,
    branch: &str,
    sha: &str,
) -> bool {
    let remote = format!("origin/{branch}");
    let same_tree = git(&["rev-parse", &format!("{remote}^{{tree}}")])
        .ok()
        .zip(git(&["rev-parse", "HEAD^{tree}"]).ok())
        .is_some_and(|(left_value, right_value)| left_value == right_value);
    let same_parent =
        git(&["rev-parse", &format!("{remote}^")]).is_ok_and(|path_value| path_value.trim() == sha);
    same_tree && same_parent
}

fn publish_one(
    root: &Path,
    tools: &Tools,
    group: &GroupPlan,
    target: &Target<'_>,
    step: &mut Step<'_>,
) -> Result<String, DxError> {
    let Target {
        base,
        sha,
        existing,
        rules,
        locks,
    } = *target;
    let git = |args: &[&str]| program(&tools.git, root, args);
    let branch = group.branch.as_str();
    let _unused3 = git(&["checkout", "-B", branch, sha])?;
    apply_updates(root, group, &rules.patches, step)?;
    if git(&["status", "--porcelain"])?.trim().is_empty() {
        return Ok("nothing to change".to_owned());
    }
    let _unused4 = git(&["add", "-A"])?;
    commit_all(&git, group)?;
    let numstat = git(&["diff", "--numstat", sha, "HEAD"])?;
    let text = body(group, &lock_numstat(&numstat, locks));
    refresh_tracking(&git, branch);
    if let Some(number) = existing
        && remote_unchanged(&git, branch, sha)
    {
        return Ok(format!("unchanged #{number}"));
    }
    if !push(tools, root, branch)? {
        return Ok(WORKFLOW_SKIP.to_owned());
    }
    let forge = tools.forge.as_ref();
    let merge = automerge(rules.automerge, group);
    if let Some(number) = existing {
        forge.edit(number, &group.title, &text)?;
        let mut note = String::new();
        if merge {
            note = enable_auto_merge(forge, number);
        } else if let Err(error) = forge.set_auto_merge(number, false) {
            tracing::info!(%error, %number, "cannot disable auto-merge");
        }
        return Ok(format!("updated #{number}{note}"));
    }
    let created = forge
        .create(base, branch, &group.title, &text)
        .map_err(|error| {
            if error.message().contains(ACTIONS_PR_REFUSAL) {
                DxError::new(error.kind(), format!("{error}\nturn on the repository setting \"Allow GitHub Actions to create and approve pull requests\" (Settings, Actions, General)"))
            } else {
                error
            }
        })?;
    let note = if merge {
        enable_auto_merge(forge, created.number)
    } else {
        String::new()
    };
    Ok(format!("opened {}{note}", created.url))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::Created;
    use crate::test_env;
    use crate::test_env::Released;
    use crate::test_env::TestEnv;
    use crate::update_outdated::DirFetch;
    use dx_adopt::lock_hubs;
    use std::fs;
    use std::fs::OpenOptions;

    struct Recorder {
        fail: Option<(String, String)>,
        listing: serde_json::Value,
        log: PathBuf,
    }

    impl Recorder {
        fn record(&self, sub: &str, line: &str) -> Result<(), DxError> {
            let mut log = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.log)
                .map_err(|error| DxError::from_io("cannot open pr log", &error))?;
            writeln!(log, "{line}")
                .map_err(|error| DxError::from_io("cannot write pr log", &error))?;
            match self.fail {
                Some((ref failing, ref message)) if failing == sub => {
                    Err(DxError::failure(message))
                }
                Some(_) | None => Ok(()),
            }
        }
    }

    impl Forge for Recorder {
        fn close(&self, number: u64, head: &str, comment: &str) -> Result<(), DxError> {
            self.record(
                "close",
                &format!("pr close {number} --delete-branch {head} --comment {comment}"),
            )
        }

        fn create(
            &self,
            base: &str,
            head: &str,
            title: &str,
            body: &str,
        ) -> Result<Created, DxError> {
            self.record(
                "create",
                &format!("pr create --base {base} --head {head} --title {title} --body {body}"),
            )?;
            Ok(Created {
                number: 9,
                url: "https://example.com/pr/9".to_owned(),
            })
        }

        fn edit(&self, number: u64, title: &str, body: &str) -> Result<(), DxError> {
            self.record(
                "edit",
                &format!("pr edit {number} --title {title} --body {body}"),
            )
        }

        fn list_open(&self, base: &str) -> Result<Vec<OpenPr>, DxError> {
            self.record("list", &format!("pr list --state open --base {base}"))?;
            Ok(self
                .listing
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|pr| {
                    Some(OpenPr {
                        number: pr.get("number")?.as_u64()?,
                        head: pr.get("headRefName")?.as_str()?.to_owned(),
                        cross_repository: pr
                            .get("isCrossRepository")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect())
        }

        fn set_auto_merge(&self, number: u64, on: bool) -> Result<(), DxError> {
            let flags = if on {
                "--auto --squash"
            } else {
                "--disable-auto"
            };
            self.record("merge", &format!("pr merge {number} {flags}"))
        }

        fn tag_listing(&self, repo: &str) -> Result<String, DxError> {
            self.record("tags", &format!("ls-remote --tags {repo}"))
                .map(|()| String::new())
        }
    }

    struct Fixture {
        _dir: dx_test_scratch::TempDir,
        argv: PathBuf,
        origin: PathBuf,
        tools: Tools,
        work: PathBuf,
    }

    fn manifest_of(ecosystem: Ecosystem) -> &'static str {
        ecosystem.manifest_name()
    }

    fn fixture(list_output: &str) -> Fixture {
        fixture_with_hook(list_output, None)
    }

    fn fixture_with_hook(list_output: &str, hook: Option<&str>) -> Fixture {
        fixture_failing(list_output, hook, None)
    }

    fn fixture_failing(
        list_output: &str,
        hook: Option<&str>,
        fail: Option<(&str, &str)>,
    ) -> Fixture {
        let base = dx_testing::cached_tree("dx-exec-update-test-update-pr-base", |root| {
            let origin = root.join("origin.git");
            let work = root.join("work");
            fs::create_dir_all(&work).expect("mkdir");
            let _unused5 = dx_test_scratch::git(
                root,
                root,
                &["init", "-q", "--bare", "-b", "main", "origin.git"],
            )
            .unwrap();
            let _unused6 =
                dx_test_scratch::git(&work, &work, &["init", "-q", "-b", "main"]).unwrap();
            fs::write(work.join(Ecosystem::Cargo.lockfile()), "a\n").expect("write");
            let _unused7 = dx_test_scratch::git(&work, &work, &["add", "-A"]).unwrap();
            let _unused8 =
                dx_test_scratch::git(&work, &work, &["commit", "-q", "-m", "init"]).unwrap();
            let _unused9 = dx_test_scratch::git(
                &work,
                &work,
                &["remote", "add", "origin", origin.to_str().expect("utf8")],
            )
            .unwrap();
            let _unused10 =
                dx_test_scratch::git(&work, &work, &["push", "-q", "origin", "main"]).unwrap();
        });
        let dir = dx_test_scratch::scratch("dx-exec-update-test-update-pr-").unwrap();
        dx_testing::copy_tree(base, dir.path());
        let origin = dir.path().join("origin.git");
        let work = dir.path().join("work");
        let _unused11 = dx_test_scratch::git(
            &work,
            &work,
            &[
                "remote",
                "set-url",
                "origin",
                origin.to_str().expect("utf8"),
            ],
        )
        .unwrap();
        if let Some(message) = hook {
            let stub = origin
                .join("hooks")
                .join(dx_path::host::host_filename("reject-ref"));
            dx_testing::copy_executable(&dx_testing::env_file("DX_STUB_TOOL"), &stub);
            let path = origin.join("hooks/pre-receive");
            fs::write(
                &path,
                format!(
                    "#!/bin/sh\nexec '{}' refs/heads/dx-update/github-actions '{message}'\n",
                    stub.to_string_lossy().replace('\\', "/")
                ),
            )
            .expect("hook");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
            }
        }
        let argv = dir.path().join("gh-argv");
        let forge = Recorder {
            log: argv.clone(),
            listing: serde_json::from_str(list_output).expect("listing"),
            fail: fail.map(|(sub, message)| (sub.to_owned(), message.to_owned())),
        };
        Fixture {
            tools: Tools {
                git: PathBuf::from("git"),
                forge: Box::new(forge),
            },
            _dir: dir,
            work,
            origin,
            argv,
        }
    }

    fn plans() -> Vec<GroupPlan> {
        plan(
            &[Item {
                candidate: Candidate {
                    set: "cargo".into(),
                    package: "serde".into(),
                    current: "1.0.0".into(),
                    latest: "2.0.0".into(),
                    published: None,
                    prerelease: false,
                    repo: None,
                    tags: None,
                },
                registry: Registry::Crates,
                untagged: false,
            }],
            &[],
        )
    }

    fn scope() -> Scope {
        Scope::new(vec!["cargo".into(), "npm".into()])
    }

    fn rules() -> Rules {
        Rules {
            automerge: Some(Level::Patch),
            max_prs: 5,
            patches: PatchDrops::default(),
        }
    }

    fn plans_to(latest: &str) -> Vec<GroupPlan> {
        let mut got = plans();
        got[0].items[0].candidate.latest = latest.into();
        got
    }

    fn editing(
        work: PathBuf,
        fail: Option<&'static str>,
    ) -> impl FnMut(&[String]) -> Result<(), DxError> {
        move |words: &[String]| {
            if fail == Some(words[0].as_str()) {
                return Err(DxError::failure(format!("{} failed", words[0])));
            }
            if words.contains(&"--apply".to_owned()) && words.len() >= 3 {
                fs::write(work.join(Ecosystem::Cargo.lockfile()), "a\nb\n").map_err(
                    |error_value| DxError::from_io(error_value.to_string(), &error_value),
                )?;
            }
            Ok(())
        }
    }

    fn editing_version(work: PathBuf) -> impl FnMut(&[String]) -> Result<(), DxError> {
        move |words: &[String]| {
            if words.len() == 4 && words[3] == "--apply" {
                fs::write(
                    work.join(Ecosystem::Cargo.lockfile()),
                    format!("a\n{}\n", words[2]),
                )
                .map_err(|error_value| DxError::from_io(error_value.to_string(), &error_value))?;
            }
            Ok(())
        }
    }

    #[test]
    fn creates_a_pull_request() {
        let fx = fixture("[]");
        let mut step = editing(fx.work.clone(), None);
        let got = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules(),
            &[Ecosystem::Cargo.lockfile().to_owned()],
            &mut step,
        )
        .expect("publish");
        assert_eq!(got[0].result, Ok("opened https://example.com/pr/9".into()));
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(argv.contains("pr create --base main --head dx-update/cargo"));
        assert!(argv.contains("cargo:serde 1.0.0 -> 2.0.0"));
        assert!(argv.contains(&format!("| {} | 1 | 0 |", Ecosystem::Cargo.lockfile())));
        let pushed = dx_test_scratch::git(
            &fx.origin,
            &fx.origin,
            &["rev-parse", "--verify", "dx-update/cargo"],
        )
        .unwrap();
        assert!(!pushed.trim().is_empty(), "expected non-empty");
        assert_eq!(
            dx_test_scratch::git(&fx.work, &fx.work, &["rev-parse", "--abbrev-ref", "HEAD"])
                .unwrap()
                .trim(),
            "main"
        );
    }

    #[test]
    fn edits_an_open_pull_request() {
        let fx = fixture("[{\"number\":7,\"headRefName\":\"dx-update/cargo\"}]");
        let mut step = editing(fx.work.clone(), None);
        let got = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(got[0].result, Ok("updated #7".into()));
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(argv.contains("pr edit 7 --title Update cargo dependencies"));
        assert!(!argv.contains("pr create"));
    }

    #[test]
    fn a_patch_group_turns_on_auto_merge() {
        let fx = fixture("[]");
        let mut step = editing(fx.work.clone(), None);
        let plans = plans_to("1.0.1");
        let _unused11 = publish(
            &fx.work,
            &fx.tools,
            &plans,
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(argv.contains("pr merge 9 --auto --squash"));
    }

    #[test]
    fn an_auto_merge_refusal_keeps_the_pr() {
        let fx = fixture_failing(
            "[]",
            None,
            Some((
                "merge",
                "Pull request Auto merge is not allowed for this repository",
            )),
        );
        let mut step = editing(fx.work.clone(), None);
        let plans = plans_to("1.0.1");
        let outcomes = publish(
            &fx.work,
            &fx.tools,
            &plans,
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let result = outcomes[0].result.clone().expect("ok");
        assert!(result.starts_with("opened https://example.com/pr/9; auto-merge not enabled"));
        assert!(result.contains(AUTO_MERGE_HINT));
    }

    #[test]
    fn an_actions_pr_refusal_names_the_setting() {
        let fx = fixture_failing(
            "[]",
            None,
            Some((
                "create",
                "GitHub Actions is not permitted to create or approve pull requests",
            )),
        );
        let mut step = editing(fx.work.clone(), None);
        let plans = plans_to("1.0.1");
        let outcomes = publish(
            &fx.work,
            &fx.tools,
            &plans,
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let error = outcomes[0].result.clone().expect_err("error");
        assert!(
            error
                .message()
                .contains("Allow GitHub Actions to create and approve pull requests")
        );
    }

    #[test]
    fn a_prerelease_group_is_not_merged() {
        let fx = fixture("[]");
        let mut step = editing(fx.work.clone(), None);
        let mut plans = plans_to("1.0.1");
        plans[0].items[0].candidate.prerelease = true;
        let _unused12 = publish(
            &fx.work,
            &fx.tools,
            &plans,
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(!argv.contains("pr merge"));
    }

    #[test]
    fn a_major_group_is_not_merged() {
        let fx = fixture("[]");
        let mut step = editing(fx.work.clone(), None);
        let _unused13 = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(!argv.contains("pr merge"));
    }

    #[test]
    fn a_refreshed_major_group_turns_auto_merge_off() {
        let fx = fixture("[{\"number\":7,\"headRefName\":\"dx-update/cargo\"}]");
        let mut step = editing(fx.work.clone(), None);
        let _unused14 = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(argv.contains("pr merge 7 --disable-auto"));
    }

    #[test]
    fn the_cap_skips_new_groups_only() {
        let fx = fixture("[{\"number\":3,\"headRefName\":\"dx-update/cargo\"}]");
        let mut step = editing(fx.work.clone(), None);
        let rules = Rules {
            automerge: None,
            max_prs: 1,
            patches: PatchDrops::default(),
        };
        let got = publish(
            &fx.work,
            &fx.tools,
            &two_plans(),
            &two_scope(),
            &rules,
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(got[1].result, Ok("skipped: --max-prs=1 reached".into()));
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(!argv.contains("pr create"));
    }

    #[test]
    fn the_cap_ignores_stale_pull_requests() {
        let fx = fixture("[{\"number\":3,\"headRefName\":\"dx-update/npm\"}]");
        let mut step = editing(fx.work.clone(), None);
        let rules = Rules {
            automerge: None,
            max_prs: 1,
            patches: PatchDrops::default(),
        };
        let got = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules,
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(got[0].result, Ok("opened https://example.com/pr/9".into()));
        assert_eq!(got[1].result, Ok("closed #3".into()));
    }

    #[test]
    fn the_cap_ignores_groups_with_nothing_to_change() {
        let fx = fixture("[]");
        let work = fx.work.clone();
        let mut step = move |words: &[String]| {
            let applying = words.contains(&"--apply".to_owned()) && words.len() >= 3;
            if applying && words[1].starts_with("github-actions") {
                fs::write(work.join(Ecosystem::Cargo.lockfile()), "a\nb\n").map_err(
                    |error_value| DxError::from_io(error_value.to_string(), &error_value),
                )?;
            }
            Ok(())
        };
        let rules = Rules {
            automerge: None,
            max_prs: 1,
            patches: PatchDrops::default(),
        };
        let got = publish(
            &fx.work,
            &fx.tools,
            &two_plans(),
            &two_scope(),
            &rules,
            &[],
            &mut step,
        )
        .expect("publish");
        let result = |branch: &str| {
            got.iter()
                .find(|other_value| other_value.branch == branch)
                .expect("outcome")
                .result
                .clone()
        };
        assert_eq!(result("dx-update/cargo"), Ok("nothing to change".into()));
        assert_eq!(
            result("dx-update/github-actions"),
            Ok("opened https://example.com/pr/9".into())
        );
    }

    #[test]
    fn a_failed_verify_pushes_nothing() {
        let fx = fixture("[]");
        let mut step = editing(fx.work.clone(), Some("test"));
        let got = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let _failure = got[0].result.as_ref().expect_err("expected an error");
        let argv = fs::read_to_string(&fx.argv).unwrap_or_default();
        assert!(!argv.contains("pr create") && !argv.contains("pr edit"));
        let remote =
            dx_test_scratch::git(&fx.origin, &fx.origin, &["branch", "--list", "dx-update/*"])
                .unwrap();
        assert!(remote.trim().is_empty(), "{:?}", remote.trim());
        assert_eq!(
            program(&fx.tools.git, &fx.work, &["status", "--porcelain"])
                .unwrap()
                .trim(),
            ""
        );
        assert_eq!(
            dx_test_scratch::git(&fx.work, &fx.work, &["rev-parse", "--abbrev-ref", "HEAD"])
                .unwrap()
                .trim(),
            "main"
        );
    }

    #[test]
    fn a_dirty_tree_is_refused() {
        let fx = fixture("[]");
        fs::write(fx.work.join(Ecosystem::Cargo.lockfile()), "dirty\n").expect("write");
        let mut step = editing(fx.work.clone(), None);
        let got = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules(),
            &[],
            &mut step,
        );
        assert!(got.is_err());
    }

    #[test]
    fn closes_a_stale_pull_request() {
        let fx = fixture(
            "[{\"number\":5,\"headRefName\":\"dx-update/npm\"},{\"number\":6,\"headRefName\":\"dx-update/cargo\"},{\"number\":8,\"headRefName\":\"dx-update/bazel\"}]",
        );
        let mut step = editing(fx.work.clone(), None);
        let got = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(got[1].result, Ok("closed #5".into()));
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(argv.contains("pr close 5 --delete-branch"));
        assert!(!argv.contains("pr close 8") && !argv.contains("pr close 6"));
        assert!(argv.contains("--base main"));
    }

    #[test]
    fn an_empty_plan_still_closes_stale() {
        let fx = fixture("[{\"number\":5,\"headRefName\":\"dx-update/npm\"}]");
        let mut step = editing(fx.work.clone(), None);
        let got =
            publish(&fx.work, &fx.tools, &[], &scope(), &rules(), &[], &mut step).expect("publish");
        assert_eq!(got[0].result, Ok("closed #5".into()));
    }

    #[test]
    fn an_unchanged_branch_is_not_pushed_again() {
        let fx = fixture("[{\"number\":7,\"headRefName\":\"dx-update/cargo\"}]");
        let mut step = editing(fx.work.clone(), None);
        let first = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(first[0].result, Ok("updated #7".into()));
        let second = publish(
            &fx.work,
            &fx.tools,
            &plans(),
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(second[0].result, Ok("unchanged #7".into()));
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert_eq!(argv.matches("pr edit").count(), 1);
    }

    #[test]
    fn a_moved_base_rewrites_the_branch() {
        let fx = fixture("[{\"number\":7,\"headRefName\":\"dx-update/cargo\"}]");
        let mut step = editing(fx.work.clone(), None);
        let publish_once = |step_inner: &mut dyn FnMut(&[String]) -> Result<(), DxError>| {
            publish(
                &fx.work,
                &fx.tools,
                &plans(),
                &scope(),
                &rules(),
                &[],
                step_inner,
            )
            .expect("publish")
        };
        let _unused15 = publish_once(&mut step);
        let _unused16 = dx_test_scratch::git(
            &fx.work,
            &fx.work,
            &["commit", "-q", "--allow-empty", "-m", "moved"],
        )
        .unwrap();
        let _unused17 =
            dx_test_scratch::git(&fx.work, &fx.work, &["push", "-q", "origin", "main"]).unwrap();
        let second = publish_once(&mut step);
        assert_eq!(second[0].result, Ok("updated #7".into()));
        let main = dx_test_scratch::git(&fx.work, &fx.work, &["rev-parse", "main"]).unwrap();
        let parent =
            dx_test_scratch::git(&fx.origin, &fx.origin, &["rev-parse", "dx-update/cargo^"])
                .unwrap();
        assert_eq!(parent.trim(), main.trim());
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert_eq!(argv.matches("pr edit").count(), 2);
    }

    #[test]
    fn a_deleted_remote_branch_does_not_fail_the_lease() {
        let fx = fixture("[]");
        let mut step = editing(fx.work.clone(), None);
        let publish_once = |step_next: &mut dyn FnMut(&[String]) -> Result<(), DxError>| {
            publish(
                &fx.work,
                &fx.tools,
                &plans(),
                &scope(),
                &rules(),
                &[],
                step_next,
            )
            .expect("publish")
        };
        let _unused18 = publish_once(&mut step);
        let _unused19 =
            dx_test_scratch::git(&fx.origin, &fx.origin, &["branch", "-D", "dx-update/cargo"])
                .unwrap();
        let second = publish_once(&mut step);
        assert!(second[0].result.is_ok(), "{:?}", second[0].result);
        let pushed = dx_test_scratch::git(
            &fx.origin,
            &fx.origin,
            &["rev-parse", "--verify", "dx-update/cargo"],
        )
        .unwrap();
        assert!(!pushed.trim().is_empty(), "expected non-empty");
    }

    #[test]
    fn a_newer_version_rewrites_the_branch() {
        let fx = fixture("[{\"number\":7,\"headRefName\":\"dx-update/cargo\"}]");
        let mut step = editing_version(fx.work.clone());
        let first = publish(
            &fx.work,
            &fx.tools,
            &plans_to("2.0.0"),
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(first[0].result, Ok("updated #7".into()));
        let second = publish(
            &fx.work,
            &fx.tools,
            &plans_to("2.1.0"),
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(second[0].result, Ok("updated #7".into()));
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(argv.contains("cargo:serde 1.0.0 -> 2.1.0"));
        assert_eq!(argv.matches("pr edit").count(), 2);
    }

    fn run_crates_with_open_pr(index: Option<&str>, json: bool) -> (i32, String, String, String) {
        let fx = fixture("[{\"number\":5,\"headRefName\":\"dx-update/crates\"}]");
        let harness = TestEnv::new("update-pr-run");
        let root = &harness.workspace;
        fs::write(
            root.join("MODULE.bazel"),
            format!(
                "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//:{}\", cargo_toml = \"//:{}\")\nuse_repo(crate, \"crates\")\n",
                Ecosystem::Cargo.lockfile(),
                manifest_of(Ecosystem::Cargo)
            ),
        )
        .expect("module");
        fs::write(
            root.join(manifest_of(Ecosystem::Cargo)),
            "[dependencies]\nserde = \"1\"\n",
        )
        .expect("manifest");
        fs::write(root.join(Ecosystem::Cargo.lockfile()), "a\n").expect("lock");
        let registry = harness.temp.join("registry");
        let dir = registry.join("index.crates.io/se/rd");
        fs::create_dir_all(&dir).expect("mkdir");
        if let Some(index_next) = index {
            fs::write(dir.join("serde"), index_next).expect("index");
        }
        let _unused20 = dx_test_scratch::git(root, root, &["init", "-q", "-b", "main"]).unwrap();
        let _unused21 = dx_test_scratch::git(root, root, &["add", "-A"]).unwrap();
        let _unused22 = dx_test_scratch::git(root, root, &["commit", "-q", "-m", "init"]).unwrap();
        let origin = harness.temp.join("origin.git");
        let _unused23 = dx_test_scratch::git(
            &harness.temp,
            &harness.temp,
            &["init", "-q", "--bare", "-b", "main", "origin.git"],
        )
        .unwrap();
        let _unused24 = dx_test_scratch::git(
            root,
            root,
            &["remote", "add", "origin", origin.to_str().expect("utf8")],
        )
        .unwrap();
        let _unused25 =
            dx_test_scratch::git(root, root, &["push", "-q", "origin", "main"]).unwrap();
        let mut words = vec!["update".to_owned(), "--pr".to_owned()];
        if json {
            words.push("--output=json".to_owned());
        }
        let inv = args::parse(&words).expect("parse");
        let runner = TestEnv::runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(
            &inv,
            harness.env(&runner, &mut out, &mut err),
            &DirFetch(registry),
            &fx.tools,
            &test_env::dispatch,
        );
        let out_next = String::from_utf8_lossy(&out).into_owned();
        let err_next = String::from_utf8_lossy(&err).into_owned();
        let argv = fs::read_to_string(&fx.argv).unwrap_or_default();
        (code, out_next, err_next, argv)
    }

    #[test]
    fn run_with_dir_registries_closes_stale_when_current() {
        let (code, out, err, argv) =
            run_crates_with_open_pr(Some("{\"vers\":\"1.0.0\",\"yanked\":false}\n"), false);
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(out.contains("closed #5"), "{out}");
        assert!(argv.contains("pr close 5"));
    }

    #[test]
    fn a_failed_lookup_keeps_the_open_pull_request() {
        let (code, out, err, argv) = run_crates_with_open_pr(None, false);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(
            err.contains("update_pr_lookup_failed: crates:serde"),
            "{err}"
        );
        assert!(argv.contains("pr list"), "{argv}");
        assert!(!argv.contains("pr close"), "{argv}");
    }

    #[test]
    fn a_policy_skip_keeps_the_open_pull_request() {
        let (code, out, err, argv) = run_crates_with_open_pr(
            Some("{\"vers\":\"1.0.0\",\"yanked\":false}\n{\"vers\":\"2.0.0\",\"yanked\":false}\n"),
            false,
        );
        assert_eq!(code, 0i32, "{out}{err}");
        assert!(out.contains("skipped crates:serde"), "{out}");
        assert!(argv.contains("pr list"), "{argv}");
        assert!(!argv.contains("pr close"), "{argv}");
    }

    fn run_pr_with(files: &[(&str, &str)], mirror: &[(&str, &str)]) -> (i32, String, String) {
        let (code, out, err, argv) = run_pr_full(files, mirror);
        (code, format!("{out}{err}"), argv)
    }

    fn run_pr_full(
        files: &[(&str, &str)],
        mirror: &[(&str, &str)],
    ) -> (i32, String, String, String) {
        let fx = fixture("[]");
        let harness = TestEnv::new("update-pr-all");
        let root = &harness.workspace;
        for name_row in files {
            let (ref name, ref text) = *name_row;
            let path = root.join(name);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, text).expect("write");
        }
        let registry = harness.temp.join("registry");
        for name_row in mirror {
            let (ref name, ref text) = *name_row;
            let path = registry.join(name);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, text).expect("write");
        }
        let _unused26 = dx_test_scratch::git(root, root, &["init", "-q", "-b", "main"]).unwrap();
        let _unused27 = dx_test_scratch::git(root, root, &["add", "-A"]).unwrap();
        let _unused28 = dx_test_scratch::git(root, root, &["commit", "-q", "-m", "init"]).unwrap();
        let origin = harness.temp.join("origin.git");
        let _unused29 = dx_test_scratch::git(
            &harness.temp,
            &harness.temp,
            &["init", "-q", "--bare", "-b", "main", "origin.git"],
        )
        .unwrap();
        let _unused30 = dx_test_scratch::git(
            root,
            root,
            &["remote", "add", "origin", origin.to_str().expect("utf8")],
        )
        .unwrap();
        let _unused31 =
            dx_test_scratch::git(root, root, &["push", "-q", "origin", "main"]).unwrap();
        let words = ["update".to_owned(), "--pr".to_owned()];
        let inv = args::parse(&words).expect("parse");
        let runner = TestEnv::runner();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(
            &inv,
            harness.env(&runner, &mut out, &mut err),
            &DirFetch(registry),
            &fx.tools,
            &test_env::dispatch,
        );
        let out_owned = String::from_utf8_lossy(&out).into_owned();
        let err_owned = String::from_utf8_lossy(&err).into_owned();
        let argv = fs::read_to_string(&fx.argv).unwrap_or_default();
        (code, out_owned, err_owned, argv)
    }

    #[test]
    fn run_covers_workflow_pins_and_bazelversion() {
        let release = "{\"tag_name\":\"v4.1.0\"}";
        let (_, out, argv) = run_pr_with(
            &[
                (
                    ".github/workflows/ci.yml",
                    "jobs:\n  a:\n    steps:\n      - uses: o/r@v4.0.0\n",
                ),
                (".bazelversion", "7.0.0\n"),
            ],
            &[
                ("api.github.com/repos/o/r/releases/latest", release),
                (
                    "api.github.com/repos/bazelbuild/bazel/releases/latest",
                    "{\"tag_name\":\"7.1.0\"}",
                ),
            ],
        );
        let seen = format!("{out}{argv}");
        assert!(seen.contains("dx-update/github-actions"), "{seen}");
        assert!(seen.contains("dx-update/bazel"), "{seen}");
        assert!(!seen.contains("no dependency sets"), "{seen}");
    }

    #[test]
    fn run_groups_go_sets() {
        let go_mod = manifest_of(Ecosystem::Go);
        let module = format!(
            "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//:{go_mod}\")\n"
        );
        let (code, out, argv) = run_pr_with(
            &[
                ("MODULE.bazel", module.as_str()),
                (
                    go_mod,
                    "module m\n\ngo 1.22\n\nrequire example.com/x v1.0.0\n",
                ),
            ],
            &[("proxy.golang.org/example.com/x/@v/list", "v1.0.0\nv1.1.0\n")],
        );
        let _: i32 = code;
        assert!(
            format!("{out}{argv}").contains("dx-update/go"),
            "{out}{argv}"
        );
    }

    #[test]
    fn run_plans_ruby_sets() {
        let gemfile = manifest_of(Ecosystem::Ruby);
        let gemfile_lock = Ecosystem::Ruby.lockfile();
        let hub_lock = lock_hubs::lock_of("ruby").expect("ruby lock");
        let module = format!(
            "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//:{hub_lock}\")\n"
        );
        let (code, out, argv) = run_pr_with(
            &[
                ("MODULE.bazel", module.as_str()),
                (gemfile, "gem 'rake', '1.0'\n"),
                (gemfile_lock, "a\n"),
            ],
            &[(
                "rubygems.org/api/v1/versions/rake.json",
                "[{\"number\":\"1.5\",\"prerelease\":false}]",
            )],
        );
        let _: i32 = code;
        assert!(!out.contains("skipped gems:rake"), "{out}");
        assert!(
            format!("{out}{argv}").contains("dx-update/gems"),
            "{out}{argv}"
        );
    }

    fn two_plans() -> Vec<GroupPlan> {
        let item = |set: &str, package: &str| Item {
            candidate: Candidate {
                set: set.into(),
                package: package.into(),
                current: "1.0.0".into(),
                latest: "2.0.0".into(),
                published: None,
                prerelease: false,
                repo: None,
                tags: None,
            },
            registry: Registry::Crates,
            untagged: false,
        };
        plan(
            &[
                item("cargo", "serde"),
                item("github-actions", "actions/checkout"),
            ],
            &[],
        )
    }

    fn two_scope() -> Scope {
        Scope::new(vec!["cargo".into(), "github-actions".into()])
    }

    fn bazel_items() -> Vec<Item> {
        let item = |package: &str, current: &str, latest: &str| Item {
            candidate: Candidate {
                set: "bazel".into(),
                package: package.into(),
                current: current.into(),
                latest: latest.into(),
                published: None,
                prerelease: false,
                repo: None,
                tags: None,
            },
            registry: Registry::Bcr,
            untagged: false,
        };
        vec![
            item("rules_php", "0.1.0", "0.2.0"),
            item("rules_go", "1.0.0", "1.1.0"),
        ]
    }

    #[test]
    fn a_rule_set_minor_and_a_bcr_bump_open_two_pull_requests() {
        let rule_set = plan(&bazel_items()[..1], &["bazel".to_owned()]);
        let fx = fixture("[]");
        let mut step = editing(fx.work.clone(), None);
        let none = Rules {
            automerge: None,
            max_prs: 5,
            patches: PatchDrops::default(),
        };
        let got = publish(
            &fx.work,
            &fx.tools,
            &rule_set,
            &Scope::new(Vec::new()),
            &none,
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(got[0].branch, "dx-update/bazel--rules_php");
        assert_eq!(got[0].result, Ok("opened https://example.com/pr/9".into()));
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(argv.contains("--head dx-update/bazel--rules_php --title Update bazel:rules_php"));
        assert!(!argv.contains("pr merge"), "{argv}");

        let fx_next = fixture(
            "[{\"number\":4,\"headRefName\":\"dx-update/bazel--rules_php\"},{\"number\":8,\"headRefName\":\"dx-update/bazel\"}]",
        );
        let mut step_owned = editing(fx_next.work.clone(), None);
        let full = plan(&bazel_items(), &[]);
        let got_next = publish(
            &fx_next.work,
            &fx_next.tools,
            &full,
            &Scope::new(vec!["bazel".into()]),
            &rules(),
            &[],
            &mut step_owned,
        )
        .expect("publish");
        assert_eq!(got_next.len(), 1);
        assert_eq!(got_next[0].result, Ok("updated #8".into()));
        let argv_checked = fs::read_to_string(&fx_next.argv).expect("argv");
        assert!(
            argv_checked.contains("bazel:rules_go 1.0.0 -> 1.1.0"),
            "{argv_checked}"
        );
        assert!(!argv_checked.contains("rules_php"), "{argv_checked}");
        assert!(!argv_checked.contains("pr close"), "{argv_checked}");
    }

    #[test]
    fn a_full_set_with_only_a_package_pull_request_left_is_closed() {
        let fx = fixture(
            "[{\"number\":4,\"headRefName\":\"dx-update/bazel--rules_php\"},{\"number\":8,\"headRefName\":\"dx-update/bazel\"}]",
        );
        let mut step = editing(fx.work.clone(), None);
        let full = plan(&bazel_items()[..1], &[]);
        let got = publish(
            &fx.work,
            &fx.tools,
            &full,
            &Scope::new(vec!["bazel".into()]),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].result, Ok("closed #8".into()));
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(!argv.contains("pr close 4"), "{argv}");
    }

    #[test]
    fn a_workflow_push_refusal_skips_the_group() {
        let fx = fixture_with_hook(
            "[]",
            Some(
                "refusing to allow a GitHub App to create or update workflow `.github/workflows/ci.yml` without `workflows` permission",
            ),
        );
        let mut step = editing(fx.work.clone(), None);
        let got = publish(
            &fx.work,
            &fx.tools,
            &two_plans(),
            &two_scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let skipped = got
            .iter()
            .find(|other_value| other_value.branch == "dx-update/github-actions")
            .expect("outcome");
        assert_eq!(skipped.result, Ok(WORKFLOW_SKIP.into()));
        let opened = got
            .iter()
            .find(|other_value| other_value.branch == "dx-update/cargo")
            .expect("outcome");
        assert!(
            opened
                .result
                .as_ref()
                .is_ok_and(|item_value| item_value.starts_with("opened"))
        );
        let argv = fs::read_to_string(&fx.argv).expect("argv");
        assert!(!argv.contains("--head dx-update/github-actions"));
        let remote = dx_test_scratch::git(&fx.origin, &fx.origin, &["branch", "--list"]).unwrap();
        assert!(!remote.contains("github-actions"));
        assert_eq!(
            dx_test_scratch::git(&fx.work, &fx.work, &["rev-parse", "--abbrev-ref", "HEAD"])
                .unwrap()
                .trim(),
            "main"
        );
        let mut out = Vec::new();
        emit(&mut out, &got, false, 0).expect("emit");
        assert!(
            String::from_utf8_lossy(&out)
                .contains("dx-update/github-actions: skipped: token cannot push workflow files")
        );
    }

    #[test]
    fn other_push_rejections_still_fail() {
        let fx = fixture_with_hook("[]", Some("denied by policy"));
        let mut step = editing(fx.work.clone(), None);
        let got = publish(
            &fx.work,
            &fx.tools,
            &two_plans(),
            &two_scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let failed = got
            .iter()
            .find(|other_value| other_value.branch == "dx-update/github-actions")
            .expect("outcome");
        let _failure = failed.result.as_ref().expect_err("expected an error");
    }

    #[test]
    fn recognizes_workflow_refusals() {
        assert!(refused_workflow(
            "! [remote rejected] x (refusing to allow a GitHub App to create or update workflow `a.yml` without `workflows` permission)"
        ));
        assert!(refused_workflow(
            "refusing to allow an OAuth App to create or update workflow `a.yml` without `workflow` scope"
        ));
        assert!(refused_workflow(
            "refusing to allow a Personal Access Token to create or update workflow `a.yml` without `workflow` scope"
        ));
        assert!(!refused_workflow("denied by policy"));
        assert!(!refused_workflow("refusing to allow deletion"));
    }

    #[test]
    fn a_patched_module_drops_its_released_patches_and_renders_the_readme() {
        use crate::patch_drop::tests::{
            MODULE_TEXT, RELEASED, module_candidate, patched_workspace,
        };
        let dir = patched_workspace(MODULE_TEXT);
        let root = dir.path();
        let bumped = module_candidate("m", "1.1.0");
        let runner = Released::new(RELEASED, 0);
        let (drops, _) = patch_drop::find(&runner, root, root, &[&bumped]);
        let groups = plan(
            &[Item {
                candidate: bumped,
                registry: Registry::Bcr,
                untagged: false,
            }],
            &[],
        );
        let mut seen: Vec<Vec<String>> = Vec::new();
        let mut step = |words: &[String]| -> Result<(), DxError> {
            assert!(!root.join("patches/m/a.patch").exists(), "{words:?}");
            seen.push(words.to_vec());
            Ok(())
        };
        apply_updates(root, &groups[0], &drops, &mut step).expect("applied");
        let runs: Vec<_> = seen.iter().filter(|words| words[0] == "run").collect();
        assert_eq!(
            runs,
            [&vec![
                "run".to_owned(),
                "//patches:update_readme".to_owned()
            ]]
        );
        assert!(
            !fs::read_to_string(root.join("MODULE.bazel"))
                .expect("module")
                .contains("a.patch")
        );
    }

    #[test]
    fn an_update_that_fixes_an_advisory_is_urgent() {
        let harness = TestEnv::new("update-pr-advisory");
        let day = advisory::day_dir(&harness.workspace, "2026-01-15");
        fs::create_dir_all(&day).expect("mkdir");
        fs::write(
            day.join("cargo.json"),
            r#"[{"id":"RUSTSEC-1","package":"serde","versions":"<1.0.200","severity":"high","fixed":["1.0.200"],"set":"cargo"}]"#,
        )
        .expect("write");
        fs::write(day.join("npm.json"), "not json").expect("write");
        let ecosystems = BTreeMap::from([
            ("cargo".to_owned(), Ecosystem::Cargo),
            ("npm".to_owned(), Ecosystem::Npm),
            ("docker".to_owned(), Ecosystem::Bazel),
        ]);
        let mut advisories = Advisories {
            workspace: &harness.workspace,
            today: "2026-01-15".to_owned(),
            ecosystems: &ecosystems,
            loaded: BTreeMap::new(),
            errors: Vec::new(),
        };
        let candidate = |set: &str, current: &str, latest: &str| Candidate {
            set: set.into(),
            package: "serde".into(),
            current: current.into(),
            latest: latest.into(),
            published: Some("2026-01-14".into()),
            prerelease: false,
            repo: None,
            tags: None,
        };
        assert!(advisories.fixed(&candidate("cargo", "1.0.100", "1.0.200")));
        assert!(!advisories.fixed(&candidate("cargo", "1.0.100", "1.0.150")));
        assert!(!advisories.fixed(&candidate("docker", "1.0.100", "1.0.200")));
        assert!(!advisories.fixed(&candidate("other", "1.0.100", "1.0.200")));
        assert_eq!(advisories.errors.len(), 0);
        assert!(!advisories.fixed(&candidate("npm", "1.0.100", "1.0.200")));
        assert!(!advisories.fixed(&candidate("npm", "1.0.100", "1.0.200")));
        assert_eq!(advisories.errors.len(), 1, "{:?}", advisories.errors);
        assert_eq!(advisories.errors[0].set, "npm");
    }

    #[test]
    fn nothing_outdated_prints_one_line() {
        let mut out = Vec::new();
        emit(&mut out, &[], false, 0).expect("emit");
        assert_eq!(String::from_utf8_lossy(&out), "nothing is outdated\n");
    }
}
