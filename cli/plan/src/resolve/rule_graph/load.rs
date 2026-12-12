use super::records::parse_records;
use super::unloaded::broken_packages;
use super::{Kind, Record, RuleGraph, Unloaded, expression, query_argv};
use crate::resolve::{QueryFailure, QueryRunner, ResolveError};
use alloc::collections::BTreeMap;
use dx_path::label::{Label, Repo};
use std::collections::{HashMap, HashSet};
use std::path::Path;

impl RuleGraph {
    fn link_back_into_main_repo(&mut self, name: &str, inputs: &[String]) {
        for input in inputs.iter().filter(|input| input.starts_with("//")) {
            self.users
                .entry(input.clone())
                .or_default()
                .push(name.to_owned());
        }
    }

    #[inline]
    pub fn load(
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Result<Self, ResolveError> {
        let expression = expression(workspace);
        let argv = query_argv(workspace, startup_options);
        let result = ResolveError::run_partial(runner, &argv, workspace, expression)?;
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
        let text = String::from_utf8(result.stdout).ok().ok_or_else(|| {
            ResolveError::query(
                expression,
                QueryFailure::Output {
                    detail: "query output is not UTF-8".to_owned(),
                },
            )
        })?;
        let mut outputs: Vec<(String, Vec<String>)> = Vec::new();
        let mut graph = Self {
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
        for record in parse_records(&text, expression)?.into_iter().flatten() {
            let Record {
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
            if name.starts_with('@') {
                graph.link_back_into_main_repo(&name, &inputs);
                continue;
            }
            if !produced.is_empty() {
                outputs.push((name.clone(), produced));
            }
            for input in &inputs {
                graph
                    .users
                    .entry(input.clone())
                    .or_default()
                    .push(name.clone());
            }
            for read in reads {
                graph
                    .source_readers
                    .entry(read)
                    .or_default()
                    .push(name.clone());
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
        for (name, produced) in outputs {
            let consumers: Vec<String> = produced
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
                    .extend(consumers.iter().cloned());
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
