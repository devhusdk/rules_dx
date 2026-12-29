use crate::update_pr::AUTO_MERGE_HINT;
use crate::update_pr::Outcome;
use crate::update_pr::Rules;
use crate::update_pr::WORKFLOW_SKIP;
use crate::update_pr::command::program;
use crate::update_pr::pull_request::auto_merge_when_checked;
use crate::update_pr::pull_request::publish;
use crate::update_pr::report::report_end;
use crate::update_pr::report::report_outcome;
use crate::update_pr::tests::fixtures::ForgeCall;
use crate::update_pr::tests::fixtures::editing;
use crate::update_pr::tests::fixtures::editing_version;
use crate::update_pr::tests::fixtures::fixture;
use crate::update_pr::tests::fixtures::fixture_at;
use crate::update_pr::tests::fixtures::fixture_failing;
use crate::update_pr::tests::fixtures::fixture_with_hook;
use crate::update_pr::tests::fixtures::no_network;
use crate::update_pr::tests::fixtures::plans;
use crate::update_pr::tests::fixtures::plans_to;
use crate::update_pr::tests::fixtures::rules;
use crate::update_pr::tests::fixtures::scope;
use crate::update_pr::tests::fixtures::set_plans;
use core::cell::RefCell;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::dependency_sets::ResolvedSet;
use dx_error::DxError;
use dx_process::root_lock::ROOT_LOCK;
use dx_testing::cli;
use dx_update::discover::Candidate;
use dx_update::discover::Findings;
use dx_update::discover::Registry;
use dx_update::pins;
use dx_update::policy::Level;
use dx_update::pr::GroupPlan;
use dx_update::pr::Item;
use dx_update::pr::Scope;
use dx_update::pr::body;
use dx_update::pr::plan;
use std::fs;
use std::path::PathBuf;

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
    let group = &plans()[0];
    let created: Vec<ForgeCall> = fx
        .calls()
        .into_iter()
        .filter(|call| matches!(*call, ForgeCall::Create { .. }))
        .collect();
    assert_eq!(
        created,
        [ForgeCall::Create {
            base: "main".to_owned(),
            head: "dx-update/cargo".to_owned(),
            title: group.title.clone(),
            body: body(group, &[(Ecosystem::Cargo.lockfile().to_owned(), 1, 0)]),
        }]
    );
    assert!(fx.merges().is_empty(), "{:?}", fx.calls());
    let pushed = dx_test_git::git_ok(
        &fx.origin,
        &fx.origin,
        &["rev-parse", "--verify", "dx-update/cargo"],
    );
    assert!(!pushed.trim().is_empty(), "expected non-empty");
    assert_eq!(
        dx_test_git::git_ok(&fx.work, &fx.work, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "main"
    );
}

#[test]
fn auto_merge_is_on_only_when_the_base_requires_a_check() {
    let unreadable = Some(("checks", "GitHub answered 403"));
    for (opened, required, fail, merge) in [
        (true, true, None, Some((7u64, true))),
        (true, false, None, None),
        (true, true, unreadable, None),
        (false, true, None, Some((7, true))),
        (false, false, None, Some((7, false))),
        (false, true, unreadable, Some((7, false))),
    ] {
        let fx = fixture_at(PathBuf::new(), PathBuf::new(), "[]", fail);
        fx.requires_check.set(required);
        let note = auto_merge_when_checked(fx.tools.forge.as_ref(), 7, "main", opened)
            .expect("auto-merge");
        let on = required && fail.is_none();
        assert_eq!(note.contains("auto-merge left off"), !on, "{note}");
        if let Some((_, reason)) = fail {
            assert!(note.contains(reason), "{note}");
        }
        let merges: Vec<_> = merge.into_iter().collect();
        assert_eq!(fx.merges(), merges, "{opened} {required} {fail:?}");
        let asked = ForgeCall::RequiresCheck {
            branch: "main".to_owned(),
        };
        assert!(fx.calls().contains(&asked), "{:?}", fx.calls());
    }
}

#[test]
fn every_run_turns_auto_merge_off_on_an_open_pull_request_of_an_unchecked_base() {
    let open = r#"[{"number":7,"headRefName":"dx-update/cargo"}]"#;
    let off = (7u64, false);
    for (listing, runs, merges) in [
        ("[]", &["opened"][..], &[][..]),
        (open, &["updated #7", "unchanged #7"], &[off, off]),
    ] {
        let fx = fixture(listing);
        fx.requires_check.set(false);
        for start in runs {
            let outcomes = publish(
                &fx.work,
                &fx.tools,
                &plans_to("1.0.1"),
                &scope(),
                &rules(),
                &[],
                &mut editing(fx.work.clone(), None),
            )
            .expect("publish");
            let result = outcomes[0].result.clone().expect("published");
            assert!(result.starts_with(start), "{result}");
            assert!(result.contains("auto-merge left off"), "{result}");
        }
        assert_eq!(fx.merges(), merges, "{listing}");
        let asked: Vec<ForgeCall> = fx
            .calls()
            .into_iter()
            .filter(|call| matches!(*call, ForgeCall::RequiresCheck { .. }))
            .collect();
        let on_base = ForgeCall::RequiresCheck {
            branch: "main".to_owned(),
        };
        assert_eq!(asked, vec![on_base; runs.len()], "{listing}");
    }
}

#[test]
fn auto_merge_that_cannot_be_turned_off_fails_the_pull_request() {
    let open = r#"[{"number":7,"headRefName":"dx-update/cargo"}]"#;
    let mut below_level = rules();
    below_level.automerge = None;
    for (rules, required) in [(rules(), false), (below_level, true)] {
        let fx = fixture_failing(open, None, Some(("merge", "GitHub answered 502")));
        fx.requires_check.set(required);
        let outcomes = publish(
            &fx.work,
            &fx.tools,
            &plans_to("1.0.1"),
            &scope(),
            &rules,
            &[],
            &mut editing(fx.work.clone(), None),
        )
        .expect("publish");
        let error = outcomes[0].result.clone().expect_err("still on");
        for part in ["updated #7", "may still be on", "GitHub answered 502"] {
            assert!(error.message().contains(part), "{error}");
        }
        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert_eq!(reported(&mut out, &mut err, &outcomes), 1);
    }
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
fn the_cap_skips_new_groups_only() {
    let fx = fixture("[{\"number\":3,\"headRefName\":\"dx-update/cargo\"}]");
    let mut step = editing(fx.work.clone(), None);
    let rules = Rules {
        automerge: None,
        max_prs: 1,
        ..rules()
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
    assert!(fx.created().is_empty(), "{:?}", fx.calls());
}

#[test]
fn the_cap_ignores_groups_with_nothing_to_change() {
    let fx = fixture("[]");
    let work = fx.work.clone();
    let mut step = move |words: &[String]| {
        let applying = words.contains(&"--apply".to_owned()) && words.len() >= 3;
        if applying && words[1].starts_with("github-actions") {
            fs::write(work.join(Ecosystem::Cargo.lockfile()), "a\nb\n")
                .map_err(|error_value| DxError::from_io(error_value.to_string(), &error_value))?;
        }
        Ok(())
    };
    let rules = Rules {
        automerge: None,
        max_prs: 1,
        ..rules()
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
    let mut step = editing(fx.work.clone(), Some("check"));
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
    assert!(fx.created().is_empty(), "{:?}", fx.calls());
    assert!(fx.edited().is_empty(), "{:?}", fx.calls());
    let remote = dx_test_git::git_ok(&fx.origin, &fx.origin, &["branch", "--list", "dx-update/*"]);
    assert!(remote.trim().is_empty(), "{:?}", remote.trim());
    assert_eq!(
        program(&fx.tools.git, &fx.work, &["status", "--porcelain"])
            .unwrap()
            .trim(),
        ""
    );
    assert_eq!(
        dx_test_git::git_ok(&fx.work, &fx.work, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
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
fn untracked_files_are_refused_even_when_git_status_hides_them() {
    let fx = fixture("[]");
    drop(dx_test_git::git_ok(
        &fx.work,
        &fx.work,
        &["config", "status.showUntrackedFiles", "no"],
    ));
    fs::write(fx.work.join("notes.txt"), "mine\n").expect("write");
    let error = publish(
        &fx.work,
        &fx.tools,
        &plans(),
        &scope(),
        &rules(),
        &[],
        &mut editing(fx.work.clone(), None),
    )
    .err()
    .expect("refused");
    assert!(
        error.message().contains("the working tree has changes"),
        "{error}"
    );
    assert!(fx.calls().is_empty(), "{:?}", fx.calls());
}

#[test]
fn a_detached_head_is_refused() {
    let fx = fixture("[]");
    drop(dx_test_git::git_ok(
        &fx.work,
        &fx.work,
        &["checkout", "--quiet", "--detach"],
    ));
    let error = publish(
        &fx.work,
        &fx.tools,
        &plans(),
        &scope(),
        &rules(),
        &[],
        &mut editing(fx.work.clone(), None),
    )
    .err()
    .expect("no branch to publish from");
    assert!(error.message().contains("HEAD is detached"), "{error}");
}

#[test]
fn a_stale_pull_request_is_closed_and_leaves_its_place_under_the_cap() {
    let fx = fixture(
        "[{\"number\":5,\"headRefName\":\"dx-update/npm\"},{\"number\":8,\"headRefName\":\"dx-update/bazel\"}]",
    );
    let rules = Rules {
        max_prs: 2,
        ..rules()
    };
    let got = publish(
        &fx.work,
        &fx.tools,
        &plans(),
        &scope(),
        &rules,
        &[],
        &mut editing(fx.work.clone(), None),
    )
    .expect("publish");
    assert_eq!(got[0].result, Ok("opened https://example.com/pr/9".into()));
    assert_eq!(got[1].result, Ok("closed #5".into()));
    assert_eq!(fx.closed(), [5]);
    assert_eq!(fx.listed(), ["main"]);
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
fn an_open_pull_request_is_rewritten_only_when_the_base_the_update_or_the_remote_changed() {
    let fx = fixture("[{\"number\":7,\"headRefName\":\"dx-update/cargo\"}]");
    let work = |args: &[&str]| dx_test_git::git_ok(&fx.work, &fx.work, args);
    let origin = |args: &[&str]| dx_test_git::git_ok(&fx.origin, &fx.origin, args);
    let mut step = editing_version(fx.work.clone());
    let mut publish_to = |latest: &str, result: &str| {
        let outcomes = publish(
            &fx.work,
            &fx.tools,
            &plans_to(latest),
            &scope(),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(outcomes[0].result, Ok(result.to_owned()));
        let parent = origin(&["rev-parse", "dx-update/cargo^"]);
        assert_eq!(parent, work(&["rev-parse", "main"]), "{latest}");
        let locked = format!("dx-update/cargo:{}", Ecosystem::Cargo.lockfile());
        assert_eq!(origin(&["show", &locked]), format!("a\n{latest}"));
    };
    publish_to("2.0.0", "updated #7");
    publish_to("2.0.0", "unchanged #7");
    assert_eq!(fx.merges(), [(7, false)]);

    for args in [
        &["commit", "-q", "--allow-empty", "-m", "moved"][..],
        &["push", "-q", "origin", "main"],
    ] {
        drop(work(args));
    }
    publish_to("2.0.0", "updated #7");
    publish_to("2.1.0", "updated #7");
    drop(origin(&["branch", "-D", "dx-update/cargo"]));
    publish_to("2.1.0", "updated #7");

    let edits: Vec<ForgeCall> = fx
        .calls()
        .into_iter()
        .filter(|call| matches!(*call, ForgeCall::Create { .. } | ForgeCall::Edit { .. }))
        .collect();
    let expected = ["2.0.0", "2.0.0", "2.1.0", "2.1.0"].map(|latest| {
        let group = &plans_to(latest)[0];
        ForgeCall::Edit {
            number: 7,
            title: group.title.clone(),
            body: body(group, &[]),
        }
    });
    assert_eq!(edits, expected);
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

fn reported(out: &mut Vec<u8>, err: &mut Vec<u8>, outcomes: &[Outcome]) -> i32 {
    for outcome in outcomes {
        report_outcome(out, err, outcome, false).expect("report");
    }
    report_end(out, err, outcomes, &Findings::default(), false)
}

#[test]
fn an_update_that_fails_is_left_out_and_the_others_are_published() {
    let lock = Ecosystem::Cargo.lockfile();
    let php = "bazel:rules_php 0.1.0 -> 0.2.0";
    let go = "bazel:rules_go 1.0.0 -> 1.1.0";
    let nothing: &[&str] = &[];
    for (failing, published, left, exit) in [
        (nothing, &["rules_go", "rules_php"][..], nothing, 0i32),
        (&["rules_php"], &["rules_go"], &[php], 1i32),
        (&["rules_go"], &["rules_php"], &[go], 1i32),
        (&["rules_php", "rules_go"], nothing, &[php, go], 1i32),
    ] {
        let fx = fixture("[]");
        let work = fx.work.clone();
        let mut step = |words: &[String]| {
            let Some(package) = words.get(1).and_then(|word| word.strip_prefix("bazel:")) else {
                return Ok(());
            };
            let before = fs::read_to_string(work.join(lock)).expect("read");
            fs::write(work.join(lock), format!("{before}{package}\n")).expect("write");
            fs::write(work.join(package), "").expect("write");
            if failing.contains(&package) {
                return Err(DxError::failure("half done"));
            }
            Ok(())
        };
        let outcomes = publish(
            &fx.work,
            &fx.tools,
            &plan(&bazel_items(), &[]),
            &Scope::new(vec!["bazel".into()]),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert_eq!(reported(&mut out, &mut err, &outcomes), exit, "{failing:?}");
        let printed = String::from_utf8(err).expect("utf8");
        for change in [php, go] {
            assert_eq!(
                printed.contains(&format!("{change} was not applied: half done")),
                left.contains(&change),
                "{failing:?}: {printed}"
            );
        }
        let bodies: Vec<String> = fx
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                ForgeCall::Create { body, .. } => Some(body),
                _ => None,
            })
            .collect();
        if published.is_empty() {
            assert!(bodies.is_empty(), "{bodies:?}");
            continue;
        }
        let git = |args: &[&str]| dx_test_git::git_ok(&fx.origin, &fx.origin, args);
        let files = git(&["ls-tree", "--name-only", "dx-update/bazel"]);
        let added: Vec<&str> = files.lines().filter(|&file| file != lock).collect();
        assert_eq!(added, published, "{failing:?}");
        let locked = git(&["show", &format!("dx-update/bazel:{lock}")]);
        let mut rows: Vec<&str> = locked.lines().skip(1).collect();
        rows.sort_unstable();
        assert_eq!(rows, published, "{failing:?}");
        let [ref text] = *bodies.as_slice() else {
            panic!("one pull request, not {bodies:?}");
        };
        let (kept, dropped) = text.split_once("\nLeft out").unwrap_or((text, ""));
        for change in [php, go] {
            assert_eq!(dropped.contains(change), left.contains(&change), "{text}");
            assert_eq!(kept.contains(change), !left.contains(&change), "{text}");
        }
    }
}

#[test]
fn an_update_that_fails_the_check_is_left_out_and_the_others_are_published() {
    let names = ["a", "b", "c", "d", "e"];
    let items: Vec<Item> = names
        .iter()
        .map(|name| {
            let mut item = bazel_items().remove(0);
            (*name).clone_into(&mut item.candidate.package);
            item
        })
        .collect();
    let change = |name: &str| format!("bazel:{name} 0.1.0 -> 0.2.0");
    let lock = Ecosystem::Cargo.lockfile();
    for (failing, unapplied, base_fails) in [
        (&["c"][..], &[][..], false),
        (&["a", "e"], &[], false),
        (&["b"], &["d"], false),
        (&names, &[], false),
        (&["c"], &[], true),
    ] {
        let fx = fixture("[]");
        let work = &fx.work;
        let mut checks = 0_usize;
        let mut step = |words: &[String]| {
            let read = || fs::read_to_string(work.join(lock)).expect("read");
            if words == ["check"] {
                checks += 1;
                let text = read();
                let broken = text.lines().skip(1).any(|row| failing.contains(&row));
                assert_eq!(broken, failing.iter().any(|name| work.join(name).exists()));
                return if broken || base_fails {
                    Err(DxError::failure("broken"))
                } else {
                    Ok(())
                };
            }
            let name = words[1].strip_prefix("bazel:").expect("a package");
            if unapplied.contains(&name) {
                return Err(DxError::failure("half done"));
            }
            fs::write(work.join(lock), format!("{}{name}\n", read())).expect("write");
            fs::write(work.join(name), "").expect("write");
            Ok(())
        };
        let outcomes = publish(
            work,
            &fx.tools,
            &plan(&items, &[]),
            &Scope::new(vec!["bazel".into()]),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let mut errors: Vec<String> = outcomes
            .iter()
            .filter_map(|outcome| Some(outcome.result.as_ref().err()?.message().to_owned()))
            .collect();
        errors.sort();
        if base_fails {
            assert_eq!(errors, ["the check fails without the updates: broken"]);
            assert_eq!(checks, 2);
            assert!(fx.created().is_empty(), "{:?}", fx.calls());
            continue;
        }
        let mut expected: Vec<String> = failing
            .iter()
            .map(|name| format!("{} failed the check: broken", change(name)))
            .collect();
        expected.extend(
            unapplied
                .iter()
                .map(|name| format!("{} was not applied: half done", change(name))),
        );
        expected.sort();
        assert_eq!(errors, expected);
        let kept: Vec<&str> = names
            .into_iter()
            .filter(|name| !failing.contains(name) && !unapplied.contains(name))
            .collect();
        if kept.is_empty() {
            assert!(fx.created().is_empty(), "{:?}", fx.calls());
            continue;
        }
        let git = |args: &[&str]| dx_test_git::git_ok(&fx.origin, &fx.origin, args);
        let files = git(&["ls-tree", "--name-only", "dx-update/bazel"]);
        let added: Vec<&str> = files.lines().filter(|&file| file != lock).collect();
        assert_eq!(added, kept);
        let locked = git(&["show", &format!("dx-update/bazel:{lock}")]);
        assert_eq!(locked.lines().skip(1).collect::<Vec<_>>(), kept);
        let body = fx
            .calls()
            .into_iter()
            .find_map(|call| match call {
                ForgeCall::Create { body, .. } => Some(body),
                _ => None,
            })
            .expect("a pull request");
        let (listed, dropped) = body.split_once("\nLeft out").expect("a left out list");
        for name in names {
            assert_eq!(listed.contains(&change(name)), kept.contains(&name));
            assert_eq!(dropped.contains(&change(name)), !kept.contains(&name));
        }
    }
}

#[test]
fn a_base_that_fails_the_check_is_checked_once_and_stops_the_groups_that_do_not_mend_it() {
    let sets = ["a", "b", "c"];
    for (mending, checked) in [(None, &["a", ""][..]), (Some("b"), &["a", "", "b"])] {
        let fx = fixture("[]");
        let mut checks: Vec<String> = Vec::new();
        let mut step = |words: &[String]| -> Result<(), DxError> {
            if words != ["check"] {
                if let Some((set, _)) = words[1].split_once(':') {
                    fs::write(fx.work.join(set), "new\n").expect("write");
                }
                return Ok(());
            }
            let held = sets.into_iter().find(|set| fx.work.join(set).exists());
            checks.push(held.unwrap_or_default().to_owned());
            if held.is_some() && held == mending {
                Ok(())
            } else {
                Err(DxError::failure("broken"))
            }
        };
        let outcomes = publish(
            &fx.work,
            &fx.tools,
            &set_plans(&sets),
            &Scope::new(sets.map(str::to_owned).to_vec()),
            &Rules {
                fixes_advisory: &|candidate| Some(candidate.set.as_str()) == mending,
                ..rules()
            },
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(checks, checked);
        for (set, outcome) in sets.into_iter().zip(&outcomes) {
            let named = outcome.result.as_ref().is_err_and(|error| {
                error
                    .message()
                    .starts_with("the check fails without the updates")
            });
            assert_eq!(named, Some(set) != mending, "{set}: {:?}", outcome.result);
        }
        let opened: Vec<String> = mending
            .iter()
            .map(|set| format!("dx-update/{set}"))
            .collect();
        assert_eq!(fx.created(), opened);
    }
}

#[test]
fn only_the_planned_updates_reach_the_pushed_lock() {
    let fx = fixture("[]");
    let lock = Ecosystem::Cargo.lockfile();
    let path = fx.work.join(lock);
    let mut step = |words: &[String]| -> Result<(), DxError> {
        let packages: Vec<&str> = words
            .iter()
            .filter_map(|word| word.strip_prefix("cargo"))
            .collect();
        for package in packages {
            let moved = package.strip_prefix(':').unwrap_or("serde\nheld-back");
            let held = fs::read_to_string(&path).expect("lock");
            fs::write(&path, format!("{held}{moved}\n")).expect("write");
        }
        Ok(())
    };
    let outcomes = publish(
        &fx.work,
        &fx.tools,
        &plans(),
        &scope(),
        &rules(),
        &[lock.to_owned()],
        &mut step,
    )
    .expect("publish");
    assert!(outcomes[0].result.is_ok(), "{:?}", outcomes[0].result);
    let pushed = format!("dx-update/cargo:{lock}");
    assert_eq!(
        dx_test_git::git_ok(&fx.origin, &fx.origin, &["show", &pushed]),
        "a\nserde"
    );
}

#[test]
fn a_failed_lock_refresh_runs_no_check() {
    let fx = fixture("[]");
    fs::write(fx.work.join(ROOT_LOCK), "{}\n").expect("write");
    dx_test_git::commit_all(&fx.work, &fx.work, "lock");
    let mut checks = 0_usize;
    let mut step = |words: &[String]| -> Result<(), DxError> {
        checks += usize::from(words == ["check"]);
        if words == ["lock", "--apply"] {
            return Err(DxError::failure("no solution"));
        }
        Ok(())
    };
    let outcomes = publish(
        &fx.work,
        &fx.tools,
        &plan(&bazel_items()[..1], &[]),
        &Scope::new(vec!["bazel".into()]),
        &rules(),
        &[],
        &mut step,
    )
    .expect("publish");
    let error = outcomes[0].result.as_ref().expect_err("a failed refresh");
    assert_eq!(
        error.message(),
        "bazel:rules_php 0.1.0 -> 0.2.0 was not applied: no solution"
    );
    assert_eq!(checks, 0);
}

#[test]
fn an_unchanged_pull_request_still_names_what_is_left_out() {
    let fx = fixture(r#"[{"number":7,"headRefName":"dx-update/bazel"}]"#);
    let items = bazel_items();
    let mut commits = Vec::new();
    for (outdated, result, edits) in [
        (&items[1..], "updated #7", 1),
        (items.as_slice(), "updated the text of #7", 2),
        (items.as_slice(), "unchanged #7", 2),
        (&items[1..], "updated the text of #7", 3),
    ] {
        let mut step = |words: &[String]| {
            if words.contains(&"bazel:rules_php".to_owned()) {
                return Err(DxError::failure("no toolchain"));
            }
            fs::write(fx.work.join("rules_go"), "1.1.0\n").expect("write");
            Ok(())
        };
        let outcomes = publish(
            &fx.work,
            &fx.tools,
            &plan(outdated, &[]),
            &Scope::new(vec!["bazel".into()]),
            &rules(),
            &[],
            &mut step,
        )
        .expect("publish");
        let last = outcomes.last().expect("an outcome");
        assert_eq!(last.result, Ok(result.to_owned()));
        assert_eq!(fx.edited().len(), edits, "{result}");
        let (_, text) = fx.edited().pop().expect("edited");
        assert_eq!(
            text.contains("bazel:rules_php 0.1.0 -> 0.2.0"),
            outdated.len() == 2,
            "{text}"
        );
        let args = ["rev-parse", "dx-update/bazel"];
        commits.push(dx_test_git::git_ok(&fx.origin, &fx.origin, &args));
        commits.dedup();
        assert_eq!(commits.len(), 1, "{result}");
    }
}

#[test]
fn a_tool_that_needs_a_newer_other_tool_is_published_after_it_without_help() {
    let item = |tool: &str| Item {
        candidate: Candidate {
            set: pins::SET.into(),
            package: format!("{tool}.json"),
            current: "1.0.0".into(),
            latest: "2.0.0".into(),
            published: Some("2026-01-01".into()),
            prerelease: false,
            repo: None,
            tags: None,
        },
        registry: Registry::GitHub,
        untagged: false,
    };
    let (hadolint, shellcheck) = (item("hadolint"), item("shellcheck"));
    for (order, runs) in [
        (
            [&hadolint, &shellcheck],
            &[&["hadolint.json", "shellcheck.json"][..]][..],
        ),
        (
            [&shellcheck, &hadolint],
            &[&["hadolint.json"], &["shellcheck.json"]],
        ),
    ] {
        let fx = fixture("[]");
        let git = |args: &[&str]| dx_test_git::git_ok(&fx.work, &fx.work, args);
        let mut outdated: Vec<Item> = order.into_iter().cloned().collect();
        for expected in runs {
            let mut step = |words: &[String]| {
                let Some(file) = words.get(1).and_then(|word| word.strip_prefix("pins:")) else {
                    return Ok(());
                };
                if file == "shellcheck.json" && !fx.work.join("hadolint.json").is_file() {
                    return Err(DxError::failure("hadolint needs ShellCheck <0.12"));
                }
                fs::write(fx.work.join(file), r#"{"cells": {}, "version": "2.0.0"}"#)
                    .expect("write");
                Ok(())
            };
            let _outcomes = publish(
                &fx.work,
                &fx.tools,
                &plan(&outdated, &[]),
                &Scope::new(vec![pins::SET.into()]),
                &rules(),
                &[],
                &mut step,
            )
            .expect("publish");
            let changed = git(&["diff", "--name-only", "main", "dx-update/pins"]);
            assert_eq!(changed.lines().collect::<Vec<_>>(), *expected);
            drop(git(&["merge", "-q", "--ff-only", "dx-update/pins"]));
            outdated.retain(|kept| !expected.contains(&kept.candidate.package.as_str()));
        }
        assert_eq!(outdated, []);
    }
}

#[test]
fn the_digest_sources_of_each_pin_are_named_and_pins_merge_together() {
    let quality = |tool: &str| format!("{}#{tool}", pins::QUALITY_FILE);
    let lua = "lua/pins.json".to_owned();
    let items: Vec<Item> = [
        quality("lychee"),
        quality("ruff"),
        quality("taplo"),
        lua.clone(),
    ]
    .into_iter()
    .map(|package| Item {
        candidate: Candidate {
            set: pins::SET.into(),
            package,
            current: "1.0.0".into(),
            latest: "2.0.0".into(),
            published: Some("2026-01-01".into()),
            prerelease: false,
            repo: None,
            tags: None,
        },
        registry: Registry::GitHub,
        untagged: false,
    })
    .collect();
    let release = "https://github.com/o/r/releases/download/2.0.0";
    let own = "own download compared with nothing";
    let named = [
        format!(
            "- pins:{} 1.0.0 -> 2.0.0: file: linux_x86_64; {own}: windows_x86_64\n",
            quality("lychee")
        ),
        format!(
            "- pins:{} 1.0.0 -> 2.0.0: file: linux_x86_64\n",
            quality("ruff")
        ),
        format!(
            "- pins:{} 1.0.0 -> 2.0.0: {own}: linux_x86_64, windows_x86_64\n",
            quality("taplo")
        ),
        format!(
            "- pins:{lua} 1.0.0 -> 2.0.0: GitHub digest: {release}/a.zip; {own}: {release}/b.zip\n"
        ),
    ];
    let digests = |url: &str| {
        match url {
        "https://api.github.com/repos/o/r/releases/tags/2.0.0" => Ok(
            r#"{"assets": [{"name": "a.zip", "digest": "sha256:aa"}, {"name": "b.zip", "digest": null}]}"#
                .to_owned(),
        ),
        other => no_network(other),
    }
    };
    let changed = format!(
        "source than before:\n\n- pins:{} 1.0.0 -> 2.0.0: linux_x86_64 (sums -> file)\n",
        quality("ruff")
    );
    for (tools, lines) in [
        (items.as_slice(), named.as_slice()),
        (&items[1..2], &named[1..2]),
    ] {
        let fx = fixture("[]");
        let lock = fx.work.join(pins::QUALITY_LOCK);
        let lua_pins = fx.work.join(&lua);
        fs::create_dir_all(lock.parent().expect("parent")).expect("mkdir");
        fs::write(
            &lock,
            r#"{
                "lychee": {
                    "linux_x86_64": {"checksum_source": "file"},
                    "windows_x86_64": {"checksum_source": null}
                },
                "ruff": {"linux_x86_64": {"checksum_source": "sums"}},
                "taplo": {"linux_x86_64": {"checksum_source": null}}
            }"#,
        )
        .expect("write");
        for args in [&["add", "-A"][..], &["commit", "-q", "-m", "lock"]] {
            drop(dx_test_git::git_ok(&fx.work, &fx.work, args));
        }
        let mut step = |_: &[String]| {
            for file in [&lock, &lua_pins] {
                fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
            }
            let cell = |file: &str| serde_json::json!({ "urls": [format!("{release}/{file}")] });
            let cells = serde_json::json!({
                "cells": {
                    "linux_arm64": cell("b.zip"),
                    "linux_x86_64": cell("a.zip"),
                    "macos_arm64": cell("b.zip"),
                },
                "version": "2.0.0",
            });
            fs::write(&lua_pins, cells.to_string()).expect("write");
            fs::write(
                &lock,
                r#"{
                    "lychee": {
                        "linux_x86_64": {"checksum_source": "file"},
                        "windows_x86_64": {"checksum_source": null}
                    },
                    "ruff": {"linux_x86_64": {"checksum_source": "file"}},
                    "taplo": {
                        "linux_x86_64": {"checksum_source": null},
                        "windows_x86_64": {"checksum_source": null}
                    }
                }"#,
            )
            .expect("write");
            Ok(())
        };
        let all = Rules {
            automerge: Some(Level::Major),
            fetch: &digests,
            ..rules()
        };
        let _outcomes = publish(
            &fx.work,
            &fx.tools,
            &plan(tools, &[]),
            &Scope::new(vec![pins::SET.into()]),
            &all,
            &[],
            &mut step,
        )
        .expect("publish");
        assert_eq!(fx.merges(), [(9, true)]);
        let bodies: Vec<String> = fx
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                ForgeCall::Create { body, .. } => Some(body),
                _ => None,
            })
            .collect();
        let [ref text] = *bodies.as_slice() else {
            panic!("one pull request, not {bodies:?}");
        };
        for item in tools {
            let listed = format!("- pins:{} 1.0.0 -> 2.0.0", item.candidate.package);
            assert!(text.contains(&listed), "{text}");
        }
        assert!(text.ends_with(&lines.concat()), "{text}");
        assert!(text.contains(&changed), "{text}");
    }
}

#[test]
fn a_rule_set_minor_and_a_bcr_bump_open_two_pull_requests() {
    let rule_set = plan(&bazel_items()[..1], &["bazel".to_owned()]);
    let fx = fixture("[]");
    let mut step = editing(fx.work.clone(), None);
    let none = Rules {
        automerge: None,
        ..rules()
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
    assert_eq!(fx.created(), ["dx-update/bazel--rules_php"]);
    assert!(fx.merges().is_empty(), "{:?}", fx.calls());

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
    assert_eq!(
        fx_next.edited(),
        [(8, body(&plan(&bazel_items()[1..], &[])[0], &[]))]
    );
    assert!(fx_next.closed().is_empty(), "{:?}", fx_next.calls());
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
    assert_eq!(fx.closed(), [8]);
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
    assert_eq!(fx.created(), ["dx-update/cargo"]);
    let remote = dx_test_git::git_ok(&fx.origin, &fx.origin, &["branch", "--list"]);
    assert!(!remote.contains("github-actions"));
    assert_eq!(
        dx_test_git::git_ok(&fx.work, &fx.work, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "main"
    );
    let mut out = Vec::new();
    assert_eq!(reported(&mut out, &mut Vec::new(), &got), 0i32);
    assert!(
        String::from_utf8_lossy(&out)
            .contains("dx-update/github-actions: skipped: token cannot push workflow files")
    );
}

#[test]
fn starts_failures_and_results_are_reported_when_they_happen() {
    let fx = fixture("[{\"number\":4,\"headRefName\":\"dx-update/npm\"}]");
    let events = RefCell::new(Vec::new());
    let report = |outcome: &Outcome| {
        let text = match outcome.result {
            Ok(ref message) => message.split(' ').next().expect("a word").to_owned(),
            Err(ref error) => error.message().to_owned(),
        };
        events
            .borrow_mut()
            .push(format!("{}: {text}", outcome.branch));
    };
    let rules = Rules {
        report: &report,
        ..rules()
    };
    let mut apply = editing(fx.work.clone(), None);
    let mut step = |words: &[String]| {
        events.borrow_mut().push(words.join(" "));
        if words.get(1).is_some_and(|word| word == "bazel:rules_php") {
            return Err(DxError::failure("half done"));
        }
        apply(words)
    };
    let mut plans = plan(&bazel_items(), &[]);
    plans.extend(two_plans().into_iter().take(1));
    let _outcomes = publish(
        &fx.work,
        &fx.tools,
        &plans,
        &Scope::new(vec!["bazel".into(), "cargo".into(), "npm".into()]),
        &rules,
        &[],
        &mut step,
    )
    .expect("publish");
    let seen = events.into_inner();
    let at = |event: &str| {
        seen.iter()
            .position(|other| other == event)
            .unwrap_or_else(|| panic!("no {event} in {seen:?}"))
    };
    assert_eq!(at("dx-update/npm: closed"), 0, "{seen:?}");
    let start = at("dx-update/bazel: started");
    let failed = at("dx-update/bazel: bazel:rules_php 0.1.0 -> 0.2.0 was not applied: half done");
    let step_failed = at("update bazel:rules_php 0.2.0 --apply");
    let opened = at("dx-update/bazel: opened");
    assert!(start < step_failed, "{seen:?}");
    assert_eq!(failed, step_failed + 1, "{seen:?}");
    assert!(failed < opened, "{seen:?}");
    let next = at("dx-update/cargo: started");
    let next_end = at("dx-update/cargo: opened");
    assert!(next < next_end, "{seen:?}");
    assert!(opened < next || next_end < start, "{seen:?}");
}

#[test]
fn a_failed_fetch_fails_its_group_before_the_push() {
    let fx = fixture("[]");
    let git = |args: &[&str]| dx_test_git::git_ok(&fx.work, &fx.work, args);
    let origin = dx_path::posix(&fx.origin);
    let missing = format!("{origin}-missing");
    let _pushurl = git(&["config", "remote.origin.pushurl", &origin]);
    let mut apply = editing(fx.work.clone(), None);
    let mut step = |words: &[String]| {
        let cargo = git(&["rev-parse", "--abbrev-ref", "HEAD"]).trim() == "dx-update/cargo";
        let url = if cargo { &missing } else { &origin };
        let _url = git(&["config", "remote.origin.url", url]);
        apply(words)
    };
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
    let result = |branch: &str| {
        &got.iter()
            .find(|outcome| outcome.branch == branch)
            .expect("outcome")
            .result
    };
    let failure = result("dx-update/cargo").as_ref().expect_err("a failure");
    assert!(
        failure.message().contains("origin.git-missing"),
        "{failure}"
    );
    let other = result("dx-update/github-actions").as_ref();
    assert!(
        other.is_ok_and(|text| text.starts_with("opened")),
        "{other:?}"
    );
    assert_eq!(fx.created(), ["dx-update/github-actions"]);
    let pushed = dx_test_git::git_ok(&fx.origin, &fx.origin, &["branch", "--list"]);
    assert!(!pushed.contains("dx-update/cargo"), "{pushed}");
}

#[test]
fn other_push_rejections_still_fail() {
    let fx = fixture_with_hook("[]", Some("denied by policy"));
    let mut step = editing(fx.work.clone(), None);
    let got = publish(
        &fx.work,
        &fx.tools,
        &two_plans()[1..],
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
    let failure = failed.result.as_ref().expect_err("expected an error");
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = reported(&mut out, &mut err, &got);
    let err_text = String::from_utf8_lossy(&err);
    assert_eq!(code, 1i32, "{err_text}");
    assert!(
        err_text.contains(&format!(
            "dx: update_pr_failed: dx-update/github-actions: {failure}"
        )),
        "{err_text}"
    );
    assert_eq!(cli::next_steps(&err_text).len(), 1usize, "{err_text}");
}

#[test]
fn a_package_the_lock_tool_also_moved_is_listed_and_counts_for_automerge() {
    let lock = |serde: &str, dependency: &str| {
        let source = "source = \"registry+https://github.com/rust-lang/crates.io-index\"";
        format!(
            "[[package]]\nname = \"serde\"\nversion = \"{serde}\"\n{source}\n\n[[package]]\nname = \"dep\"\nversion = \"{dependency}\"\n{source}\n"
        )
    };
    let group = &plans_to("1.0.1")[0];
    let chosen = group.items[0].candidate.clone();
    for (moved, merges) in [("1.0.1", vec![(9, true)]), ("1.1.0", Vec::new())] {
        let fx = fixture("[]");
        let path = fx.work.join(Ecosystem::Cargo.lockfile());
        fs::write(&path, lock(&chosen.current, "1.0.0")).expect("lock");
        dx_test_git::commit_all(&fx.work, &fx.work, "lock");
        let after = lock(&chosen.latest, moved);
        let mut step = |words: &[String]| -> Result<(), DxError> {
            if words.contains(&"--apply".to_owned()) {
                fs::write(&path, &after).expect("lock");
            }
            Ok(())
        };
        let cargo = Rules {
            sets: vec![ResolvedSet {
                dir: String::new(),
                ecosystem: Ecosystem::Cargo,
                locks: vec![Ecosystem::Cargo.lockfile().to_owned()],
                manifests: Vec::new(),
                name: chosen.set.clone(),
                repository: None,
                unread: None,
            }],
            ..rules()
        };
        let _outcomes = publish(
            &fx.work,
            &fx.tools,
            &plans_to("1.0.1"),
            &scope(),
            &cargo,
            &[Ecosystem::Cargo.lockfile().to_owned()],
            &mut step,
        )
        .expect("publish");
        assert_eq!(fx.merges(), merges);
        let listed = format!("- cargo:dep 1.0.0 -> {moved}\n");
        let bodies = fx.calls().into_iter().filter_map(|call| match call {
            ForgeCall::Create { body, .. } => Some(body),
            _ => None,
        });
        assert!(bodies.into_iter().any(|body| body.contains(&listed)));
    }
}
