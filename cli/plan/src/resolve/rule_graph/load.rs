use super::records::{links, parse_records};
use super::unloaded::broken_packages;
use super::{
    Kind, Record, RuleGraph, Unloaded, expression, expression_argv, main_expression, query_argv,
};
use crate::resolve::{QueryFailure, QueryRunner, ResolveError};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use dx_path::label::{Label, Repo};
use std::collections::{HashMap, HashSet};
use std::path::Path;

fn add_user(users: &mut HashMap<String, Vec<Arc<str>>>, input: &str, name: &Arc<str>) {
    if let Some(known) = users.get_mut(input) {
        known.push(Arc::clone(name));
    } else {
        let _unused = users.insert(input.to_owned(), vec![Arc::clone(name)]);
    }
}

impl RuleGraph {
    fn link_external(
        &mut self,
        external: &[(Arc<str>, Vec<Arc<str>>)],
        outputs: &[(String, Vec<String>)],
    ) {
        let names: HashSet<&str> = external
            .iter()
            .map(|entry| &*entry.0)
            .chain(
                outputs
                    .iter()
                    .filter(|entry| entry.0.starts_with('@'))
                    .flat_map(|entry| entry.1.iter().map(String::as_str)),
            )
            .collect();
        for (name, inputs) in external {
            for input in inputs
                .iter()
                .filter(|input| links(name, input, |label| names.contains(label)))
            {
                add_user(&mut self.users, input, name);
            }
        }
    }

    #[inline]
    pub fn load(
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Result<Self, ResolveError> {
        let argv = query_argv(workspace, startup_options);
        Self::load_argv(expression(workspace), &argv, workspace, runner)
    }

    pub(crate) fn kept_repos(
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Option<BTreeSet<String>> {
        runner.kept_graph_repos(&query_argv(workspace, startup_options), workspace)
    }

    #[inline]
    pub fn load_main(
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Result<Self, ResolveError> {
        let expression = main_expression(workspace);
        let argv = expression_argv(expression, startup_options);
        Self::load_argv(expression, &argv, workspace, runner)
    }

    fn load_argv(
        expression: &'static str,
        argv: &[String],
        workspace: &Path,
        runner: &dyn QueryRunner,
    ) -> Result<Self, ResolveError> {
        let result = ResolveError::run_partial(runner, argv, workspace, expression)?;
        let unloaded = if result.code == Some(0i32) {
            None
        } else {
            let failure = QueryFailure::exited(&result);
            let packages = broken_packages(workspace, &result.stderr)
                .ok_or_else(|| ResolveError::query(expression, failure.clone()))?;
            Some(Unloaded {
                expression,
                failure,
                packages,
            })
        };
        let mut outputs: Vec<(String, Vec<String>)> = Vec::new();
        let mut external: Vec<(Arc<str>, Vec<Arc<str>>)> = Vec::new();
        let mut graph = Self {
            aspect_only: HashMap::new(),
            digests: HashMap::new(),
            inputs: BTreeMap::new(),
            users: HashMap::new(),
            manual: HashSet::new(),
            opt_in: HashSet::new(),
            release: HashSet::new(),
            kinds: HashMap::new(),
            filter_tags: HashMap::new(),
            test_tags: HashMap::new(),
            source_readers: HashMap::new(),
            generators: HashMap::new(),
            unloaded,
            upstreams: HashMap::new(),
        };
        for record in parse_records(&result.stdout, expression)?
            .into_iter()
            .flatten()
        {
            let Record {
                aspect_only,
                digest,
                name,
                inputs,
                produced,
                reads,
                generator,
                manual,
                opt_in,
                release,
                kind,
                upstream,
            } = record;
            let shared: Arc<str> = Arc::from(name.as_str());
            if !produced.is_empty() {
                outputs.push((name.clone(), produced));
            }
            if let Some(evaluated) = digest {
                let _unused = graph.digests.insert(name.clone(), evaluated);
            }
            if name.starts_with('@') {
                external.push((shared, inputs));
                continue;
            }
            for input in &inputs {
                add_user(&mut graph.users, input, &shared);
            }
            for read in reads {
                graph
                    .source_readers
                    .entry(read)
                    .or_default()
                    .push(name.clone());
            }
            if !aspect_only.is_empty() {
                let _unused = graph.aspect_only.insert(name.clone(), aspect_only);
            }
            if !upstream.is_empty() {
                let _unused = graph.upstreams.insert(name.clone(), upstream);
            }
            if let Some(parent) = generator {
                let _unused = graph.generators.insert(name.clone(), parent);
            }
            if manual {
                let _unused = graph.manual.insert(name.clone());
            }
            if opt_in {
                let _unused = graph.opt_in.insert(name.clone());
            }
            if release {
                let _unused = graph.release.insert(name.clone());
            }
            if let Some(Kind {
                class,
                tags,
                size,
                suite,
            }) = kind
            {
                if let Some(weight) = size {
                    let _unused = graph.test_tags.insert(name.clone(), tags.clone());
                    let mut with_size = tags;
                    with_size.push(weight);
                    drop(graph.filter_tags.insert(name.clone(), with_size));
                } else if suite {
                    let _unused = graph.filter_tags.insert(name.clone(), tags);
                }
                let _unused = graph.kinds.insert(name.clone(), class);
            }
            let _unused = graph.inputs.insert(name, inputs);
        }
        graph.link_external(&external, &outputs);
        for (name, produced) in outputs {
            let consumers: Vec<Arc<str>> = produced
                .iter()
                .filter_map(|output| graph.users.get(output))
                .flatten()
                .cloned()
                .collect();
            if !consumers.is_empty() {
                graph
                    .source_readers
                    .entry(name.clone())
                    .or_default()
                    .extend(consumers.iter().map(ToString::to_string));
                graph.users.entry(name).or_default().extend(consumers);
            }
        }
        Ok(graph)
    }

    pub(crate) fn require_loaded<'a>(
        &self,
        labels: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), ResolveError> {
        let Some(unloaded) = self.unloaded.as_ref() else {
            return Ok(());
        };
        let broken = labels
            .into_iter()
            .filter_map(Label::parse)
            .any(|label| label.repo == Repo::Local && unloaded.packages.contains(label.package));
        if broken {
            return Err(ResolveError::query(
                unloaded.expression,
                unloaded.failure.clone(),
            ));
        }
        Ok(())
    }

    #[must_use]
    #[inline]
    pub fn unloaded_packages(&self) -> Vec<String> {
        self.unloaded.as_ref().map_or_else(Vec::new, |unloaded| {
            unloaded
                .packages
                .iter()
                .map(|package| format!("//{package}"))
                .collect()
        })
    }
}
