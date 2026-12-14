mod baselines;
mod model;
mod observed;
mod scope;
mod shadow;
#[cfg(test)]
mod tests;

use super::execute;
use super::umbrella::lint_commits;
use baselines::Baselines;
use dx_baseline_store::keyed_flags;
use dx_exec_core::common::{
    Env, check_stdout_write, emit_built, emit_event, refusal, resolve_failed, set_field,
};
use dx_output::{FinishedCounts, OutputMode, command_finished, command_started};
use dx_path::posix;
use dx_plan::args::AffectedHandoff;
use dx_plan::args::{Command, Invocation, TagFilter};
use dx_plan::plan::registry;
use dx_plan::resolve::base::{PlanError, affected_base};
use dx_plan::resolve::changed::unverified::{
    COVERAGE_TESTS, FAILED, FORMAT, GENERATE, LINT, RunRecord, TARGETS, TESTS, TYPECHECK,
    Unverified, carried,
};
use dx_plan::resolve::{
    Baseline, BaselineStore as _, Comparison, GraphTiming, QueryRunner, RuleGraph, baseline_id,
    baseline_key, compare, exclude, head_state, package_group_digests, resolve, seed_repos,
};
use dx_process::rc::BazelRcPolicy;
use model::{
    AffectedPlan, BUILD_FILE_NAMES, InjectAffected, LintScope, WHY_LINES_SHOWN, Why, resolving_line,
};
use observed::Observed;
use scope::{Changes, Scoping, plan};
use serde_json::{Value, json};
use shadow::ShadowRelay;
use std::env;
use std::io;
use std::io::Write;
use std::path::Path;

pub(crate) fn no_affected_targets(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> io::Result<()> {
    if output == OutputMode::Json {
        Ok(())
    } else if output == OutputMode::Diff {
        writeln!(err, "no affected targets")
    } else {
        writeln!(out, "no affected targets")
    }
}

fn started_with_plan(
    invocation: &Invocation,
    plan: &AffectedPlan,
) -> Result<Value, dx_output::OutputError> {
    command_started(invocation.command.name(), invocation.started_mode()).map(|mut started| {
        if let Some(map) = started.as_object_mut() {
            drop(map.insert("affected".to_owned(), plan.json(invocation.command)));
        }
        started
    })
}

fn finished_empty(
    invocation: &Invocation,
    plan: &AffectedPlan,
    commits: (Option<String>, &Path),
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let (commits_base, workspace) = commits;
    let lint = invocation.command == Command::Check && !invocation.apply && !invocation.plan_only;
    let json = invocation.output == OutputMode::Json;
    if json {
        if let Err(exit) = emit_built(out, started_with_plan(invocation, plan)) {
            return exit;
        }
    } else if invocation.plan_only {
        if writeln!(err, "no affected targets").is_err() {
            return 1;
        }
    } else if no_affected_targets(invocation.output, out, err).is_err() {
        return 1;
    }
    let mut code = 0i32;
    if let Some(base) = commits_base.filter(|_| lint) {
        match lint_commits(
            &base,
            invocation.command,
            invocation.output,
            workspace,
            out,
            err,
        ) {
            Ok(true) => code = 1i32,
            Ok(false) => {}
            Err(exit) => return exit,
        }
    }
    if json && let Err(exit) = emit_event(out, &command_finished(code, &FinishedCounts::default()))
    {
        return exit;
    }
    code
}

fn report(
    failure: &PlanError,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    match failure {
        PlanError::Git(message) => refusal(output, out, err, message),
        PlanError::Resolve(error) => resolve_failed(output, out, err, error),
    }
}

fn resolve_plan(
    invocation: &Invocation,
    workspace: &Path,
    query_runner: &dyn QueryRunner,
    err: &mut dyn Write,
    text: bool,
) -> Result<(AffectedPlan, Option<Pending>), PlanError> {
    let runs = query_runner.bazel_runs();
    let store = Baselines::new(workspace, invocation);
    let key = baseline_key_of(invocation);
    let stored = store.load(&key).and_then(|blob| {
        blob.map(|blob| Baseline::decode(&blob).map(|base| (baseline_id(&blob), base)))
            .transpose()
    });
    let previous = stored.as_ref().ok().and_then(Option::as_ref);
    let head = head_state(
        workspace,
        query_runner,
        &invocation.bazel_startup_options,
        previous.map(|entry| &entry.1),
    );
    let base = previous.map_or_else(|| "none".to_owned(), |entry| entry.0.clone());
    if text {
        dx_output::write_stderr(err, format_args!("{}\n", resolving_line(&base)));
    }
    let comparison = match (&stored, &head) {
        (Err(error), _) | (_, Err(error)) => Comparison {
            full_run: vec![error.message().to_owned()],
            ..Comparison::default()
        },
        (Ok(None), Ok(_)) => Comparison {
            full_run: vec!["no baseline from an earlier run".to_owned()],
            ..Comparison::default()
        },
        (Ok(Some(entry)), Ok(head)) => compare(&entry.1, head, workspace),
    };
    let graph_key = baseline_key(&[&key, "rule-graph"]);
    let seed = match (&stored, &head) {
        (Ok(Some(entry)), Ok(head)) if comparison.full_run.is_empty() => seed_repos(
            &entry.1.module,
            &head.module,
            &comparison.repos,
            workspace,
            query_runner,
            &invocation.bazel_startup_options,
        ),
        _ => None,
    };
    let offered = match store.load(&graph_key) {
        Ok(graph) => graph,
        Err(error) => {
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx: warning: affected: cannot load the rule graph: {}\n",
                    error.message()
                ),
            );
            None
        }
    };
    if let Some(graph) = offered.clone() {
        query_runner.offer_graph(graph, seed);
    }
    let mut keys = vec![key];
    if invocation.command == Command::Check && invocation.coverage {
        let mut plain = invocation.clone();
        plain.coverage = false;
        keys.push(baseline_key_of(&plain));
    }
    let listed = listed_by(previous.map(|entry| &entry.1), &store, &keys);
    let unchanged = comparison.changes.is_empty()
        && comparison.repos.is_empty()
        && comparison.full_run.is_empty();
    let previous_rules = previous
        .filter(|_| unchanged)
        .and_then(|entry| entry.1.rules.clone());
    let mut plan = plan(
        invocation.command,
        workspace,
        query_runner,
        &invocation.bazel_startup_options,
        &registry::all_aspect_labels(),
        Changes {
            base,
            comparison,
            previous: stored.ok().flatten().map(|entry| entry.1),
        },
        Scoping {
            lint: if invocation.lint_closure {
                LintScope::Dependents
            } else {
                LintScope::DirectUsers
            },
            named: &invocation.targets,
        },
    )?;
    carry(&mut plan, invocation, &listed, workspace, query_runner)?;
    if !invocation.targets.is_empty() && !plan.empty() {
        let scope = resolve(
            &invocation.targets,
            workspace,
            query_runner,
            &invocation.bazel_startup_options,
        )?;
        narrow_to_scope(&mut plan, &scope.targets);
    }
    if invocation.command == Command::Check && !plan.empty() {
        split_tests(
            &mut plan,
            invocation,
            workspace,
            query_runner,
            &TagFilter::from_options(invocation.raw_bazel_options()),
        )?;
    }
    plan.queried_bazel = query_runner.bazel_runs() != runs;
    if text && let Some(timing) = query_runner.graph_timing() {
        dx_output::write_stderr(err, format_args!("{}\n", timing_line(&timing)));
    }
    let pending = head.ok().map(|mut head| {
        let startup = &invocation.bazel_startup_options;
        head.rules = match plan.graph.as_ref() {
            _ if invocation.plan_only => None,
            Some(graph) => Some(graph.rule_digests()),
            None => previous_rules.or_else(|| {
                RuleGraph::load(workspace, query_runner, startup)
                    .ok()
                    .map(|graph| graph.rule_digests())
            }),
        }
        .map(|mut rules| {
            if rules.package_groups.is_none() {
                rules.package_groups = package_group_digests(workspace, query_runner, startup).ok();
            }
            rules
        });
        head
    });
    if let Some(graph) = query_runner
        .served_graph()
        .filter(|graph| offered.as_ref() != Some(graph))
    {
        save_graph(&store, &keys, &graph, err);
    }
    let selected = selected_by(invocation.command, &plan);
    Ok((
        plan,
        pending.map(|saved| Pending {
            head: saved,
            keys,
            selected,
            store,
        }),
    ))
}

fn listed_by(previous: Option<&Baseline>, store: &Baselines, keys: &[String]) -> Unverified {
    let mut listed = previous
        .map(|base| base.unverified.clone())
        .unwrap_or_default();
    for key in keys.iter().skip(1) {
        let other = store
            .load(key)
            .ok()
            .flatten()
            .and_then(|blob| Baseline::decode(&blob).ok());
        for (category, labels) in other.into_iter().flat_map(|base| base.unverified) {
            listed.entry(category).or_default().extend(labels);
        }
    }
    listed
}

fn carry(
    plan: &mut AffectedPlan,
    invocation: &Invocation,
    listed: &Unverified,
    workspace: &Path,
    runner: &dyn QueryRunner,
) -> Result<(), PlanError> {
    if listed.is_empty() {
        return Ok(());
    }
    let graph = match plan.graph.take() {
        Some(graph) => graph,
        None => RuleGraph::load(workspace, runner, &invocation.bazel_startup_options)?,
    };
    let check = invocation.command == Command::Check;
    let kept = carried(listed, |category, label| {
        if category == GENERATE || invocation.command == Command::Generate {
            package_dir(label).is_some_and(|dir| workspace.join(dir).is_dir())
        } else {
            graph.still_selects(label)
        }
    });
    for (category, labels) in &kept {
        for label in labels {
            if !plan.targets.contains(label) {
                plan.why.push(Why {
                    cause: None,
                    chain: vec![label.clone()],
                    reason: "not verified by the run that saved the baseline".to_owned(),
                    target: label.clone(),
                });
                plan.targets.push(label.clone());
            }
        }
        if !check {
            continue;
        }
        match category.as_str() {
            TESTS | COVERAGE_TESTS => plan.tests.extend(labels.iter().cloned()),
            FORMAT => plan.format.extend(labels.iter().cloned()),
            LINT => plan.lint.extend(labels.iter().cloned()),
            TYPECHECK => plan.typecheck.extend(labels.iter().cloned()),
            GENERATE => plan.generate.extend(labels.iter().cloned()),
            FAILED => {
                let checked = graph.checked(labels.clone());
                plan.format.extend(checked.iter().cloned());
                plan.lint.extend(checked.iter().cloned());
                plan.typecheck.extend(checked);
                plan.tests.extend(graph.tests_of(labels));
            }
            _ => {}
        }
    }
    for bucket in [
        &mut plan.targets,
        &mut plan.tests,
        &mut plan.format,
        &mut plan.lint,
        &mut plan.typecheck,
        &mut plan.generate,
    ] {
        bucket.sort();
        bucket.dedup();
    }
    plan.graph = Some(graph);
    Ok(())
}

fn package_dir(label: &str) -> Option<&str> {
    let rest = label.strip_prefix("//")?;
    let package = rest.split_once(':').map_or(rest, |(package, _)| package);
    Some(
        package
            .strip_suffix("...")
            .map_or(package, |root| root.trim_end_matches('/')),
    )
}

fn selected_by(command: Command, plan: &AffectedPlan) -> Unverified {
    let categories: Vec<(&str, &[String])> = if command == Command::Check {
        vec![
            (TESTS, &plan.tests),
            (
                COVERAGE_TESTS,
                plan.coverage_tests.as_deref().unwrap_or_default(),
            ),
            (FORMAT, &plan.format),
            (LINT, &plan.lint),
            (TYPECHECK, &plan.typecheck),
            (GENERATE, &plan.generate),
        ]
    } else {
        vec![(TARGETS, &plan.targets)]
    };
    categories
        .into_iter()
        .filter(|(_, labels)| !labels.is_empty())
        .map(|(category, labels)| (category.to_owned(), labels.to_vec()))
        .collect()
}

fn timing_line(timing: &GraphTiming) -> String {
    format!(
        "dx: affected: rule graph query took {:.1}s; fetched for {} targets that use unfetched repos, {} repos left unfetched, {:.1}s in {} queries for the labels their definitions name",
        timing.query.as_secs_f64(),
        timing.fetched,
        timing.unfetched,
        timing.closure.as_secs_f64(),
        timing.rounds
    )
}

fn save_graph(store: &Baselines, keys: &[String], graph: &[u8], err: &mut dyn Write) {
    for key in keys {
        if let Err(error) = store.save(&baseline_key(&[key, "rule-graph"]), graph) {
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx: warning: affected: cannot save the rule graph: {}\n",
                    error.message()
                ),
            );
        }
    }
}

struct Pending {
    head: Baseline,
    keys: Vec<String>,
    selected: Unverified,
    store: Baselines,
}

fn rc_verb(command: Command) -> &'static str {
    match command {
        Command::Coverage => "coverage",
        Command::Test => "test",
        _ => "build",
    }
}

fn baseline_key_of(invocation: &Invocation) -> String {
    baseline_key_with(invocation, dx_process::rc::current())
}

fn baseline_key_with(invocation: &Invocation, policy: &BazelRcPolicy) -> String {
    let options = policy.command_options(rc_verb(invocation.command), &invocation.bazel_options);
    let keyed: Vec<String> = keyed_flags(&options)
        .into_iter()
        .flat_map(|(name, value)| [format!("--{name}"), value.unwrap_or_default()])
        .collect();
    let flags = format!(
        "apply={} coverage={} debug={} release={} lint_closure={}",
        invocation.apply,
        invocation.coverage,
        invocation.debug,
        invocation.release,
        invocation.lint_closure
    );
    let mut parts = vec![
        invocation.command.name(),
        env::consts::OS,
        env::consts::ARCH,
        flags.as_str(),
    ];
    parts.extend(invocation.targets.iter().map(String::as_str));
    parts.push("--");
    parts.extend(invocation.bazel_startup_options.iter().map(String::as_str));
    parts.push("--");
    parts.extend(keyed.iter().map(String::as_str));
    baseline_key(&parts)
}

fn save_baseline(code: i32, pending: Option<Pending>, record: &RunRecord, err: &mut dyn Write) {
    let Some(mut pending) = pending else {
        return;
    };
    pending.head.unverified = record.unverified(&pending.selected, code);
    let blob = pending.head.encode();
    for key in &pending.keys {
        if let Err(error) = pending.store.save(key, &blob) {
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx: warning: affected: cannot save the baseline: {}\n",
                    error.message()
                ),
            );
        }
    }
}

fn split_tests(
    plan: &mut AffectedPlan,
    invocation: &Invocation,
    workspace: &Path,
    runner: &dyn QueryRunner,
    filter: &TagFilter,
) -> Result<(), PlanError> {
    if invocation.coverage && !plan.tests.is_empty() {
        let graph = match plan.graph.take() {
            Some(graph) => graph,
            None => RuleGraph::load(workspace, runner, &invocation.bazel_startup_options)?,
        };
        let (coverage, uncovered) = graph.coverage_split(&plan.tests);
        plan.coverage_tests = Some(coverage);
        plan.tests = uncovered;
        plan.graph = Some(graph);
    }
    if let Some(graph) = plan.graph.as_ref() {
        if !graph.admits_any(&plan.tests, filter) {
            plan.tests.clear();
        }
        if let Some(coverage) = plan
            .coverage_tests
            .as_mut()
            .filter(|coverage| !graph.admits_any(coverage, filter))
        {
            coverage.clear();
        }
    }
    Ok(())
}

fn narrow_to_scope(plan: &mut AffectedPlan, scope: &[String]) {
    plan.targets = exclude::within(&plan.targets, scope);
    plan.whole_repo &= scope == ["//..."];
    plan.tests = exclude::within(&plan.tests, scope);
    plan.format = exclude::within(&plan.format, scope);
    plan.lint = exclude::within(&plan.lint, scope);
    plan.typecheck = exclude::within(&plan.typecheck, scope);
    plan.generate = dx_plan::plan::generate_package_scope_within(&plan.generate, scope);
}

fn scope_handoff(
    next: &mut Invocation,
    plan: &AffectedPlan,
    commits_base: Option<String>,
    workspace: &Path,
) {
    next.targets.clone_from(&plan.targets);
    next.affected_handoff = Some(AffectedHandoff {
        base: commits_base,
        coverage_tests: plan.coverage_tests.clone().unwrap_or_default(),
        format: plan.format.clone(),
        generate: plan.generate.clone(),
        lint: plan.lint.clone(),
        tests: plan.tests.clone(),
        typecheck: plan.typecheck.clone(),
        writable: Some(writable_paths(workspace, &plan.changed_files)),
    });
    if plan.whole_repo {
        next.discard_analysis_state();
    }
}

pub(crate) fn writable_paths(workspace: &Path, changed_files: &[String]) -> Vec<String> {
    let mut paths = changed_files.to_vec();
    for file in changed_files {
        if workspace.join(file).is_dir() {
            continue;
        }
        let mut dir = Path::new(file).parent();
        while let Some(path) = dir {
            let build = BUILD_FILE_NAMES
                .iter()
                .map(|name| path.join(name))
                .find(|candidate| workspace.join(candidate).is_file());
            if let Some(found) = build {
                paths.push(posix(&found));
                break;
            }
            dir = path.parent();
        }
    }
    paths.sort();
    paths.dedup();
    paths
}

fn list_plan(invocation: &Invocation, plan: &AffectedPlan, out: &mut dyn Write) -> i32 {
    if invocation.output == OutputMode::Json {
        if let Err(exit) = emit_built(out, started_with_plan(invocation, plan)) {
            return exit;
        }
        if let Err(exit) = emit_event(out, &command_finished(0, &FinishedCounts::default())) {
            return exit;
        }
        return 0;
    }
    let listing = plan.targets.iter().fold(String::new(), |mut text, label| {
        text.push_str(label);
        text.push('\n');
        text
    });
    match check_stdout_write(out.write_all(listing.as_bytes())) {
        Ok(()) => 0,
        Err(exit) => exit,
    }
}

pub(crate) fn execute_affected(invocation: &Invocation, env: Env<'_>) -> i32 {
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
    let text = !invocation.quiet && matches!(invocation.output, OutputMode::Text { quiet: _quiet });
    let (plan, pending) = match resolve_plan(invocation, workspace, query_runner, err, text) {
        Ok(resolved) => resolved,
        Err(failure) => return report(&failure, invocation.output, out, err),
    };
    if invocation.shadow {
        if text {
            announce(&plan, err);
        }
        let mut next = invocation.clone();
        next.affected = false;
        next.shadow = false;
        widen_shadow_scope(&mut next);
        let (code, record) = if invocation.output == OutputMode::Json {
            let mut affected = plan.json(invocation.command);
            set_field(&mut affected, "shadow", json!(true));
            let mut observed = Observed::new(out);
            let mut relay = ShadowRelay::new(&mut observed, &plan, affected);
            let code = execute(
                &next,
                Env {
                    workspace,
                    runner,
                    query_runner,
                    temp_dir,
                    pid,
                    nonce,
                    out: &mut relay,
                    err: &mut *err,
                    ci,
                    audit_today,
                    actions,
                    proc_root,
                    edit_commit_json,
                },
            );
            let code = exit_after_finish(code, relay.finish());
            (code, observed.into_record())
        } else {
            let code = execute(
                &next,
                Env {
                    workspace,
                    runner,
                    query_runner,
                    temp_dir,
                    pid,
                    nonce,
                    out,
                    err: &mut *err,
                    ci,
                    audit_today,
                    actions,
                    proc_root,
                    edit_commit_json,
                },
            );
            (code, RunRecord::default())
        };
        save_baseline(code, pending, &record, err);
        return code;
    }
    let commits_base = (invocation.command == Command::Check)
        .then(|| affected_base(workspace, query_runner).ok())
        .flatten();
    if plan.empty() {
        let code = finished_empty(invocation, &plan, (commits_base, workspace), out, err);
        if !invocation.plan_only {
            save_baseline(code, pending, &RunRecord::default(), err);
        }
        return code;
    }
    if text {
        announce(&plan, err);
    }
    if invocation.plan_only {
        return list_plan(invocation, &plan, out);
    }
    let mut next = invocation.clone();
    next.affected = false;
    if invocation.command == Command::Deploy {
        let mut code = 0i32;
        let mut record = RunRecord::default();
        for label in &plan.targets {
            next.targets = vec![label.clone()];
            let env_2 = Env {
                workspace,
                runner,
                query_runner,
                temp_dir,
                pid,
                nonce,
                out: &mut *out,
                err: &mut *err,
                ci,
                audit_today,
                actions,
                proc_root,
                edit_commit_json,
            };
            let step = execute(&next, env_2);
            if step == 0i32 {
                record.verify(label);
            } else if code == 0i32 {
                code = step;
            }
        }
        save_baseline(code, pending, &record, err);
        return code;
    }
    scope_handoff(&mut next, &plan, commits_base, workspace);
    if invocation.output != OutputMode::Json {
        let code = execute(
            &next,
            Env {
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
            },
        );
        save_baseline(code, pending, &RunRecord::default(), err);
        return code;
    }
    let mut observed = Observed::new(out);
    let mut injector = InjectAffected::new(&mut observed, plan.json(invocation.command));
    let code = execute(
        &next,
        Env {
            workspace,
            runner,
            query_runner,
            temp_dir,
            pid,
            nonce,
            out: &mut injector,
            err,
            ci,
            audit_today,
            actions,
            proc_root,
            edit_commit_json,
        },
    );
    let code = exit_after_finish(code, injector.finish());
    save_baseline(code, pending, &observed.into_record(), err);
    code
}

fn widen_shadow_scope(next: &mut Invocation) {
    if next.coverage && next.targets.is_empty() {
        next.targets = vec!["//...".to_owned()];
    }
}

fn announce(plan: &AffectedPlan, err: &mut dyn Write) {
    dx_output::write_stderr(err, format_args!("{}\n", plan.summary()));
    if let Some(warning) = plan.skipped_warning() {
        dx_output::write_stderr(err, format_args!("{warning}\n"));
    }
    for entry in plan.why.iter().take(WHY_LINES_SHOWN) {
        dx_output::write_stderr(err, format_args!("{}\n", entry.line()));
    }
    if let Some(more) = plan
        .why
        .len()
        .checked_sub(WHY_LINES_SHOWN)
        .filter(|more| *more > 0)
    {
        dx_output::write_stderr(
            err,
            format_args!("dx: affected: and {more} more targets (--output=json lists every why)\n"),
        );
    }
}

fn exit_after_finish(code: i32, finished: io::Result<()>) -> i32 {
    if code != 0i32 {
        return code;
    }
    match check_stdout_write(finished) {
        Ok(()) => 0,
        Err(exit) => exit,
    }
}
