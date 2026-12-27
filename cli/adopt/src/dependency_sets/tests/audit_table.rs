use super::found;
use alloc::collections::BTreeSet;

const DEPENDENCY_SETS_DOC: &str =
    include_str!("../../../../../docs/cli/commands/dependency-sets.md");

fn quoted(cell: &str) -> BTreeSet<&str> {
    cell.split('`').skip(1).step_by(2).collect()
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

#[test]
fn dependency_sets_hub_table_matches_rules_dx_lock_sets() {
    let table = DEPENDENCY_SETS_DOC
        .split_once("## Dependency Sets")
        .expect("Dependency Sets section")
        .1;
    let mut checked = BTreeSet::new();
    for row in table.lines().take_while(|line| !line.starts_with("##")) {
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        let [_, hub, _, manifests_cell, locks_cell, _] = cells.as_slice() else {
            continue;
        };
        let Some((tag, bzl)) = hub
            .strip_prefix('`')
            .and_then(|rest| rest.split_once("` of `"))
            .and_then(|(tag, rest)| Some((tag, rest.strip_suffix('`')?)))
            .filter(|(_, bzl)| bzl.starts_with("@rules_dx//"))
        else {
            continue;
        };
        let Some(ext) = tag.strip_suffix(".lock") else {
            continue;
        };
        let module = format!(
            "{ext} = use_extension(\"{bzl}\", \"{ext}\")\n{ext}.lock(name = \"s\", lock = \"//p:deps.lock.json\")\n"
        );
        let registry = found(
            &module,
            &[
                ("p/a.bicep", ""),
                ("p/a.rockspec", ""),
                ("p/a.tf", ""),
                ("p/a.tf.json", ""),
            ],
        );
        let set = registry.find("s").expect(tag);
        let manifests: BTreeSet<&str> = set.manifests.iter().map(|m| base_name(m)).collect();
        let cell = manifests_cell.replace('*', "a");
        let documented = quoted(&cell);
        assert!(documented.is_superset(&manifests), "{tag}: {manifests:?}");
        let alternates: BTreeSet<&str> = set
            .ecosystem
            .alt_manifests()
            .iter()
            .map(String::as_str)
            .collect();
        assert!(
            documented.is_subset(&manifests.union(&alternates).copied().collect()),
            "{tag}: {documented:?}"
        );
        let locks: BTreeSet<&str> = set
            .locks
            .iter()
            .map(|lock| match lock.as_str() {
                "p/deps.lock.json" => "lock",
                other => base_name(other),
            })
            .collect();
        assert_eq!(quoted(locks_cell), locks, "{tag}");
        let _new = checked.insert(tag);
    }
    assert!(
        checked.len() >= 9,
        "only {checked:?} rules_dx lock hubs found"
    );
    assert!(checked.contains("hex.lock"), "{checked:?}");
}
