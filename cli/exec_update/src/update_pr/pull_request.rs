use super::ACTIONS_PR_REFUSAL;
use super::AUTO_MERGE_HINT;
use super::BOT_EMAIL;
use super::BOT_NAME;
use super::Outcome;
use super::Rules;
use super::Step;
use super::Target;
use super::Tools;
use super::WORKFLOW_SKIP;
use super::command::program;
use super::command::push;
use super::export;
use super::moved_locks;
use crate::github::Forge;
use crate::github::OpenPr;
use crate::patch_drop::PatchDrops;
use crate::update_outdated::builtin_registry;
use alloc::collections::BTreeMap;
use dx_error::DxError;
use dx_error::ErrorKind;
use dx_process::root_lock::ROOT_LOCK;
use dx_update::discover::Candidate;
use dx_update::discover::Registry;
use dx_update::pins;
use dx_update::policy::automerge;
use dx_update::pr::GroupPlan;
use dx_update::pr::Item;
use dx_update::pr::Scope;
use dx_update::pr::body;
use dx_update::pr::change;
use dx_update::pr::changed_sources;
use dx_update::pr::digest_sources;
use dx_update::pr::leave_out;
use dx_update::pr::left_out;
use dx_update::pr::lock_numstat;
use dx_update::pr::longest_waiting_first;
use std::path::Path;

pub(super) type Git<'input> = dyn Fn(&[&str]) -> Result<String, DxError> + 'input;

pub(super) struct Progress<'run> {
    pub(super) base_check: BaseCheck,
    pub(super) failed: Vec<Candidate>,
    pub(super) outcomes: Vec<Outcome>,
    pub(super) report: &'run dyn Fn(&Outcome),
}

impl<'run> Progress<'run> {
    pub(super) fn new(report: &'run dyn Fn(&Outcome)) -> Self {
        Self {
            base_check: BaseCheck::default(),
            failed: Vec::new(),
            outcomes: Vec::new(),
            report,
        }
    }

    fn start(&mut self, branch: &str) {
        self.failed.clear();
        (self.report)(&Outcome {
            branch: branch.to_owned(),
            result: Ok("started".to_owned()),
        });
    }

    fn end(&mut self, branch: &str, result: Result<String, DxError>) {
        let outcome = Outcome {
            branch: branch.to_owned(),
            result,
        };
        (self.report)(&outcome);
        self.outcomes.push(outcome);
    }

    fn fail(&mut self, branch: &str, candidate: &Candidate, what: &str, error: &DxError) {
        let reason = format!("{} {what}: {}", change(candidate), error.message());
        self.failed.push(candidate.clone());
        self.end(branch, Err(DxError::new(error.kind(), reason)));
    }
}

#[derive(Default)]
pub(super) enum BaseCheck {
    #[default]
    NotRun,
    Fails,
    Passes,
}

impl BaseCheck {
    fn require(&mut self, step: &mut Step<'_>) -> Result<(), DxError> {
        match *self {
            Self::Passes => return Ok(()),
            Self::Fails => return Err(DxError::failure(BASE_FAILS)),
            Self::NotRun => {}
        }
        let checked = step(&["check".to_owned()]);
        match checked {
            Ok(()) => *self = Self::Passes,
            Err(ref error) if error.kind() == ErrorKind::Failure => *self = Self::Fails,
            Err(_) => {}
        }
        checked.map_err(|error| {
            let reason = format!("{BASE_FAILS}: {}", error.message());
            DxError::new(error.kind(), reason)
        })
    }
}

enum Unfinished {
    Check(DxError),
    Refresh(DxError),
}

const BASE_FAILS: &str = "the check fails without the updates";

const HEAD: &str = "HEAD";

const NO_UPDATES_LEFT: &str = "dx update: no updates left for this group.";

pub(super) fn enable_auto_merge(forge: &dyn Forge, number: u64) -> String {
    match forge.set_auto_merge(number, true) {
        Ok(()) => String::new(),
        Err(error) => format!("; auto-merge not enabled: {error} ({AUTO_MERGE_HINT})"),
    }
}

fn disable_auto_merge(forge: &dyn Forge, number: u64) -> Result<(), DxError> {
    forge.set_auto_merge(number, false).map_err(|error| {
        DxError::new(
            error.kind(),
            format!(
                "auto-merge may still be on for #{number}, so it can merge by itself; cannot turn it off: {error}"
            ),
        )
    })
}

pub(super) fn auto_merge_when_checked(
    forge: &dyn Forge,
    number: u64,
    base: &str,
    opened: bool,
) -> Result<String, DxError> {
    let reason = match forge.requires_check(base) {
        Ok(true) => return Ok(enable_auto_merge(forge, number)),
        Ok(false) => format!("{base} requires no check, so the update could merge untested"),
        Err(error) => format!("cannot tell whether {base} requires a check: {error}"),
    };
    if !opened {
        disable_auto_merge(forge, number)
            .map_err(|error| DxError::new(error.kind(), format!("{error}; {reason}")))?;
    }
    Ok(format!("; auto-merge left off: {reason}"))
}

fn clean_head(git: &Git<'_>) -> Result<(String, String), DxError> {
    let status = git(&[
        "status",
        "--porcelain=v2",
        "--branch",
        "--no-ahead-behind",
        "--untracked-files=normal",
    ])?;
    if status.lines().any(|line| !line.starts_with("# ")) {
        return Err(DxError::failure(
            "the working tree has changes; commit or stash them first",
        ));
    }
    let header = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .map(|value| value.trim().to_owned())
            .ok_or_else(|| DxError::failure(format!("git status has no \"{name}\" line: {status}")))
    };
    let base = header("# branch.head ")?;
    if base == "(detached)" {
        return Err(DxError::failure(
            "HEAD is detached; check out a branch first",
        ));
    }
    Ok((header("# branch.oid ")?, base))
}

pub(super) fn publish(
    root: &Path,
    tools: &Tools,
    plans: &[GroupPlan],
    scope: &Scope,
    rules: &Rules<'_>,
    locks: &[String],
    step: &mut Step<'_>,
) -> Result<Vec<Outcome>, DxError> {
    let git = |args: &[&str]| program(&tools.git, root, args);
    let (sha, base) = clean_head(&git)?;
    let open = open_update_prs(tools, &base)?;
    let heads: Vec<String> = open.iter().map(|pr| pr.head.clone()).collect();
    let plans_next = leave_out(plans, &heads);
    let (stale, kept): (Vec<_>, Vec<_>) = open.into_iter().partition(|pr| {
        scope.covers(&pr.head) && !plans_next.iter().any(|group| group.branch == pr.head)
    });
    let closed = close_stale(tools, rules, stale);
    let mut open_count = kept.len();
    let mut progress = Progress::new(rules.report);
    let ordered = if plans_next.len() > 1 {
        longest_waiting_first(plans_next, &last_updates(&git)?, rules.day)
    } else {
        plans_next
    };
    let mut left_base = false;
    for group in &ordered {
        let existing = kept.iter().find(|pr| pr.head == group.branch);
        if existing.is_none() && open_count >= rules.max_prs {
            progress.end(
                &group.branch,
                Ok(format!("skipped: --max-prs={} reached", rules.max_prs)),
            );
            continue;
        }
        if matches!(progress.base_check, BaseCheck::Fails) && !mends_the_base(group, rules) {
            progress.end(&group.branch, Err(DxError::failure(BASE_FAILS)));
            continue;
        }
        let ctx = Target {
            base: &base,
            sha: &sha,
            existing,
            rules,
            locks,
        };
        left_base = true;
        progress.start(&group.branch);
        let result = publish_one(root, tools, group, &ctx, step, &mut progress);
        if existing.is_none()
            && matches!(result, Ok(Some(ref text)) if text.starts_with("opened") || text.starts_with("exported"))
        {
            open_count += 1;
        }
        if !matches!(result, Ok(Some(_))) {
            for args in [&["reset", "--hard", &sha][..], &["clean", "-fd"][..]] {
                if let Err(error) = git(args) {
                    tracing::warn!(%error, ?args, "cannot reset the worktree after a failed group");
                }
            }
        }
        if let Some(told) = result.transpose() {
            progress.end(&group.branch, told);
        }
    }
    if left_base {
        let _unused1 = git(&["checkout", &base])?;
    }
    progress.outcomes.extend(closed);
    Ok(progress.outcomes)
}

fn close_stale(tools: &Tools, rules: &Rules<'_>, stale: Vec<OpenPr>) -> Vec<Outcome> {
    stale
        .into_iter()
        .map(|OpenPr { number, head, .. }| {
            let result = match rules.export {
                Some(ref dir) => export::close(dir, &head, NO_UPDATES_LEFT),
                None => tools
                    .forge
                    .close(number, &head, NO_UPDATES_LEFT)
                    .map(|()| format!("closed #{number}")),
            };
            let outcome = Outcome {
                branch: head,
                result,
            };
            (rules.report)(&outcome);
            outcome
        })
        .collect()
}

fn mends_the_base(group: &GroupPlan, rules: &Rules<'_>) -> bool {
    group.items.iter().any(|item| {
        rules.patches.urgent(&item.candidate) || (rules.fixes_advisory)(&item.candidate)
    })
}

fn last_updates(git: &Git<'_>) -> Result<impl Fn(&GroupPlan) -> Option<i64> + use<>, DxError> {
    let branches = git(&[
        "for-each-ref",
        "--format=%(committerdate:unix) %(refname:lstrip=3)",
        "refs/remotes/origin/dx-update/",
    ])?;
    let merged = git(&[
        "log",
        "--format=%ct %s",
        "--fixed-strings",
        "--grep=Update ",
        "HEAD",
    ])?;
    let mut newest: BTreeMap<String, i64> = BTreeMap::new();
    for line in branches.lines().chain(merged.lines()) {
        let Some((time, name)) = line.split_once(' ') else {
            continue;
        };
        let Ok(time) = time.parse() else {
            continue;
        };
        let name = name.split_once(" (#").map_or(name, |(title, _)| title);
        let known = newest.entry(name.to_owned()).or_insert(time);
        *known = time.max(*known);
    }
    Ok(move |group: &GroupPlan| {
        [&group.branch, &group.title]
            .into_iter()
            .filter_map(|name| newest.get(name).copied())
            .max()
    })
}

pub(super) fn open_update_prs(tools: &Tools, base: &str) -> Result<Vec<OpenPr>, DxError> {
    let mut open = tools.forge.list_open(base)?;
    open.retain(|pr| pr.head.starts_with("dx-update/") && !pr.cross_repository);
    Ok(open)
}

fn shows(pr: &OpenPr, title: &str, text: &str) -> bool {
    pr.title == title && pr.body.lines().eq(text.lines())
}

fn apply_each(
    root: &Path,
    git: &Git<'_>,
    (branch, planned, before): (&str, &[Item], &str),
    patches: &PatchDrops,
    step: &mut Step<'_>,
    progress: &mut Progress<'_>,
) -> Result<Vec<Item>, DxError> {
    let mut items: Vec<Item> = Vec::new();
    let mut index_is_head = before == HEAD;
    let mut staged = true;
    for item in planned {
        if !staged {
            let _staged = git(&["add", "-A"])?;
            staged = true;
            index_is_head = false;
        }
        let ch = &item.candidate;
        let applied = patches.drop_fixed(root, ch).and_then(|()| {
            step(&[
                "update".to_owned(),
                format!("{}:{}", ch.set, ch.package),
                ch.latest.clone(),
                "--apply".to_owned(),
            ])
        });
        if let Err(error) = applied {
            progress.fail(branch, ch, "was not applied", &error);
            let _restored = git(&["checkout", "--", "."])?;
            let _cleaned = git(&["clean", "-fd"])?;
        } else {
            staged = false;
            items.push(item.clone());
        }
    }
    if !items.is_empty() && !index_is_head {
        let _unstaged = git(&["reset", "--quiet"])?;
    }
    Ok(items)
}

pub(super) fn apply_updates(
    root: &Path,
    git: &Git<'_>,
    group: &GroupPlan,
    patches: &PatchDrops,
    step: &mut Step<'_>,
    progress: &mut Progress<'_>,
) -> Result<GroupPlan, DxError> {
    let mut kept: Vec<Item> = Vec::new();
    let mut parts = vec![group.items.clone()];
    let mut restored = Some(HEAD.to_owned());
    while let Some(part) = parts.pop() {
        let before = if let Some(tree) = restored.take() {
            tree
        } else {
            let _staged = git(&["add", "-A"])?;
            git(&["write-tree"])?.trim().to_owned()
        };
        let applied = apply_each(
            root,
            git,
            (&group.branch, &part, &before),
            patches,
            step,
            progress,
        )?;
        if applied.is_empty() {
            restored = Some(before);
            continue;
        }
        let Err(unfinished) = finish(root, &applied, step) else {
            kept.extend(applied);
            continue;
        };
        let _changed = git(&["add", "-A"])?;
        let _restored = git(&["read-tree", "--reset", "-u", &before])?;
        restored = Some(before);
        let (what, error) = match unfinished {
            Unfinished::Check(error) => {
                progress.base_check.require(step)?;
                ("failed the check", error)
            }
            Unfinished::Refresh(error) => ("was not applied", error),
        };
        if let [ref item] = *applied.as_slice() {
            progress.fail(&group.branch, &item.candidate, what, &error);
            continue;
        }
        let (first, second) = applied.split_at(applied.len() / 2);
        parts.extend([second.to_vec(), first.to_vec()]);
    }
    Ok(GroupPlan {
        items: kept,
        ..group.clone()
    })
}

fn finish(root: &Path, items: &[Item], step: &mut Step<'_>) -> Result<(), Unfinished> {
    refresh(root, items, step).map_err(Unfinished::Refresh)?;
    step(&["check".to_owned()]).map_err(Unfinished::Check)
}

fn refresh(root: &Path, items: &[Item], step: &mut Step<'_>) -> Result<(), DxError> {
    let mut edits_module = false;
    let mut bumps_module = false;
    for item in items {
        let registry = builtin_registry(&item.candidate);
        bumps_module |= registry == Some(Registry::Bcr);
        edits_module |= matches!(registry, Some(Registry::Bcr | Registry::Image));
    }
    if edits_module && root.join(ROOT_LOCK).is_file() {
        step(&["lock".to_owned(), "--apply".to_owned()])?;
    }
    if bumps_module && root.join(pins::GENERATED_BUILD).is_file() {
        step(&["run".to_owned(), pins::GENERATED_TARGET.to_owned()])?;
    }
    Ok(())
}

fn commit_all(git: &Git<'_>, group: &GroupPlan) -> Result<(), DxError> {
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

fn refresh_tracking(git: &Git<'_>, branch: &str) -> Result<(), DxError> {
    // Why: Git fails when a named branch is gone from the remote, but not when a pattern matches nothing.
    let refspec = format!("+refs/heads/{branch}*:refs/remotes/origin/{branch}*");
    let _fetched = git(&["fetch", "--prune", "origin", &refspec])?;
    Ok(())
}

fn remote_unchanged(git: &Git<'_>, branch: &str, sha: &str) -> bool {
    let remote = format!("origin/{branch}");
    git(&[
        "rev-parse",
        &format!("{remote}^{{tree}}"),
        "HEAD^{tree}",
        &format!("{remote}^"),
    ])
    .is_ok_and(|found| {
        let found: Vec<&str> = found.lines().map(str::trim).collect();
        matches!(*found.as_slice(), [theirs, ours, parent] if theirs == ours && parent == sha)
    })
}

fn publish_one(
    root: &Path,
    tools: &Tools,
    planned: &GroupPlan,
    target: &Target<'_>,
    step: &mut Step<'_>,
    progress: &mut Progress<'_>,
) -> Result<Option<String>, DxError> {
    let Target {
        base,
        sha,
        existing,
        rules,
        locks,
    } = *target;
    let git = |args: &[&str]| program(&tools.git, root, args);
    let branch = planned.branch.as_str();
    let _unused3 = git(&["checkout", "-B", branch, sha])?;
    let group = apply_updates(root, &git, planned, &rules.patches, step, progress)?;
    if group.items.is_empty() {
        return Ok(None);
    }
    let _unused4 = git(&["add", "-A"])?;
    let numstat = git(&["diff", "--cached", "--numstat", sha])?;
    if numstat.trim().is_empty() {
        return Ok(Some("nothing to change".to_owned()));
    }
    commit_all(&git, &group)?;
    let mut text = body(&group, &lock_numstat(&numstat, locks));
    let moves = moved_locks::moves(root, &git, sha, &rules.sets, &group, &numstat)?;
    text.push_str(&moves.text());
    let merge = automerge(rules.automerge, &group) && moves.allow(rules.automerge);
    let before = |path: &str| git(&["show", &format!("{sha}:{path}")]);
    text.push_str(&changed_sources(&group, root, &before)?);
    text.push_str(&digest_sources(&group, root, rules.fetch)?);
    text.push_str(&left_out(progress.failed.iter()));
    if let Some(ref dir) = rules.export {
        let record = serde_json::json!({
            "body": text,
            "merge": merge,
            "title": group.title,
        });
        return export::update(dir, &git, (branch, sha), &record).map(Some);
    }
    refresh_tracking(&git, branch)?;
    let unchanged = existing.is_some() && remote_unchanged(&git, branch, sha);
    if !unchanged && !push(tools, root, branch)? {
        return Ok(Some(WORKFLOW_SKIP.to_owned()));
    }
    let forge = tools.forge.as_ref();
    let (number, done) = if let Some(pr) = existing {
        let number = pr.number;
        let same_text = shows(pr, &group.title, &text);
        if !unchanged || !same_text {
            forge.edit(number, &group.title, &text)?;
        }
        let done = match (unchanged, same_text) {
            (true, true) => format!("unchanged #{number}"),
            (true, false) => format!("updated the text of #{number}"),
            (false, _) => format!("updated #{number}"),
        };
        (number, done)
    } else {
        let created = forge
                .create(base, branch, &group.title, &text)
                .map_err(|error| {
                    if error.message().contains(ACTIONS_PR_REFUSAL) {
                        DxError::new(error.kind(), format!("{error}\nturn on the repository setting \"Allow GitHub Actions to create and approve pull requests\" (Settings, Actions, General)"))
                    } else {
                        error
                    }
                })?;
        (created.number, format!("opened {}", created.url))
    };
    if merge {
        let note = auto_merge_when_checked(forge, number, base, existing.is_none())
            .map_err(|error| DxError::new(error.kind(), format!("{done}; {error}")))?;
        return Ok(Some(format!("{done}{note}")));
    }
    if existing.is_some() && !unchanged {
        disable_auto_merge(forge, number)
            .map_err(|error| DxError::new(error.kind(), format!("{done}; {error}")))?;
    }
    Ok(Some(done))
}
