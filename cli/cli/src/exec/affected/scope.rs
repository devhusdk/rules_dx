use super::model::{
    AffectedPlan, BAZEL_LOCK, Cause, LintScope, Why, audit_owned, label_path, lint_scope,
    tests_only,
};
use core::mem;
use dx_adopt::dependency_sets;
use dx_adopt::dependency_sets::Ecosystem;
use dx_adopt::load_graph;
use dx_adopt::lock_hubs;
use dx_path::posix;
use dx_plan::args::Command;
use dx_plan::plan::registry;
use dx_plan::resolve::base::PlanError;
use dx_plan::resolve::{
    AffectedSelection, AspectWidening, Baseline, Chain, Comparison, ModuleInputCache, QueryRunner,
    RuleGraph, Scopes, WidenedScope, exclude, resolve_affected,
};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

#[derive(Clone, Copy)]
pub(crate) struct Scoping<'a> {
    pub(crate) lint: LintScope,
    pub(crate) named: &'a [String],
}

pub(super) fn scope_to_graph(
    plan: &mut AffectedPlan,
    selection: &mut AffectedSelection,
    command: Command,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    scoping: Scoping<'_>,
) -> Result<(), PlanError> {
    let secrets_scan = command == Command::Security;
    if selection.targets.is_empty() {
        plan.unscoped = secrets_scan;
        return Ok(());
    }
    let graph = selection
        .graph
        .take()
        .map_or_else(|| RuleGraph::load(workspace, runner, startup_options), Ok)?;
    let excludes = exclude::load(workspace)?;
    if command == Command::Deploy {
        let mut deployments = graph.deployments(selection.scopes());
        deployments.retain(|rule| !exclude::covered(&excludes, rule));
        plan.targets = deployments;
        return Ok(());
    }
    let reached = graph.affected(selection.scopes());
    let admitted = graph.buildable(reached, scoping.named);
    let mut rules = admitted.clone();
    rules.retain(|rule| !exclude::covered(&excludes, rule));
    let tests = if tests_only(command) || command == Command::Check {
        let mut tests = graph.affected_tests(selection.scopes(), &admitted);
        tests.retain(|test| !exclude::covered(&excludes, test));
        tests
    } else {
        Vec::new()
    };
    let quality = matches!(command, Command::Format | Command::Lint | Command::Check);
    let mut owners = if quality {
        graph.checked(graph.own_sources(selection.scopes()))
    } else {
        Vec::new()
    };
    owners.retain(|rule| !exclude::covered(&excludes, rule));
    let checked = graph.checked(rules.clone());
    let mut lint = if quality && lint_scope(selection, scoping.lint) == LintScope::Dependents {
        checked.clone()
    } else if quality {
        graph.checked(graph.own_sources_and_direct_users(selection.scopes()))
    } else {
        Vec::new()
    };
    lint.retain(|rule| !exclude::covered(&excludes, rule));
    plan.targets = if tests_only(command) {
        tests.clone()
    } else if command == Command::Format {
        owners.clone()
    } else if command == Command::Lint {
        lint.clone()
    } else if command == Command::Typecheck {
        checked.clone()
    } else {
        rules
    };
    if command == Command::Check && !plan.targets.is_empty() {
        plan.tests = tests;
        plan.generate = generate_scope(workspace, &plan.changed_files);
        if plan.generate.is_empty() && plan.changed_files.iter().any(|file| file == BAZEL_LOCK) {
            plan.generate = dx_plan::plan::generate_package_scope(&plan.targets);
        }
        plan.format = owners;
        plan.lint = lint;
        plan.typecheck = checked;
    }
    if matches!(command, Command::Security | Command::License) {
        plan.targets.retain(|target| audit_owned(workspace, target));
        plan.unscoped = secrets_scan && plan.targets.is_empty();
    }
    plan.graph = Some(graph);
    Ok(())
}

pub(crate) struct Changes<'previous> {
    pub(crate) base: String,
    pub(crate) comparison: Comparison,
    /// The head's module inputs, already read by `head_state` and `compare`.
    pub(crate) module_inputs: ModuleInputCache,
    pub(crate) previous: Option<&'previous Baseline>,
}

pub(crate) fn plan(
    command: Command,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    aspect_labels: &[String],
    changes: Changes<'_>,
    scoping: Scoping<'_>,
) -> Result<AffectedPlan, PlanError> {
    let Comparison {
        changes: diff,
        full_run,
        repos,
    } = changes.comparison;
    let mut changed_files: Vec<String> = diff.iter().map(|change| change.path.clone()).collect();
    changed_files.sort();
    changed_files.dedup();
    let mut plan = AffectedPlan {
        base: changes.base,
        changed_files,
        coverage_tests: None,
        format: Vec::new(),
        generate: Vec::new(),
        graph: None,
        lint: Vec::new(),
        targets: Vec::new(),
        tests: Vec::new(),
        typecheck: Vec::new(),
        queried_bazel: false,
        unscoped: false,
        skipped_packages: Vec::new(),
        whole_repo: false,
        why: Vec::new(),
        widened: Vec::new(),
    };
    if !full_run.is_empty() {
        plan.widened = full_run.into_iter().map(everything_for).collect();
        if command == Command::Generate {
            plan.targets = vec!["//...".to_owned()];
            plan.whole_repo = true;
            return Ok(plan);
        }
        let mut selection = AffectedSelection {
            exact: BTreeSet::new(),
            targets: vec!["//...".to_owned()],
            widened: Vec::new(),
            aspect_widened: Vec::new(),
            graph: None,
        };
        whole_repo_plan(
            &mut plan,
            &mut selection,
            command,
            workspace,
            runner,
            startup_options,
            scoping,
        )?;
        explain(&mut plan, Scopes::default());
        return Ok(plan);
    }
    if diff.is_empty() && repos.is_empty() {
        return Ok(plan);
    }
    if command == Command::Generate {
        plan.targets = generate_scope(workspace, &plan.changed_files);
        explain(&mut plan, Scopes::default());
        return Ok(plan);
    }
    let mut selection = resolve_affected(
        &diff,
        &repos,
        workspace,
        runner,
        startup_options,
        aspect_labels,
        changes.previous,
        &changes.module_inputs,
    )?;
    if let Some(graph) = selection.graph.as_ref() {
        plan.skipped_packages = graph.unloaded_packages();
    }
    let aspect_widened = aspects_run_by(command, mem::take(&mut selection.aspect_widened));
    plan.widened.clone_from(&selection.widened);
    if command != Command::Deploy && selection.targets.iter().any(|target| target == "//...") {
        plan.widened.extend(
            aspect_widened
                .into_iter()
                .map(|widening| everything_for(widening.reason)),
        );
        whole_repo_plan(
            &mut plan,
            &mut selection,
            command,
            workspace,
            runner,
            startup_options,
            scoping,
        )?;
        explain(&mut plan, Scopes::default());
        return Ok(plan);
    }
    let seeds = (selection.targets.clone(), selection.exact.clone());
    scope_to_graph(
        &mut plan,
        &mut selection,
        command,
        workspace,
        runner,
        startup_options,
        scoping,
    )?;
    if let Some(graph) = plan.graph.as_ref() {
        plan.skipped_packages = graph.unloaded_packages();
    }
    if !aspect_widened.is_empty() {
        if plan.graph.is_none() {
            plan.graph = selection.graph.take();
        }
        widen_aspect_scopes(
            &mut plan,
            command,
            aspect_widened,
            workspace,
            runner,
            startup_options,
        )?;
    }
    explain(&mut plan, Scopes::new(&seeds.0, &seeds.1));
    Ok(plan)
}

fn explain(plan: &mut AffectedPlan, seeds: Scopes<'_>) {
    if plan.whole_repo {
        plan.why = plan
            .widened
            .iter()
            .filter(|entry| entry.scope == "//..." && entry.repos.is_empty())
            .map(|entry| Why {
                cause: Some(Cause::Scope(entry.scope.clone())),
                chain: Vec::new(),
                reason: entry.reason.clone(),
                target: entry.scope.clone(),
            })
            .collect();
        return;
    }
    let mut wanted: Vec<String> = plan
        .targets
        .iter()
        .chain(&plan.tests)
        .chain(plan.coverage_tests.iter().flatten())
        .cloned()
        .collect();
    wanted.sort();
    wanted.dedup();
    let chains = plan
        .graph
        .as_ref()
        .map(|graph| graph.chains(seeds, &wanted))
        .unwrap_or_default();
    let changed: HashSet<&str> = plan.changed_files.iter().map(String::as_str).collect();
    let why = wanted
        .into_iter()
        .map(|target| match chains.get(&target) {
            Some(chain) => chained(plan, &changed, &target, chain),
            None => unchained(plan, target),
        })
        .collect();
    plan.why = why;
}

fn chained(plan: &AffectedPlan, changed: &HashSet<&str>, target: &str, chain: &Chain) -> Why {
    let origin = chain.origin.as_str();
    let mut steps = chain.path.clone();
    let (cause, reason) = if let Some(entry) = plan
        .widened
        .iter()
        .find(|entry| entry.repos.is_empty() && entry.scope == origin)
    {
        (Some(Cause::Scope(origin.to_owned())), entry.reason.clone())
    } else if let Some(rest) = origin.strip_prefix("@@") {
        let repo = rest.split_once("//").map_or(rest, |(name, _)| name);
        let reason = plan
            .widened
            .iter()
            .find(|entry| {
                entry.repos.iter().any(|owner| {
                    origin
                        .strip_prefix(owner.as_str())
                        .is_some_and(|tail| tail.starts_with("//"))
                })
            })
            .map_or_else(
                || format!("changed external repo {repo}"),
                |entry| entry.reason.clone(),
            );
        (Some(Cause::Repo(format!("@@{repo}"))), reason)
    } else if let Some(path) = label_path(origin).filter(|path| changed.contains(path.as_str())) {
        let reason = format!("changed file {path}");
        (Some(Cause::Path(path)), reason)
    } else if let Some((label, path)) = plan.graph.as_ref().and_then(|graph| {
        graph.inputs_declared_by(origin).iter().find_map(|input| {
            label_path(input)
                .filter(|path| changed.contains(path.as_str()))
                .map(|path| (input.to_string(), path))
        })
    }) {
        steps.insert(0, label);
        let reason = format!("changed file {path}");
        (Some(Cause::Path(path)), reason)
    } else {
        (None, format!("changed input {origin}"))
    };
    Why {
        cause,
        chain: steps,
        reason,
        target: target.to_owned(),
    }
}

fn unchained(plan: &AffectedPlan, target: String) -> Why {
    let widened = plan.widened.iter().find(|entry| {
        entry.repos.is_empty() && (entry.scope == target || entry.scope.starts_with("kind("))
    });
    if let Some(entry) = widened {
        return Why {
            cause: Some(Cause::Scope(entry.scope.clone())),
            chain: vec![target.clone()],
            reason: entry.reason.clone(),
            target,
        };
    }
    let package = target
        .strip_prefix("//")
        .and_then(|rest| rest.split_once(':'))
        .map_or("", |(package, _)| package);
    let file = plan.changed_files.iter().find(|file| {
        package.is_empty()
            || file
                .strip_prefix(package)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    });
    match file {
        Some(file) => Why {
            cause: Some(Cause::Path(file.clone())),
            chain: vec![target.clone()],
            reason: format!("owner or test of changed file {file}"),
            target,
        },
        None => Why {
            cause: None,
            chain: vec![target.clone()],
            reason: "owner or test of a changed input".to_owned(),
            target,
        },
    }
}

pub(super) fn whole_repo_plan(
    plan: &mut AffectedPlan,
    selection: &mut AffectedSelection,
    command: Command,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    scoping: Scoping<'_>,
) -> Result<(), PlanError> {
    let everything = vec!["//...".to_owned()];
    if matches!(
        command,
        Command::Build | Command::Test | Command::Coverage | Command::Typecheck | Command::Check
    ) {
        selection.targets.clone_from(&everything);
        scope_to_graph(
            plan,
            selection,
            command,
            workspace,
            runner,
            startup_options,
            scoping,
        )?;
    } else {
        plan.targets.clone_from(&everything);
        plan.graph = selection.graph.take();
    }
    if command == Command::Check {
        plan.generate.clone_from(&everything);
        plan.format.clone_from(&everything);
        plan.lint.clone_from(&everything);
        plan.typecheck = everything;
    }
    plan.whole_repo = true;
    Ok(())
}

pub(super) fn runs_aspects(command: Command) -> bool {
    command == Command::Check || !registry::command_aspect_labels(command).is_empty()
}

pub(super) fn aspects_run_by(
    command: Command,
    widened: Vec<AspectWidening>,
) -> Vec<AspectWidening> {
    if !runs_aspects(command) {
        return Vec::new();
    }
    let shipped = registry::all_aspect_labels();
    let applied = registry::command_aspect_labels(command);
    widened
        .into_iter()
        .filter_map(|mut widening| {
            widening
                .aspects
                .retain(|aspect| applied.contains(aspect) || !shipped.contains(aspect));
            (!widening.aspects.is_empty()).then_some(widening)
        })
        .collect()
}

pub(super) fn everything_for(reason: String) -> WidenedScope {
    WidenedScope {
        scope: "//...".to_owned(),
        reason,
        repos: Vec::new(),
    }
}

pub(super) fn file_marks(name: &str) -> [Option<String>; 2] {
    let extension = name
        .rsplit_once('.')
        .filter(|entry| {
            let stem = &entry.0;
            !stem.is_empty()
        })
        .map(|(_, extension)| format!(".{}", extension.to_ascii_lowercase()));
    [extension, Some(name.to_owned())]
}

pub(super) fn aspect_kinds(
    graph: &RuleGraph,
    widened: &[AspectWidening],
) -> Option<BTreeSet<String>> {
    let mut marks: BTreeSet<String> = BTreeSet::new();
    for aspect in widened.iter().flat_map(|widening| &widening.aspects) {
        marks.extend(registry::aspect_marks(aspect)?);
    }
    Some(graph.kinds_reading(|name| {
        file_marks(name)
            .into_iter()
            .flatten()
            .any(|mark| marks.contains(&mark))
    }))
}

pub(super) fn widen_aspect_scopes(
    plan: &mut AffectedPlan,
    command: Command,
    widened: Vec<AspectWidening>,
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<(), PlanError> {
    let graph = plan
        .graph
        .take()
        .map_or_else(|| RuleGraph::load(workspace, runner, startup_options), Ok)?;
    let Some(kinds) = aspect_kinds(&graph, &widened) else {
        plan.widened.extend(
            widened
                .into_iter()
                .map(|widening| everything_for(widening.reason)),
        );
        let everything = vec!["//...".to_owned()];
        if command == Command::Check {
            plan.format.clone_from(&everything);
            plan.lint.clone_from(&everything);
            plan.typecheck.clone_from(&everything);
        }
        plan.targets = everything;
        plan.graph = Some(graph);
        return Ok(());
    };
    if kinds.is_empty() {
        plan.graph = Some(graph);
        return Ok(());
    }
    let scope = format!(
        "kind('^({}) rule$', //...)",
        kinds
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("|")
    );
    plan.widened
        .extend(widened.into_iter().map(|widening| WidenedScope {
            scope: scope.clone(),
            reason: widening.reason,
            repos: Vec::new(),
        }));
    let excludes = exclude::load(workspace)?;
    let mut rules = graph.checked(graph.rules_of_kinds(&kinds));
    rules.retain(|rule| !exclude::covered(&excludes, rule));
    let scopes: &mut [&mut Vec<String>] = if command == Command::Check {
        &mut [
            &mut plan.targets,
            &mut plan.format,
            &mut plan.lint,
            &mut plan.typecheck,
        ]
    } else {
        &mut [&mut plan.targets]
    };
    for bucket in scopes {
        bucket.extend(rules.iter().cloned());
        bucket.sort();
        bucket.dedup();
    }
    plan.graph = Some(graph);
    Ok(())
}

pub(super) fn under(path: &str, prefix: &str) -> bool {
    prefix.is_empty()
        || path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

pub(super) fn gazelle_skips(workspace: &Path, ignores: &[String], file: &str) -> bool {
    if ignores.iter().any(|prefix| under(file, prefix)) {
        return true;
    }
    let mut dir = String::new();
    for part in file.split('/') {
        if lock_hubs::gazelle_excludes(workspace, &dir)
            .iter()
            .filter(|excluded| !excluded.contains(['*', '?', '[', '{']))
            .any(|excluded| under(file, excluded))
        {
            return true;
        }
        if !dir.is_empty() {
            dir.push('/');
        }
        dir.push_str(part);
    }
    false
}

pub(super) fn crate_input_files(workspace: &Path) -> Vec<String> {
    let Ok(Some(registry)) = dependency_sets::load(workspace) else {
        return Vec::new();
    };
    registry
        .sets
        .into_iter()
        .filter(|set| set.ecosystem == Ecosystem::Cargo)
        .flat_map(|set| set.manifests.into_iter().chain(set.locks))
        .collect()
}

pub(super) fn affects_root_lock(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    let extension = Path::new(name).extension();
    file == BAZEL_LOCK
        || name.ends_with("MODULE.bazel")
        || extension.is_some_and(|ext| ext == "bzl" || ext == "patch")
        || under(file, "patches")
}

pub(super) fn generate_scope(workspace: &Path, changed_files: &[String]) -> Vec<String> {
    let ignores = load_graph::read_bazelignore(workspace).unwrap_or_default();
    let lock_sets: Option<Vec<String>> = lock_hubs::resolver_sets(workspace)
        .ok()
        .map(|sets| sets.into_iter().map(|set| set.dir).collect());
    let crate_inputs = crate_input_files(workspace);
    let labels: Vec<String> = changed_files
        .iter()
        .filter(|file| file.as_str() != BAZEL_LOCK)
        .filter(|file| {
            lock_sets.as_ref().is_none_or(|dirs| {
                dirs.iter().any(|dir| under(file, dir))
                    || crate_inputs.contains(file)
                    || !gazelle_skips(workspace, &ignores, file)
            })
        })
        .map(|file| {
            let mut dir = Path::new(file).parent();
            while let Some(path) = dir {
                if workspace.join(path).is_dir() {
                    break;
                }
                dir = path.parent();
            }
            let dir_4 = dir.map(posix);
            format!("//{}:all", dir_4.unwrap_or_default())
        })
        .chain(
            changed_files
                .iter()
                .any(|file| affects_root_lock(file))
                .then(|| "//:all".to_owned()),
        )
        .collect();
    dx_plan::plan::generate_package_scope(&labels)
}
