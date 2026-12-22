use crate::resolve::QueryFailure;
use crate::resolve::query::quote_set;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use dx_process::SettinglessVerb;
use std::collections::{HashMap, HashSet};
use std::path::Path;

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

pub const QUERY_FLAGS: [&str; 9] = [
    "--keep_going",
    "--repository_disable_download",
    "--output=streamed_jsonproto",
    "--proto:output_rule_attrs=sets_min_os,size,tags,upstream,$default_tsconfig,$driver,$erlang_driver,$error_prone_config,$lua_filter,$perl_driver,$php_driver,$pwsh_script,$ruby_driver,$selene_std,$taplo_lint_schema,$warts,$warts_scala2,$warts_scala3",
    "--noproto:default_values",
    "--noproto:locations",
    "--noproto:instantiation_stack",
    "--proto:rule_classes",
    "--",
];

#[derive(Debug)]
pub struct RuleGraph {
    aspect_only: HashMap<String, Vec<Arc<str>>>,
    filter_tags: HashMap<String, Vec<String>>,
    inputs: BTreeMap<String, Vec<Arc<str>>>,
    kinds: HashMap<String, String>,
    manual: HashSet<String>,
    sets_min_os: HashSet<String>,
    unloaded: Option<Unloaded>,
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
    argv.extend(QUERY_FLAGS.iter().map(|flag| (*flag).to_owned()));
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
    let head_len = flags.len().checked_sub(QUERY_FLAGS.len())?;
    let (head, have) = flags.split_at(head_len);
    let query = have
        .iter()
        .zip(QUERY_FLAGS)
        .all(|(have, want)| have == want)
        && head
            .iter()
            .skip(1)
            .find(|arg| !arg.starts_with('-'))
            .is_some_and(|verb| verb == SettinglessVerb::Query.name());
    query.then_some(last.as_str())
}
