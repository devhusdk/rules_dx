use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn root(module: &str) -> &str {
    module.split('.').next().unwrap_or(module)
}

pub(crate) fn roots<'module, I>(modules: I) -> BTreeSet<&'module str>
where
    I: IntoIterator<Item = &'module String>,
{
    modules.into_iter().map(|module| root(module)).collect()
}

fn prefixes(module: &str) -> impl Iterator<Item = &str> {
    module
        .match_indices('.')
        .filter_map(|(end, _)| module.get(..end))
        .chain(core::iter::once(module))
}

pub(crate) fn told_apart(packages: &[&BTreeSet<String>]) -> Vec<BTreeSet<String>> {
    let mut owners: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for (index, modules) in packages.iter().enumerate() {
        for prefix in modules.iter().flat_map(|module| prefixes(module)) {
            let _new = owners.entry(prefix).or_default().insert(index);
        }
    }
    packages
        .iter()
        .map(|modules| {
            modules
                .iter()
                .map(|module| {
                    prefixes(module)
                        .find(|prefix| owners.get(prefix).is_some_and(|found| found.len() == 1))
                        .unwrap_or(module)
                        .to_owned()
                })
                .collect()
        })
        .collect()
}
