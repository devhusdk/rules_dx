use super::{PACKAGES_HEAD, PACKAGES_TAIL, RuleGraph, expression_argv, scope_flags};
use crate::resolve::exclude::covered;
use crate::resolve::inert::rule_file;
use crate::resolve::{QueryRunner, ResolveError, quote_set};
use alloc::collections::BTreeSet;
use dx_families::RuleOwners;
use std::path::Path;

const FORWARDING_KINDS: [&str; 2] = ["alias", "test_suite"];

const WHOLE_REPO: &str = "//...";

pub(super) fn owners(file: &str, rules_dx_root: bool) -> RuleOwners<'static> {
    rule_file(file, rules_dx_root)
        .or_else(|| extension_file(file))
        .map(|file| dx_families::rule_owners(&file))
        .unwrap_or_default()
}

fn extension_file(file: &str) -> Option<String> {
    let (repo, path) = file.strip_prefix("@@")?.split_once("//")?;
    let (_, name) = repo.rsplit_once('+')?;
    Some(format!("@{name}//{path}"))
}

impl RuleGraph {
    fn forwarded(&self, excluded: &[String]) -> impl Iterator<Item = &str> {
        self.inputs
            .iter()
            .filter(|(name, _)| {
                !covered(excluded, name)
                    && self
                        .kinds
                        .get(*name)
                        .is_some_and(|kind| FORWARDING_KINDS.contains(&kind.as_str()))
            })
            .flat_map(|(_, inputs)| inputs)
            .map(|input| &**input)
            .filter(|input| input.starts_with("//") && !self.inputs.contains_key(*input))
    }

    pub(super) fn require_scope(&self, excluded: &[String]) -> Result<(), ResolveError> {
        match &self.unloaded {
            Some(unloaded)
                if unloaded.packages.is_empty()
                    || unloaded
                        .packages
                        .iter()
                        .any(|package| !covered(excluded, &format!("//{package}:all"))) =>
            {
                Err(ResolveError::query(
                    &unloaded.expression,
                    unloaded.failure.clone(),
                ))
            }
            Some(_) | None => Ok(()),
        }
    }
}

#[inline]
pub fn languages_in_scope(
    targets: &[String],
    excluded: &[String],
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<BTreeSet<&'static str>, ResolveError> {
    let whole = targets.is_empty() || targets.iter().any(|target| target == WHOLE_REPO);
    let mut languages = BTreeSet::new();
    let mut asked: BTreeSet<String> = targets.iter().cloned().collect();
    let mut wanted: Vec<String> = targets.to_vec();
    let mut left_out = excluded;
    loop {
        let graph = if whole {
            RuleGraph::load_kinds(workspace, runner, startup_options)?
        } else {
            let expression = format!("{PACKAGES_HEAD}{}{PACKAGES_TAIL}", quote_set(&wanted));
            let argv = expression_argv(&expression, scope_flags(), startup_options);
            RuleGraph::load_argv(&expression, &argv, workspace, runner)?
        };
        graph.require_scope(left_out)?;
        languages.extend(
            graph
                .languages
                .iter()
                .filter(|(name, _)| !covered(left_out, name))
                .flat_map(|(_, found)| found)
                .copied(),
        );
        if whole {
            return Ok(languages);
        }
        wanted = graph
            .forwarded(left_out)
            .filter(|input| asked.insert((*input).to_owned()))
            .map(str::to_owned)
            .collect();
        if wanted.is_empty() {
            return Ok(languages);
        }
        left_out = &[];
    }
}
