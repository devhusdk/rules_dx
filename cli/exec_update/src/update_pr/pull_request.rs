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
use crate::github::Forge;
use crate::github::OpenPr;
use crate::patch_drop::PatchDrops;
use crate::update_outdated::builtin_registry;
use dx_error::DxError;
use dx_process::root_lock::ROOT_LOCK;
use dx_update::discover::Candidate;
use dx_update::discover::Registry;
use dx_update::patch_fix;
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
use std::path::Path;

pub(super) type Git<'input> = dyn Fn(&[&str]) -> Result<String, DxError> + 'input;

pub(super) type Failed = Vec<(Candidate, DxError)>;

const NO_UPDATES_LEFT: &str = "dx update: no updates left for this group.";

pub(super) fn enable_auto_merge(forge: &dyn Forge, number: u64) -> String {
    match forge.set_auto_merge(number, true) {
        Ok(()) => String::new(),
        Err(error) => format!("; auto-merge not enabled: {error} ({AUTO_MERGE_HINT})"),
    }
}

fn disable_auto_merge(forge: &dyn Forge, number: u64) {
    if let Err(error) = forge.set_auto_merge(number, false) {
        tracing::info!(%error, %number, "cannot disable auto-merge");
    }
}

fn auto_merge_when_checked(forge: &dyn Forge, number: u64, base: &str, opened: bool) -> String {
    let reason = match forge.requires_check(base) {
        Ok(true) => return enable_auto_merge(forge, number),
        Ok(false) => format!("{base} requires no check, so the update could merge untested"),
        Err(error) => format!("cannot tell whether {base} requires a check: {error}"),
    };
    if !opened {
        disable_auto_merge(forge, number);
    }
    format!("; auto-merge left off: {reason}")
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
    let open = open_update_prs(tools, &base)?;
    let heads: Vec<String> = open.iter().map(|pr| pr.head.clone()).collect();
    let plans_next = leave_out(plans, &heads);
    let (stale, kept): (Vec<_>, Vec<_>) = open.into_iter().partition(|pr| {
        scope.covers(&pr.head) && !plans_next.iter().any(|group| group.branch == pr.head)
    });
    let mut open_count = kept.len();
    let mut outcomes = Vec::new();
    for group in &plans_next {
        let existing = kept.iter().find(|pr| pr.head == group.branch);
        if existing.is_none() && open_count >= rules.max_prs {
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
        let mut failed = Failed::new();
        let result = publish_one(root, tools, group, &ctx, step, &mut failed);
        if existing.is_none()
            && result
                .as_ref()
                .is_ok_and(|text| text.starts_with("opened") || text.starts_with("exported"))
        {
            open_count += 1;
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
        outcomes.extend(failed.into_iter().map(|(_, error)| Outcome {
            branch: group.branch.clone(),
            result: Err(error),
        }));
    }
    let _unused1 = git(&["checkout", &base])?;
    for OpenPr { number, head, .. } in stale {
        let result = match rules.export {
            Some(ref dir) => export::close(dir, &head, NO_UPDATES_LEFT),
            None => tools
                .forge
                .close(number, &head, NO_UPDATES_LEFT)
                .map(|()| format!("closed #{number}")),
        };
        outcomes.push(Outcome {
            branch: head,
            result,
        });
    }
    Ok(outcomes)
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
    planned: &[Item],
    patches: &PatchDrops,
    step: &mut Step<'_>,
    failed: &mut Failed,
) -> Result<Vec<Item>, DxError> {
    let mut items: Vec<Item> = Vec::new();
    for item in planned {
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
            failed.push(failure(item, "was not applied", &error));
            let _restored = git(&["checkout", "--", "."])?;
            let _cleaned = git(&["clean", "-fd"])?;
        } else {
            let _staged = git(&["add", "-A"])?;
            items.push(item.clone());
        }
    }
    let _unstaged = git(&["reset", "--quiet"])?;
    Ok(items)
}

fn failure(item: &Item, what: &str, error: &DxError) -> (Candidate, DxError) {
    let candidate = item.candidate.clone();
    let reason = format!("{} {what}: {}", change(&candidate), error.message());
    (candidate, DxError::new(error.kind(), reason))
}

pub(super) fn apply_updates(
    root: &Path,
    git: &Git<'_>,
    group: &GroupPlan,
    patches: &PatchDrops,
    step: &mut Step<'_>,
    failed: &mut Failed,
) -> Result<GroupPlan, DxError> {
    let mut kept: Vec<Item> = Vec::new();
    let mut parts = vec![group.items.clone()];
    let mut base_passes = false;
    while let Some(part) = parts.pop() {
        let _staged = git(&["add", "-A"])?;
        let before = git(&["write-tree"])?;
        let applied = apply_each(root, git, &part, patches, step, failed)?;
        if applied.is_empty() {
            continue;
        }
        let Err(error) = finish(root, &applied, patches, step) else {
            kept.extend(applied);
            continue;
        };
        let _changed = git(&["add", "-A"])?;
        let _restored = git(&["read-tree", "--reset", "-u", before.trim()])?;
        if let [ref item] = *applied.as_slice() {
            failed.push(failure(item, "failed the check", &error));
            continue;
        }
        if !base_passes {
            step(&["check".to_owned()]).map_err(|base| {
                let reason = format!("the check fails without the updates: {}", base.message());
                DxError::new(base.kind(), reason)
            })?;
            base_passes = true;
        }
        let (first, second) = applied.split_at(applied.len() / 2);
        parts.extend([second.to_vec(), first.to_vec()]);
    }
    let _unstaged = git(&["reset", "--quiet"])?;
    if kept.is_empty()
        && let Some((_, error)) = failed.pop()
    {
        return Err(error);
    }
    Ok(GroupPlan {
        items: kept,
        ..group.clone()
    })
}

fn finish(
    root: &Path,
    items: &[Item],
    patches: &PatchDrops,
    step: &mut Step<'_>,
) -> Result<(), DxError> {
    let mut sets: Vec<&str> = Vec::new();
    let mut edits_module = false;
    for item in items {
        let ch = &item.candidate;
        match builtin_registry(ch) {
            Some(registry) => {
                edits_module |= matches!(registry, Registry::Bcr | Registry::Image);
            }
            None if sets.contains(&ch.set.as_str()) => {}
            None => sets.push(&ch.set),
        }
    }
    if edits_module && root.join(ROOT_LOCK).is_file() {
        step(&["lock".to_owned()])?;
    }
    for set in sets {
        step(&["update".to_owned(), "--apply".to_owned(), set.to_owned()])?;
    }
    if items.iter().any(|item| patches.patched(&item.candidate)) {
        step(&["run".to_owned(), patch_fix::GENERATED_TARGET.to_owned()])?;
    }
    step(&["check".to_owned()])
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

fn refresh_tracking(git: &Git<'_>, branch: &str) {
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

fn remote_unchanged(git: &Git<'_>, branch: &str, sha: &str) -> bool {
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
    planned: &GroupPlan,
    target: &Target<'_>,
    step: &mut Step<'_>,
    failed: &mut Failed,
) -> Result<String, DxError> {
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
    let group = apply_updates(root, &git, planned, &rules.patches, step, failed)?;
    if git(&["status", "--porcelain"])?.trim().is_empty() {
        return Ok("nothing to change".to_owned());
    }
    let _unused4 = git(&["add", "-A"])?;
    commit_all(&git, &group)?;
    let numstat = git(&["diff", "--numstat", sha, "HEAD"])?;
    let skipped = failed.iter().map(|(candidate, _)| candidate);
    let mut text = body(&group, &lock_numstat(&numstat, locks));
    let before = |path: &str| git(&["show", &format!("{sha}:{path}")]);
    text.push_str(&changed_sources(&group, root, &before)?);
    text.push_str(&digest_sources(&group, root, rules.fetch)?);
    text.push_str(&left_out(skipped));
    if let Some(ref dir) = rules.export {
        let record = serde_json::json!({
            "body": text,
            "merge": automerge(rules.automerge, &group),
            "title": group.title,
        });
        return export::update(dir, &git, (branch, sha), &record);
    }
    refresh_tracking(&git, branch);
    let unchanged = existing.is_some() && remote_unchanged(&git, branch, sha);
    if !unchanged && !push(tools, root, branch)? {
        return Ok(WORKFLOW_SKIP.to_owned());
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
    if automerge(rules.automerge, &group) {
        let note = auto_merge_when_checked(forge, number, base, existing.is_none());
        return Ok(format!("{done}{note}"));
    }
    if existing.is_some() && !unchanged {
        disable_auto_merge(forge, number);
    }
    Ok(done)
}
