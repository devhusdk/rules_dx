use crate::resolve::QueryFailure;
use crate::resolve::query::quote_set;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use dx_process::SettinglessVerb;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

mod direct_inputs;
mod load;
mod ownership;
mod platform_rounds;
mod reach;
mod records;
mod rule_selection;
mod scope;
mod test_selection;
#[cfg(test)]
mod tests;
mod unfetched;
mod unloaded;

pub use direct_inputs::direct_inputs;
pub use platform_rounds::{PlatformRound, platform_rounds};
pub(crate) use scope::is_pattern;
pub(crate) use unfetched::{fetch_missing, launcher_head, unfetched};

const OPT_IN_TAG: &str = "dx-clippy-all-hosts";

const MAIN_EXPRESSION: &str = "kind('rule', //...)";

const MAIN_ROOT_EXPRESSION: &str = "kind('rule', //... + @dx_prebuilt//...)";

const PACKAGES_HEAD: &str = "kind('rule', set(";

const PACKAGES_TAIL: &str = "))";

const RULE_ATTRS: &str = "sets_min_os,size,tags,upstream,$default_tsconfig,$driver,$erlang_driver,$error_prone_config,$lua_filter,$perl_driver,$php_driver,$pwsh_script,$ruby_driver,$selene_std,$taplo_lint_schema,$warts,$warts_scala2,$warts_scala3";

#[inline]
pub fn query_flags() -> &'static [String] {
    static FLAGS: OnceLock<Vec<String>> = OnceLock::new();
    FLAGS.get_or_init(|| {
        let attrs = dx_families::source_edges()
            .keys()
            .map(String::as_str)
            .chain([RULE_ATTRS])
            .collect::<Vec<_>>()
            .join(",");
        vec![
            "--keep_going".to_owned(),
            "--repository_disable_download".to_owned(),
            "--output=streamed_jsonproto".to_owned(),
            format!("--proto:output_rule_attrs={attrs}"),
            "--noproto:default_values".to_owned(),
            "--noproto:locations".to_owned(),
            "--noproto:instantiation_stack".to_owned(),
            "--proto:rule_classes".to_owned(),
            "--".to_owned(),
        ]
    })
}

#[derive(Debug)]
pub struct RuleGraph {
    aspect_only: HashMap<String, Vec<Arc<str>>>,
    filter_tags: HashMap<String, Vec<String>>,
    inputs: BTreeMap<String, Vec<Arc<str>>>,
    kinds: HashMap<String, String>,
    manual: HashSet<String>,
    sets_min_os: HashSet<String>,
    source_users: HashMap<String, Vec<Arc<str>>>,
    unloaded: Option<Unloaded>,
    upstream_users: HashMap<String, Vec<Arc<str>>>,
    upstreams: HashMap<String, Vec<String>>,
    users: HashMap<String, Vec<Arc<str>>>,
}

#[derive(Debug)]
struct Unloaded {
    expression: String,
    failure: QueryFailure,
    packages: BTreeSet<String>,
}

struct Kind {
    class: String,
    size: Option<String>,
    suite: bool,
    tags: Vec<String>,
}

struct Record {
    aspect_only: Vec<Arc<str>>,
    inputs: Vec<Arc<str>>,
    kind: Option<Kind>,
    manual: bool,
    name: String,
    produced: Vec<String>,
    sets_min_os: bool,
    sources_of: Vec<String>,
    upstream: Vec<String>,
}

fn main_expression(workspace: &Path) -> &'static str {
    if dx_adopt::is_rules_dx_root(workspace) {
        MAIN_ROOT_EXPRESSION
    } else {
        MAIN_EXPRESSION
    }
}

pub(crate) fn packages_expression(labels: &[String]) -> String {
    let mut packages: Vec<String> = labels
        .iter()
        .map(|label| {
            let package = label
                .rsplit_once(':')
                .map_or(label.as_str(), |(package, _)| package);
            format!("{package}:all-targets")
        })
        .collect();
    packages.sort();
    packages.dedup();
    format!("{PACKAGES_HEAD}{}{PACKAGES_TAIL}", quote_set(&packages))
}

fn expression_argv(expression: &str, startup_options: &[String]) -> Vec<String> {
    let mut argv = dx_process::settingless_argv(SettinglessVerb::Query, startup_options);
    argv.extend(query_flags().iter().cloned());
    argv.push(expression.to_owned());
    argv
}

pub(crate) fn is_main_graph_query(argv: &[String]) -> bool {
    graph_expression(argv).is_some_and(|last| {
        [MAIN_EXPRESSION, MAIN_ROOT_EXPRESSION].contains(&last)
            || (last.starts_with(PACKAGES_HEAD) && last.ends_with(PACKAGES_TAIL))
    })
}

fn graph_expression(argv: &[String]) -> Option<&str> {
    let (last, flags) = argv.split_last()?;
    let head_len = flags.len().checked_sub(query_flags().len())?;
    let (head, have) = flags.split_at(head_len);
    let query = have
        .iter()
        .zip(query_flags())
        .all(|(have, want)| have == want)
        && head
            .iter()
            .skip(1)
            .find(|arg| !arg.starts_with('-'))
            .is_some_and(|verb| verb == SettinglessVerb::Query.name());
    query.then_some(last.as_str())
}
