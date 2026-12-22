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
use crate::github::Forge;
use crate::github::OpenPr;
use crate::patch_drop::PatchDrops;
use crate::update_outdated::builtin_registry;
use dx_error::DxError;
use dx_process::root_lock::ROOT_LOCK;
use dx_update::discover::Candidate;
use dx_update::discover::Registry;
use dx_update::patch_fix;
use dx_update::pins;
use dx_update::policy::automerge;
use dx_update::pr::GroupPlan;
use dx_update::pr::Item;
use dx_update::pr::Scope;
use dx_update::pr::body;
use dx_update::pr::change;
use dx_update::pr::leave_out;
use dx_update::pr::left_out;
use dx_update::pr::lock_numstat;
use dx_update::pr::uncompared;
use std::fs;
use std::path::Path;

type Git<'input> = dyn Fn(&[&str]) -> Result<String, DxError> + 'input;

pub(super) type Failed = Vec<(Candidate, DxError)>;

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
        let mut failed = Failed::new();
        let result = publish_one(root, tools, group, &ctx, step, &mut failed);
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
        outcomes.extend(failed.into_iter().map(|(_, error)| Outcome {
            branch: group.branch.clone(),
            result: Err(error),
        }));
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

fn apply_each(
    root: &Path,
    git: &Git<'_>,
    group: &GroupPlan,
    patches: &PatchDrops,
    step: &mut Step<'_>,
    failed: &mut Failed,
) -> Result<GroupPlan, DxError> {
    let mut items: Vec<Item> = Vec::new();
    for item in &group.items {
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
            let reason = format!("{} was not applied: {}", change(ch), error.message());
            failed.push((ch.clone(), DxError::new(error.kind(), reason)));
            let _restored = git(&["checkout", "--", "."])?;
            let _cleaned = git(&["clean", "-fd"])?;
        } else {
            let _staged = git(&["add", "-A"])?;
            items.push(item.clone());
        }
    }
    let _unstaged = git(&["reset", "--quiet"])?;
    if items.is_empty()
        && let Some((_, error)) = failed.pop()
    {
        return Err(error);
    }
    Ok(GroupPlan {
        items,
        ..group.clone()
    })
}

pub(super) fn apply_updates(
    root: &Path,
    git: &Git<'_>,
    group: &GroupPlan,
    patches: &PatchDrops,
    step: &mut Step<'_>,
    failed: &mut Failed,
) -> Result<GroupPlan, DxError> {
    let applied = apply_each(root, git, group, patches, step, failed)?;
    let mut sets: Vec<&str> = Vec::new();
    let mut edits_module = false;
    for item in &applied.items {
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
    if applied
        .items
        .iter()
        .any(|item| patches.patched(&item.candidate))
    {
        step(&["run".to_owned(), patch_fix::GENERATED_TARGET.to_owned()])?;
    }
    step(&["check".to_owned()])?;
    Ok(applied)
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

fn quality_lock(root: &Path) -> Result<String, DxError> {
    let path = root.join(pins::QUALITY_LOCK);
    if !path.is_file() {
        return Ok(String::new());
    }
    fs::read_to_string(&path)
        .map_err(|error| DxError::from_io(format!("cannot read {}", pins::QUALITY_LOCK), &error))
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
    text.push_str(&uncompared(&group, &quality_lock(root)?));
    text.push_str(&left_out(skipped));
    refresh_tracking(&git, branch);
    let unchanged = existing.is_some() && remote_unchanged(&git, branch, sha);
    if !unchanged && !push(tools, root, branch)? {
        return Ok(WORKFLOW_SKIP.to_owned());
    }
    let forge = tools.forge.as_ref();
    let (number, done) = match existing {
        Some(number) if unchanged => (number, format!("unchanged #{number}")),
        Some(number) => {
            forge.edit(number, &group.title, &text)?;
            (number, format!("updated #{number}"))
        }
        None => {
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
        }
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
