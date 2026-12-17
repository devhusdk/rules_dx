mod baselines;
mod graph_store;
mod model;
mod observed;
mod scope;
#[cfg(test)]
mod tests;
mod verified;

use super::execute;
use super::umbrella::{heap_keeps_analysis, lint_commits};
use alloc::rc::Rc;
use baselines::{BAZEL_VERSION_ENV, Baselines};
use core::cell::{OnceCell, RefCell};
use dx_baseline_store::{env_digest, inherited_env, keyed_flags, reruns_every_test};
use dx_exec_core::common::{
    ActionTally, Env, check_stdout_write, emit_built, emit_event, refusal, resolve_failed,
};
use dx_output::{FinishedCounts, OutputMode, command_finished, command_started};
use dx_path::posix;
use dx_plan::args::AffectedHandoff;
use dx_plan::args::{Command, Invocation, TagFilter};
use dx_plan::plan::{registry, without_quality_set};
use dx_plan::resolve::base::{PlanError, affected_base};
use dx_plan::resolve::changed::unverified::{
    COVERAGE_TESTS, FAILED, FORMAT, GENERATE, LINT, RunRecord, TARGETS, TESTS, TYPECHECK,
    Unverified, carried,
};
use dx_plan::resolve::wrapper_probe::{POISON, probe_wrapper};
use dx_plan::resolve::{
    Baseline, BaselineStore as _, Comparison, GraphTiming, ModuleInputCache, QueryRunner, RcScope,
    RuleGraph, baseline_id, baseline_key, compare, exclude, head_state, package_group_digests,
    resolve, seed_repos,
};
use dx_process::rc::BazelRcPolicy;
use model::{
    AffectedPlan, BUILD_FILE_NAMES, InjectAffected, LintScope, WHY_LINES_SHOWN, Why,
    resolving_line, tests_only,
};
use observed::{Observed, Shared};
use scope::{Changes, Scoping, plan};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::env;
use std::io;
use std::io::Write;
use std::path::Path;
use verified::Verified;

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
    let store = Rc::new(Baselines::new(workspace, invocation));
    let key = baseline_key_of(invocation);
    let loaded = store.load_with_origin(&key);
    let stored_locally = matches!(loaded, Ok(Some(ref entry)) if entry.local);
    let stored = loaded.and_then(|loaded| {
        loaded
            .map(|entry| Baseline::decode(&entry.blob).map(|base| (baseline_id(&entry.blob), base)))
            .transpose()
    });
    let previous = stored.as_ref().ok().and_then(Option::as_ref);
    let module_inputs = ModuleInputCache::new(workspace);
    let verbs = probed_verbs(invocation);
    let mut head = head_state(
        workspace,
        query_runner,
        &invocation.bazel_startup_options,
        previous.map(|entry| &entry.1),
        &module_inputs,
        RcScope::new(&invocation.bazel_options, verbs.contains(&"coverage")),
    );
    let probed = probe_wrapper(
        workspace,
        query_runner,
        &invocation.bazel_startup_options,
        &verbs,
    );
    if let (Ok(head), Some(probed)) = (head.as_mut(), probed.as_ref()) {
        head.rc.options.clone_from(&probed.options);
    }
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
        (Ok(Some(entry)), Ok(head)) => compare(&entry.1, head, workspace, &module_inputs),
    };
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
    let unloaded = Rc::new(OnceCell::new());
    query_runner.offer_graph(
        graph_store::loader(Rc::clone(&store), &key, &unloaded),
        seed,
    );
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
            module_inputs,
            previous: previous.map(|entry| &entry.1),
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
    let client = client_env();
    let saved_rules = previous.and_then(|entry| entry.1.rules.as_ref());
    let reruns = saved_rules
        .map(|rules| rules.reruns(&client))
        .unwrap_or_default();
    let every = every_test_reason(invocation, dx_process::rc::current());
    rerun(
        &mut plan,
        invocation,
        Reruns {
            every,
            manual: saved_rules.map(|rules| &rules.manual),
            tests: reruns,
        },
        unchanged,
        workspace,
        query_runner,
    )?;
    if !invocation.targets.is_empty() && !plan.empty() {
        let scope = resolve(
            &invocation.targets,
            workspace,
            query_runner,
            &invocation.bazel_startup_options,
        )?;
        let mut within = scope.targets;
        if let Some(graph) = plan.graph.as_ref() {
            within.extend(graph.named(&invocation.targets));
        }
        narrow_to_scope(&mut plan, &within);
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
            rules.with_env(&client)
        });
        head
    });
    if let Some(message) = unloaded.get() {
        dx_output::write_stderr(
            err,
            format_args!("dx: warning: affected: cannot load the rule graph: {message}\n"),
        );
    }
    graph_store::save_served(&*store, &keys, query_runner.served_graph(), err);
    let selected = selected_by(invocation.command, &plan);
    Ok((
        plan,
        pending.map(|saved| Pending {
            added: probed.map(|probed| probed.added),
            head: saved,
            keys,
            saved_locally: stored
                .ok()
                .flatten()
                .filter(|_| stored_locally)
                .map(|entry| entry.1),
            selected,
            store,
            written: None,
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
    let mut present: HashSet<String> = plan.targets.iter().cloned().collect();
    for (category, labels) in &kept {
        for label in labels {
            if present.insert(label.clone()) {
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
            FORMAT => add_to_scope(&mut plan.format, labels),
            LINT => add_to_scope(&mut plan.lint, labels),
            TYPECHECK => add_to_scope(&mut plan.typecheck, labels),
            GENERATE => add_to_scope(&mut plan.generate, labels),
            FAILED => {
                let checked = graph.checked(labels.clone());
                add_to_scope(&mut plan.format, &checked);
                add_to_scope(&mut plan.lint, &checked);
                add_to_scope(&mut plan.typecheck, &checked);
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

struct Reruns<'saved> {
    every: Option<&'static str>,
    manual: Option<&'saved BTreeSet<String>>,
    tests: BTreeMap<String, String>,
}

fn client_env() -> BTreeMap<String, String> {
    env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

fn rerun(
    plan: &mut AffectedPlan,
    invocation: &Invocation,
    reruns: Reruns<'_>,
    unchanged: bool,
    workspace: &Path,
    runner: &dyn QueryRunner,
) -> Result<(), PlanError> {
    let check = invocation.command == Command::Check;
    let Reruns {
        every,
        manual,
        mut tests,
    } = reruns;
    if (tests.is_empty() && every.is_none())
        || plan.whole_repo
        || !(check || tests_only(invocation.command))
    {
        return Ok(());
    }
    let graph = match plan.graph.take() {
        Some(graph) => Some(graph),
        None if unchanged && every.is_none() && invocation.targets.is_empty() => None,
        None => Some(RuleGraph::load(
            workspace,
            runner,
            &invocation.bazel_startup_options,
        )?),
    };
    if let (Some(reason), Some(loaded)) = (every, graph.as_ref()) {
        for test in loaded.tests() {
            let _kept = tests.entry(test).or_insert_with(|| reason.to_owned());
        }
    }
    let excludes = exclude::load(workspace)?;
    let mut present: HashSet<String> = plan.targets.iter().cloned().collect();
    let named = graph
        .as_ref()
        .map(|graph| graph.named(&invocation.targets))
        .unwrap_or_default();
    for (test, reason) in tests {
        let gone = match graph.as_ref() {
            Some(graph) => !graph.still_runs(&test, &named),
            None => manual.is_some_and(|manual| manual.contains(&test)),
        };
        if gone || exclude::covered(&excludes, &test) {
            continue;
        }
        if present.insert(test.clone()) {
            plan.why.push(Why {
                cause: None,
                chain: vec![test.clone()],
                reason,
                target: test.clone(),
            });
            plan.targets.push(test.clone());
        }
        if check {
            plan.tests.push(test);
        }
    }
    for bucket in [&mut plan.targets, &mut plan.tests] {
        bucket.sort();
        bucket.dedup();
    }
    plan.graph = graph;
    Ok(())
}

fn add_to_scope(scope: &mut Vec<String>, labels: &[String]) {
    if !scope.iter().any(|pattern| pattern == "//...") {
        scope.extend(labels.iter().cloned());
    }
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

struct Pending {
    added: Option<BTreeMap<String, String>>,
    head: Baseline,
    keys: Vec<String>,
    saved_locally: Option<Baseline>,
    selected: Unverified,
    store: Rc<Baselines>,
    written: Option<Unverified>,
}

fn probed_verbs(invocation: &Invocation) -> Vec<&'static str> {
    let mut verbs = match invocation.command {
        Command::Test => vec!["test"],
        Command::Coverage => vec!["coverage"],
        Command::Fetch if invocation.vendor.is_some() => vec!["vendor"],
        Command::Fetch => vec!["fetch"],
        Command::Deploy => vec!["build", "run"],
        Command::Generate => vec!["run"],
        Command::Check => vec!["run", "build", "test"],
        _ => vec!["build"],
    };
    if invocation.coverage && !verbs.contains(&"coverage") {
        verbs.push("coverage");
    }
    verbs
}

fn rc_verb(command: Command) -> &'static str {
    match command {
        Command::Coverage => "coverage",
        Command::Test => "test",
        _ => "build",
    }
}

fn baseline_key_of(invocation: &Invocation) -> String {
    baseline_key_with(invocation, dx_process::rc::current(), &|name| {
        env::var(name).ok()
    })
}

fn effective_options(invocation: &Invocation, policy: &BazelRcPolicy, verb: &str) -> Vec<String> {
    policy.command_options(verb, &without_quality_set(&invocation.bazel_options))
}

fn test_verb(invocation: &Invocation) -> &'static str {
    if invocation.coverage || invocation.command == Command::Coverage {
        "coverage"
    } else {
        "test"
    }
}

fn every_test_reason(invocation: &Invocation, policy: &BazelRcPolicy) -> Option<&'static str> {
    reruns_every_test(&effective_options(
        invocation,
        policy,
        test_verb(invocation),
    ))
}

fn env_verb(invocation: &Invocation) -> &'static str {
    if invocation.command == Command::Check || tests_only(invocation.command) {
        test_verb(invocation)
    } else {
        rc_verb(invocation.command)
    }
}

fn baseline_key_with(
    invocation: &Invocation,
    policy: &BazelRcPolicy,
    get: &dyn Fn(&str) -> Option<String>,
) -> String {
    let options = effective_options(invocation, policy, rc_verb(invocation.command));
    let keyed: Vec<String> = keyed_flags(&options)
        .into_iter()
        .flat_map(|(name, value)| [format!("--{name}"), value.unwrap_or_default()])
        .collect();
    let inherited: Vec<String> = inherited_env(
        &effective_options(invocation, policy, env_verb(invocation)),
        get,
    )
    .into_iter()
    .chain([(
        BAZEL_VERSION_ENV.to_owned(),
        env_digest(get(BAZEL_VERSION_ENV).as_deref()),
    )])
    .map(|(name, digest)| format!("{name}={digest}"))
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
    parts.push("--");
    parts.extend(inherited.iter().map(String::as_str));
    baseline_key(&parts)
}

fn save_baseline(code: i32, pending: Option<Pending>, record: &RunRecord, err: &mut dyn Write) {
    if let Some(mut pending) = pending {
        let unverified = record.unverified(&pending.selected, code);
        let _saved = write_baseline(&mut pending, unverified, err);
    }
}

fn write_baseline(pending: &mut Pending, unverified: Unverified, err: &mut dyn Write) -> bool {
    if pending.written.as_ref() == Some(&unverified) {
        return true;
    }
    pending.head.unverified = unverified;
    let unchanged = pending.saved_locally.take().as_ref() == Some(&pending.head);
    let mut blob = None;
    let mut saved = true;
    for key in pending.keys.iter().skip(usize::from(unchanged)) {
        let blob = blob.get_or_insert_with(|| pending.head.encode());
        if let Err(error) = pending.store.save(key, blob) {
            saved = false;
            dx_output::write_stderr(
                err,
                format_args!(
                    "dx: warning: affected: cannot save the baseline: {}\n",
                    error.message()
                ),
            );
        }
    }
    pending.written = saved.then(|| pending.head.unverified.clone());
    saved
}

const UNFINISHED: i32 = 1;

fn poison(pending: &mut Pending) {
    let options = &mut pending.head.rc.options;
    if options.values().all(|digest| digest == POISON) {
        return;
    }
    for digest in options.values_mut() {
        POISON.clone_into(digest);
    }
    pending.written = None;
}

fn checkpoint(pending: &mut Pending, phase: &str, record: &RunRecord, err: &mut dyn Write) {
    let unverified = record.unverified(&pending.selected, UNFINISHED);
    let left: usize = unverified.values().map(Vec::len).sum();
    if write_baseline(pending, unverified, err) {
        dx_output::write_stderr(
            err,
            format_args!("dx: affected: baseline saved after {phase}, {left} labels unverified\n"),
        );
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
    query: &dyn QueryRunner,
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
    if plan.whole_repo && !heap_keeps_analysis(query, workspace, &next.bazel_startup_options) {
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
    let (plan, mut pending) = match resolve_plan(invocation, workspace, query_runner, err, text) {
        Ok(resolved) => resolved,
        Err(failure) => return report(&failure, invocation.output, out, err),
    };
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
    let added = pending.as_mut().and_then(|pending| pending.added.take());
    let verified = added
        .as_ref()
        .map(|added| Verified::new(runner, added, temp_dir));
    let mismatched = || verified.as_ref().is_some_and(Verified::mismatched);
    let (code, record) = run_plan(
        invocation,
        (&plan, commits_base),
        (&mut pending, &mismatched),
        Env {
            workspace,
            runner: match verified.as_ref() {
                Some(verified) => verified,
                None => runner,
            },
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
    let code = if mismatched() {
        dx_output::write_stderr(
            err,
            format_args!(
                "dx: affected: the Bazel wrapper passed options the plan did not probe; the next --affected run covers every target\n"
            ),
        );
        if let Some(pending) = pending.as_mut() {
            poison(pending);
        }
        if code == 0i32 && !plan.whole_repo {
            1i32
        } else {
            code
        }
    } else {
        code
    };
    save_baseline(code, pending, &record, err);
    code
}

fn run_plan(
    invocation: &Invocation,
    (plan, commits_base): (&AffectedPlan, Option<String>),
    (pending, mismatched): (&mut Option<Pending>, &dyn Fn() -> bool),
    env: Env<'_>,
) -> (i32, RunRecord) {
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
        return (code, record);
    }
    scope_handoff(&mut next, plan, commits_base, workspace, query_runner);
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
        return (code, passed_in(RunRecord::default(), actions));
    }
    let err = RefCell::new(err);
    let checkpoints = invocation.command == Command::Check;
    let mut on_phase = |phase: &str, record: &RunRecord| {
        if checkpoints && let Some(pending) = pending.as_mut() {
            if mismatched() {
                poison(pending);
            }
            checkpoint(pending, phase, record, &mut Shared(&err));
        }
    };
    let mut observed = Observed::new(out, &mut on_phase);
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
            err: &mut Shared(&err),
            ci,
            audit_today,
            actions,
            proc_root,
            edit_commit_json,
        },
    );
    let code = exit_after_finish(code, injector.finish());
    (code, passed_in(observed.into_record(), actions))
}

fn passed_in(mut record: RunRecord, actions: &ActionTally) -> RunRecord {
    for label in actions.take_passed() {
        record.verify(&label);
    }
    record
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
