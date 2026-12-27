use super::languages::owners;
use super::records::{links, parse_records};
use super::unloaded::{LoadErrors, broken_packages};
use super::{
    Kind, MAIN_EXPRESSION, Record, RuleGraph, Unloaded, expression_argv, is_rules_dx_root,
    kind_flags, main_expression, packages_expression, query_flags,
};
use crate::resolve::no_targets::has_no_packages;
use crate::resolve::{QueryFailure, QueryRunner, ResolveError};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use dx_families::RuleOwners;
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
    pub fn load_packages(
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
        labels: &[String],
    ) -> Result<Self, ResolveError> {
        let expression = packages_expression(labels);
        let argv = expression_argv(&expression, query_flags(), startup_options);
        Self::load_argv(&expression, &argv, workspace, runner)
    }

    #[inline]
    pub fn load_main(
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Result<Self, ResolveError> {
        let expression = main_expression(workspace)?;
        let argv = expression_argv(expression, query_flags(), startup_options);
        Self::load_argv(expression, &argv, workspace, runner)
    }

    pub(super) fn load_kinds(
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Result<Self, ResolveError> {
        let argv = expression_argv(MAIN_EXPRESSION, kind_flags(), startup_options);
        Self::load_argv(MAIN_EXPRESSION, &argv, workspace, runner)
    }

    pub(super) fn load_argv(
        expression: &str,
        argv: &[String],
        workspace: &Path,
        runner: &dyn QueryRunner,
    ) -> Result<Self, ResolveError> {
        let result = ResolveError::run_partial(runner, argv, workspace, expression)?;
        let unloaded = if result.code == Some(0i32)
            || has_no_packages(&String::from_utf8_lossy(&result.stderr), workspace)
        {
            None
        } else {
            let failure = QueryFailure::exited(&result, workspace);
            let broken = broken_packages(workspace, &result.stderr);
            if broken.main.is_empty() && !broken.has_external {
                return Err(ResolveError::query(expression, failure));
            }
            Some(Unloaded {
                errors: LoadErrors::read(workspace, &result.stderr),
                expression: expression.to_owned(),
                failure,
                packages: broken.main,
            })
        };
        let mut outputs: Vec<(String, Vec<String>)> = Vec::new();
        let mut external: Vec<(Arc<str>, Vec<Arc<str>>)> = Vec::new();
        let rules_dx_root = is_rules_dx_root(workspace)?;
        let mut file_owners: HashMap<String, RuleOwners<'static>> = HashMap::new();
        let mut graph = Self {
            app_users: HashMap::new(),
            aspect_only: HashMap::new(),
            inputs: BTreeMap::new(),
            users: HashMap::new(),
            manual: HashSet::new(),
            kinds: HashMap::new(),
            languages: HashMap::new(),
            filter_tags: HashMap::new(),
            sets_min_os: HashSet::new(),
            source_users: HashMap::new(),
            unloaded,
            upstream_users: HashMap::new(),
            upstreams: HashMap::new(),
        };
        for record in parse_records(&result.stdout, expression)?
            .into_iter()
            .flatten()
        {
            let Record {
                apps,
                aspect_only,
                name,
                inputs,
                produced,
                manual,
                kind,
                sets_min_os,
                sources_of,
                upstream,
            } = record;
            let shared: Arc<str> = Arc::from(name.as_str());
            if !produced.is_empty() {
                outputs.push((name.clone(), produced));
            }
            if name.starts_with('@') {
                external.push((shared, inputs));
                continue;
            }
            for input in &inputs {
                add_user(&mut graph.users, input, &shared);
            }
            for source in &sources_of {
                add_user(&mut graph.source_users, source, &shared);
            }
            for app in &apps {
                add_user(&mut graph.app_users, app, &shared);
            }
            for wrapped in &upstream {
                add_user(&mut graph.upstream_users, wrapped, &shared);
            }
            if !aspect_only.is_empty() {
                let _unused = graph.aspect_only.insert(name.clone(), aspect_only);
            }
            if !upstream.is_empty() {
                let _unused = graph.upstreams.insert(name.clone(), upstream);
            }
            if manual {
                let _unused = graph.manual.insert(name.clone());
            }
            if sets_min_os {
                let _unused = graph.sets_min_os.insert(name.clone());
            }
            if let Some(Kind {
                class,
                rule_file,
                sources,
                tags,
                size,
                suite,
            }) = kind
            {
                if let Some(weight) = size {
                    let mut with_size = tags;
                    with_size.push(weight);
                    drop(graph.filter_tags.insert(name.clone(), with_size));
                } else if suite {
                    let _unused = graph.filter_tags.insert(name.clone(), tags);
                }
                let _unused = graph.kinds.insert(name.clone(), class);
                if let Some(file) = rule_file {
                    let languages = file_owners
                        .entry(file)
                        .or_insert_with_key(|file| owners(file, rules_dx_root))
                        .languages(&sources);
                    if !languages.is_empty() {
                        graph.languages.extend([(name.clone(), languages)]);
                    }
                }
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
                graph.users.entry(name).or_default().extend(consumers);
            }
        }
        Ok(graph)
    }

    #[inline]
    pub fn require_complete(self) -> Result<Self, ResolveError> {
        match self.unloaded {
            Some(unloaded) => Err(ResolveError::query(&unloaded.expression, unloaded.failure)),
            None => Ok(self),
        }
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
                &unloaded.expression,
                unloaded.failure.clone(),
            ));
        }
        Ok(())
    }
}
