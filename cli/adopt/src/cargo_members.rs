use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use dx_atomic_fs::path_io::if_exists;
use dx_error::line_at;
use dx_lockfiles::cargo::{self, Edge, Package};
use globset::{GlobBuilder, GlobMatcher};
use semver::{Version, VersionReq};
use toml_edit::{Array, DocumentMut, Item, TableLike, Value, value};

use crate::AdoptError;
use crate::cargo_paths::{Declared, declared_dependencies, declared_paths, is_vendored};
use crate::dependency_sets::{GLOB_META, cargo_workspace_manifests};
use crate::lock_hubs::{Excludes, in_dir, skipped_dir};
use crate::module_pin::{
    ModuleEdit, parse_error, read_error, read_if_exists, read_listed, toml_table,
};
use crate::source_tree::{Listing, SourceTree};

const DEFAULT_MEMBERS: &str = "default-members";
const GITMODULES: &str = ".gitmodules";
const LOCK: &str = "Cargo.lock";
const MANIFEST: &str = "Cargo.toml";

#[derive(Debug, Eq, PartialEq)]
pub struct CargoMembers {
    pub added: Vec<String>,
    pub edit: ModuleEdit,
    pub gone: Vec<String>,
    pub unchecked: Vec<String>,
}

fn clean(path: &str) -> &str {
    path.trim_start_matches("./").trim_matches('/')
}

fn paths(workspace: &dyn TableLike, key: &str) -> Vec<String> {
    workspace
        .get(key)
        .and_then(Item::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|path| clean(path).to_owned())
        .collect()
}

fn under(dir: &str, parent: &str) -> bool {
    Path::new(dir).starts_with(parent)
}

fn manifest(root: &Path, dir: &str) -> Result<Option<toml::Table>, AdoptError> {
    let rel = in_dir(dir, MANIFEST);
    read_listed(root, &rel)?
        .map(|text| toml_table(&rel, &text))
        .transpose()
}

fn joins_root_workspace(root: &Path, listing: &Listing, dir: &str) -> Result<bool, AdoptError> {
    let joins = manifest(root, dir)?.is_some_and(|table| {
        !table.contains_key("workspace")
            && table
                .get("package")
                .and_then(toml::Value::as_table)
                .is_some_and(|package| !package.contains_key("workspace"))
    });
    if !joins {
        return Ok(false);
    }
    let mut rest = dir;
    while let Some((parent, _)) = rest.rsplit_once('/') {
        if listing.has(&in_dir(parent, MANIFEST))
            && manifest(root, parent)?.is_some_and(|table| table.contains_key("workspace"))
        {
            return Ok(false);
        }
        rest = parent;
    }
    Ok(true)
}

fn path_dependencies(dir: &str, table: &toml::Table, root: &toml::Table) -> Vec<String> {
    declared_paths(table, Some(root), true)
        .into_iter()
        .filter_map(|declared| {
            let from = if declared.is_inherited { "" } else { dir };
            dx_path_core::join_relative(from, declared.path)
        })
        .collect()
}

fn workspace_crates(
    tree: &SourceTree,
    kept_out: &[String],
) -> Result<BTreeMap<String, Option<toml::Table>>, AdoptError> {
    let root = tree.root();
    let listing = tree
        .listing()
        .map_err(|error| AdoptError::path_io(tree.root(), &error))?;
    let top = manifest(root, "")?.unwrap_or_default();
    let mut open: Vec<String> = cargo_workspace_manifests(root)
        .map_err(parse_error(MANIFEST, None))?
        .iter()
        .map(|rel| {
            rel.rsplit_once('/')
                .map_or_else(String::new, |(dir, _)| dir.to_owned())
        })
        .collect();
    let mut crates = BTreeMap::new();
    while let Some(dir) = open.pop() {
        if crates.contains_key(&dir) {
            continue;
        }
        let table = manifest(root, &dir)?;
        for path in table
            .iter()
            .flat_map(|table| path_dependencies(&dir, table, &top))
        {
            if !crates.contains_key(&path)
                && !kept_out.iter().any(|parent| under(&path, parent))
                && joins_root_workspace(root, &listing, &path)?
            {
                open.push(path);
            }
        }
        let _new = crates.insert(dir, table);
    }
    Ok(crates)
}

fn missing(
    tree: &SourceTree,
    members: &[String],
    kept_out: &[String],
) -> Result<Vec<String>, AdoptError> {
    let globs: Vec<GlobMatcher> = members
        .iter()
        .filter_map(|member| {
            GlobBuilder::new(member)
                .literal_separator(true)
                .build()
                .ok()
        })
        .map(|glob| glob.compile_matcher())
        .collect();
    let crates = workspace_crates(tree, kept_out)?;
    let listing = tree
        .listing()
        .map_err(|error| AdoptError::path_io(tree.root(), &error))?;
    let mut excludes = Excludes::new(tree.root());
    let mut found = Vec::new();
    for file in &listing.files {
        let Some((dir, MANIFEST)) = file.rsplit_once('/') else {
            continue;
        };
        if !crates.contains_key(dir)
            && !members.iter().any(|member| member == dir)
            && !globs.iter().any(|glob| glob.is_match(dir))
            && !kept_out.iter().any(|parent| under(dir, parent))
            && !dir
                .split('/')
                .any(|name| name == "examples" || skipped_dir(name))
            && !listing.in_nested_module(file)
            && !is_vendored(tree.root(), dir)
            && !excludes.covers(dir)?
        {
            match joins_root_workspace(tree.root(), &listing, dir) {
                Ok(true) => found.push(dir.to_owned()),
                Ok(false) | Err(AdoptError::ParseFile { .. }) => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(found)
}

fn is_gone(root: &Path, member: &str) -> Result<bool, AdoptError> {
    if member.is_empty() || member == "." || member.contains(GLOB_META) {
        return Ok(false);
    }
    let rel = in_dir(member, MANIFEST);
    Ok(if_exists(fs::metadata(root.join(&rel)))
        .map_err(read_error(root, &rel))?
        .is_none())
}

fn submodules(root: &Path) -> Result<Vec<String>, AdoptError> {
    Ok(read_if_exists(root, GITMODULES)?
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(key, _)| key.trim() == "path")
        .map(|(_, path)| clean(path.trim().trim_matches('"')).to_owned())
        .collect())
}

fn unchecked_submodule<'a>(
    root: &Path,
    submodules: &'a [String],
    member: &str,
) -> Result<Option<&'a String>, AdoptError> {
    let Some(submodule) = submodules.iter().find(|path| under(member, path)) else {
        return Ok(None);
    };
    let rel = in_dir(submodule, ".git");
    let checked_out = if_exists(fs::symlink_metadata(root.join(&rel)))
        .map_err(read_error(root, &rel))?
        .is_some();
    Ok((!checked_out).then_some(submodule))
}

fn prefix(member: &Value) -> String {
    member
        .decor()
        .prefix()
        .and_then(|raw| raw.as_str())
        .unwrap_or_default()
        .to_owned()
}

fn space_after(array: &Array, index: usize) -> String {
    if let Some(next) = array.get(index + 1) {
        return prefix(next);
    }
    let suffix = array
        .get(index)
        .and_then(|last| last.decor().suffix())
        .and_then(|raw| raw.as_str())
        .unwrap_or_default();
    format!("{suffix}{}", array.trailing().as_str().unwrap_or_default())
}

fn set_space_after(array: &mut Array, index: usize, space: String) {
    if let Some(next) = array.get_mut(index + 1) {
        next.decor_mut().set_prefix(space);
        return;
    }
    if let Some(last) = array.get_mut(index) {
        last.decor_mut().set_suffix("");
    }
    array.set_trailing(space);
}

fn drop_member(array: &mut Array, index: usize) {
    let after = space_after(array, index);
    let before = array.remove(index);
    let before = prefix(&before);
    let kept = match (before.rsplit_once('\n'), after.split_once('\n')) {
        (Some((above, _)), Some((_, below))) => format!("{above}\n{below}"),
        (None, Some((_, below))) => format!("\n{below}"),
        (_, None) if index < array.len() => before,
        (_, None) => after,
    };
    if index == 0 && !array.is_empty() {
        if let Some(first) = array.get_mut(0) {
            first.decor_mut().set_prefix(kept);
        }
    } else if index == 0 {
        array.set_trailing(kept);
    } else {
        set_space_after(array, index - 1, kept);
    }
}

fn insert_member(array: &mut Array, index: usize, member: &str) {
    let indent = array
        .iter()
        .map(prefix)
        .find_map(|space| space.rsplit_once('\n').map(|(_, indent)| indent.to_owned()));
    let mut added = Value::from(member);
    let before = if index == 0 {
        array.get(0).map(prefix).unwrap_or_default()
    } else {
        space_after(array, index - 1)
    };
    let (own, after) = match (indent, before.split_once('\n')) {
        (Some(indent), Some((above, below))) => {
            (format!("{above}\n{indent}"), format!("\n{below}"))
        }
        (Some(indent), None) => (format!("\n{indent}"), before),
        (None, _) if index == 0 => (before, " ".to_owned()),
        (None, _) if index == array.len() => (" ".to_owned(), before),
        (None, _) => (before.clone(), before),
    };
    let last = index == array.len();
    if last && index > 0 {
        set_space_after(array, index - 1, String::new());
    }
    added.decor_mut().set_prefix(own);
    array.insert_formatted(index, added);
    if !last || index > 0 {
        set_space_after(array, index, after);
    }
}

fn add_member(array: &mut Array, member: &str) {
    let current: Vec<&str> = array.iter().filter_map(Value::as_str).collect();
    let index = if current.is_sorted() {
        current.partition_point(|listed| *listed < member)
    } else {
        array.len()
    };
    insert_member(array, index, member);
}

fn drop_gone(workspace: &mut dyn TableLike, key: &str, gone: &[String]) {
    let Some(array) = workspace.get_mut(key).and_then(Item::as_array_mut) else {
        return;
    };
    for index in (0..array.len()).rev() {
        if array
            .get(index)
            .and_then(Value::as_str)
            .is_some_and(|member| gone.iter().any(|dir| dir == clean(member)))
        {
            drop_member(array, index);
        }
    }
}

fn text(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n'])
}

fn with_line_ends_of(old: &str, new: &str) -> String {
    if !old.contains("\r\n") {
        return new.to_owned();
    }
    let old_lines: Vec<&str> = old.split_inclusive('\n').collect();
    let new_lines: Vec<&str> = new.split_inclusive('\n').collect();
    let same = |pair: &(&&str, &&str)| text(pair.0) == text(pair.1);
    let head = old_lines.iter().zip(&new_lines).take_while(same).count();
    let shorter = old_lines.len().min(new_lines.len());
    let tail = old_lines
        .iter()
        .rev()
        .zip(new_lines.iter().rev())
        .take(shorter - head)
        .take_while(same)
        .count();
    let changed = new_lines
        .iter()
        .take(new_lines.len() - tail)
        .skip(head)
        .map(|line| line.replace('\n', "\r\n"));
    old_lines
        .iter()
        .take(head)
        .map(|line| (*line).to_owned())
        .chain(changed)
        .chain(
            old_lines
                .iter()
                .skip(old_lines.len() - tail)
                .map(|line| (*line).to_owned()),
        )
        .collect()
}

fn package_name(table: &toml::Table) -> Option<&str> {
    table.get("package")?.get("name")?.as_str()
}

fn lock_matches(packages: &[Package], members: &BTreeSet<&str>) -> bool {
    let local: BTreeSet<&str> = packages
        .iter()
        .filter(|package| package.source.is_none())
        .map(|package| package.name.as_str())
        .collect();
    let mut needs: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for package in packages {
        needs
            .entry(&package.name)
            .or_default()
            .extend(package.dependencies.iter().map(String::as_str));
    }
    let mut reached = BTreeSet::new();
    let mut open: Vec<&str> = members.iter().copied().collect();
    while let Some(package) = open.pop() {
        if reached.insert(package) {
            open.extend(needs.get(package).into_iter().flatten());
        }
    }
    members.is_subset(&local) && local.is_subset(&reached)
}

fn matches_manifest(name: &str, declared: &[Declared<'_>], edges: &[Edge]) -> bool {
    let undeclared = edges
        .iter()
        .any(|edge| edge.name != name && declared.iter().all(|item| item.name != edge.name));
    let unlocked = declared
        .iter()
        .filter(|item| item.name != name)
        .any(|item| {
            let mut locked = edges
                .iter()
                .filter(|edge| edge.name == item.name)
                .peekable();
            if locked.peek().is_none() {
                return !item.is_optional;
            }
            let is_shared = declared
                .iter()
                .filter(|other| other.name == item.name)
                .count()
                > 1;
            if item.is_optional && is_shared {
                return false;
            }
            let Some(wanted) = item
                .requirement
                .and_then(|text| VersionReq::parse(text).ok())
            else {
                return false;
            };
            !locked
                .any(|edge| Version::parse(&edge.version).is_ok_and(|found| wanted.matches(&found)))
        });
    !undeclared && !unlocked
}

#[inline]
pub fn cargo_lock_is_stale(tree: &SourceTree) -> Result<bool, AdoptError> {
    let root = tree.root();
    let Some(workspace) = manifest(root, "")?.and_then(|mut table| table.remove("workspace"))
    else {
        return Ok(false);
    };
    let Some(lock) = read_if_exists(root, LOCK)?.filter(|text| !text.is_empty()) else {
        return Ok(false);
    };
    let packages =
        cargo::packages(&lock).map_err(|error| parse_error(LOCK, error.line())(error))?;
    let kept_out: Vec<String> = workspace
        .get("exclude")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .map(|path| clean(path).to_owned())
        .collect();
    let crates = workspace_crates(tree, &kept_out)?;
    let edges =
        cargo::local_edges(&lock).map_err(|error| parse_error(LOCK, error.line())(error))?;
    let top = manifest(root, "")?;
    let mut members = BTreeSet::new();
    for (dir, table) in &crates {
        match table.as_ref().and_then(package_name) {
            Some(name) => {
                let _new = members.insert(name);
            }
            None if dir.is_empty() => {}
            None => return Ok(false),
        }
    }
    let is_edited = crates.values().flatten().any(|table| {
        package_name(table).is_some_and(|name| {
            matches!(
                edges.get(name).map(Vec::as_slice),
                Some([locked]) if !matches_manifest(
                    name,
                    &declared_dependencies(table, top.as_ref()),
                    locked,
                )
            )
        })
    });
    Ok(is_edited || !lock_matches(&packages, &members))
}

#[inline]
pub fn plan_cargo_members(tree: &SourceTree) -> Result<Option<CargoMembers>, AdoptError> {
    let root = tree.root();
    let Some(old) = read_if_exists(root, MANIFEST)? else {
        return Ok(None);
    };
    let unix = old.replace("\r\n", "\n");
    let mut doc = unix.parse::<DocumentMut>().map_err(|error| {
        let line = error.span().map(|span| line_at(&unix, span.start));
        parse_error(MANIFEST, line)(error.message())
    })?;
    let Some(workspace) = doc.get_mut("workspace").and_then(Item::as_table_like_mut) else {
        return Ok(None);
    };
    let members = paths(workspace, "members");
    let added = missing(tree, &members, &paths(workspace, "exclude"))?;
    let submodules = submodules(root)?;
    let mut gone = Vec::new();
    let mut unchecked = BTreeSet::new();
    for member in members.into_iter().chain(paths(workspace, DEFAULT_MEMBERS)) {
        if gone.contains(&member) || !is_gone(root, &member)? {
            continue;
        }
        match unchecked_submodule(root, &submodules, &member)? {
            Some(submodule) => {
                let _new = unchecked.insert(submodule.clone());
            }
            None => gone.push(member),
        }
    }
    if added.is_empty() && gone.is_empty() && unchecked.is_empty() {
        return Ok(None);
    }
    drop_gone(workspace, "members", &gone);
    drop_gone(workspace, DEFAULT_MEMBERS, &gone);
    if workspace
        .get(DEFAULT_MEMBERS)
        .and_then(Item::as_array)
        .is_some_and(Array::is_empty)
    {
        let _empty = workspace.remove(DEFAULT_MEMBERS);
    }
    if !added.is_empty() {
        let Some(array) = workspace
            .entry("members")
            .or_insert_with(|| value(Array::new()))
            .as_array_mut()
        else {
            return Ok(None);
        };
        for member in &added {
            add_member(array, member);
        }
    }
    Ok(Some(CargoMembers {
        added,
        edit: ModuleEdit {
            new: with_line_ends_of(&old, &doc.to_string()),
            old,
            path: MANIFEST.to_owned(),
        },
        gone,
        unchecked: unchecked.into_iter().collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::{CargoMembers, cargo_lock_is_stale, plan_cargo_members};
    use crate::{AdoptError, SourceTree};
    use dx_error::Location;
    use dx_test_scratch::{tempdir, write};

    const CRATE: &str = "[package]\nname = \"a\"\n";
    const TEMPLATE: &str = "[package]\n{% if lib %}\nname = \"a\"\n{% endif %}\n";

    fn plan(files: &[(&str, &str)]) -> Result<Option<CargoMembers>, AdoptError> {
        let dir = tempdir("cargo_members");
        for &(rel, text) in files {
            write(dir.path(), rel, text).expect("write");
        }
        plan_cargo_members(&SourceTree::changing(dir.path()))
    }

    fn after(old: &str, crates: &[&str]) -> String {
        let manifests: Vec<String> = crates
            .iter()
            .map(|name| format!("{name}/Cargo.toml"))
            .collect();
        let mut files = vec![("Cargo.toml", old)];
        files.extend(manifests.iter().map(|rel| (rel.as_str(), CRATE)));
        plan(&files)
            .expect("plan")
            .map_or_else(|| old.to_owned(), |members| members.edit.new)
    }

    #[test]
    fn a_new_crate_is_added_and_a_gone_one_is_dropped() {
        let members = plan(&[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\n  \"a\",\n  \"b\",\n  \"d\",\n]\n",
            ),
            ("a/Cargo.toml", CRATE),
            ("b/README.md", ""),
            ("c/Cargo.toml", CRATE),
            ("d/Cargo.toml", CRATE),
        ])
        .expect("plan")
        .expect("members");
        assert_eq!(members.added, ["c"]);
        assert_eq!(members.gone, ["b"]);
        assert_eq!(
            members.edit.new,
            "[workspace]\nmembers = [\n  \"a\",\n  \"c\",\n  \"d\",\n]\n"
        );
    }

    #[test]
    fn the_layout_and_the_comments_are_kept() {
        for (old, crates, new) in [
            ("members = []\n", &["a"][..], "members = [\"a\"]\n"),
            (
                "members = [\"b\"]\n",
                &["a", "b"],
                "members = [\"a\", \"b\"]\n",
            ),
            (
                "members = [\"a\"]\n",
                &["a", "b"],
                "members = [\"a\", \"b\"]\n",
            ),
            (
                "members = [\"a\", \"c\"]\n",
                &["a", "b", "c"],
                "members = [\"a\", \"b\", \"c\"]\n",
            ),
            ("members = [\"a\", \"b\"]\n", &["b"], "members = [\"b\"]\n"),
            ("members = [\"a\", \"b\"]\n", &["a"], "members = [\"a\"]\n"),
            ("members = [\"a\"]\n", &[], "members = []\n"),
            (
                "members = [\n  \"a\"\n]\n",
                &["a", "b"],
                "members = [\n  \"a\",\n  \"b\"\n]\n",
            ),
            (
                "members = [\n  \"a\",\n  \"b\"\n]\n",
                &["a"],
                "members = [\n  \"a\"\n]\n",
            ),
            (
                "members = [\n  # first\n  \"b\", # b\n  \"d\", # d\n]\n",
                &["b", "c", "d", "e"],
                "members = [\n  # first\n  \"b\", # b\n  \"c\",\n  \"d\", # d\n  \"e\",\n]\n",
            ),
            (
                "members = [\n  \"a\", # a\n  # group\n  \"b\", # b\n  \"c\", # c\n]\n",
                &["a", "c"],
                "members = [\n  \"a\", # a\n  # group\n  \"c\", # c\n]\n",
            ),
            (
                "members = [\n  \"z\",\n  \"a\",\n]\n",
                &["a", "m", "z"],
                "members = [\n  \"z\",\n  \"a\",\n  \"m\",\n]\n",
            ),
            (
                "resolver = \"3\"\n",
                &["a"],
                "resolver = \"3\"\nmembers = [\"a\"]\n",
            ),
        ] {
            let table = |body: &str| format!("# top\n[workspace]\n{body}\n[profile.dev]\n");
            assert_eq!(after(&table(old), crates), table(new), "{old}");
        }
    }

    #[test]
    fn a_crate_that_is_covered_or_kept_out_changes_nothing() {
        let root = "[workspace]\nmembers = [\"./one/\", \"globbed/*\", \"no/such/*\"]\nexclude = [\"out\"]\n";
        for (rel, text, extra) in [
            ("globbed/a/Cargo.toml", CRATE, None),
            ("out/a/Cargo.toml", CRATE, None),
            ("testdata/a/Cargo.toml", CRATE, None),
            (
                "a/Cargo.toml",
                "[package]\nname = \"a\"\n[workspace]\n",
                None,
            ),
            (
                "a/Cargo.toml",
                "[package]\nname = \"a\"\nworkspace = \"../b\"\n",
                None,
            ),
            ("a/Cargo.toml", "[workspace.dependencies]\n", None),
            ("a/Cargo.toml", TEMPLATE, None),
            ("a/b/Cargo.toml", CRATE, Some(("a/Cargo.toml", TEMPLATE))),
            (
                "a/b/Cargo.toml",
                CRATE,
                Some(("a/Cargo.toml", "[workspace]\n")),
            ),
            ("a/b/Cargo.toml", CRATE, Some(("a/MODULE.bazel", ""))),
            (
                "a/b/Cargo.toml",
                CRATE,
                Some(("REPO.bazel", "ignore_directories([\"a\"])\n")),
            ),
            (
                "a/b/Cargo.toml",
                CRATE,
                Some(("BUILD.bazel", "# gazelle:exclude */b\n")),
            ),
        ] {
            let mut files = vec![("Cargo.toml", root), ("one/Cargo.toml", CRATE), (rel, text)];
            files.extend(extra);
            assert_eq!(plan(&files), Ok(None), "{rel} {text} {extra:?}");
        }
    }

    #[test]
    fn a_lock_is_stale_when_it_lacks_a_member_or_keeps_a_gone_one() {
        let one = "[[package]]\nname = \"one\"\nversion = \"0.1.0\"\ndependencies = [\n \"outside\",\n \"serde 1.0.0\",\n \"two\",\n]\n";
        let bare = "[[package]]\nname = \"one\"\nversion = \"0.1.0\"\ndependencies = [\n \"outside\",\n \"serde 1.0.0\",\n]\n";
        let outside = "[[package]]\nname = \"outside\"\nversion = \"0.1.0\"\n";
        let serde =
            "[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+https://x\"\n";
        let two = "[[package]]\nname = \"two\"\nversion = \"0.1.0\"\n";
        let gone = "[[package]]\nname = \"gone\"\nversion = \"0.1.0\"\ndependencies = [\"two\"]\n";
        for (lock, stale) in [
            (vec![one, outside, serde, two], false),
            (vec![bare, outside, serde], true),
            (vec![one, outside, serde, two, gone], true),
            (
                vec![
                    one,
                    outside,
                    serde,
                    "[[package]]\nname = \"two\"\nversion = \"0.1.0\"\nsource = \"registry+https://x\"\n",
                ],
                true,
            ),
            (vec![], false),
        ] {
            let dir = tempdir("cargo_lock");
            for (rel, text) in [
                ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n"),
                (
                    "crates/one/Cargo.toml",
                    "[package]\nname = \"one\"\n[dependencies]\ntwo = { path = \"../../two\" }\noutside = { path = \"../../../outside\" }\nserde = \"1\"\n",
                ),
                ("two/Cargo.toml", "[package]\nname = \"two\"\n"),
                ("Cargo.lock", &lock.concat()),
            ] {
                write(dir.path(), rel, text).expect("write");
            }
            assert_eq!(
                cargo_lock_is_stale(&SourceTree::changing(dir.path())),
                Ok(stale),
                "{lock:?}"
            );
        }
    }

    #[test]
    fn a_lock_is_stale_when_a_manifest_no_longer_matches_its_dependencies() {
        let registry = |name: &str, version: &str| {
            format!(
                "[[package]]\nname = \"{name}\"\nversion = \"{version}\"\nsource = \"registry+https://x\"\n"
            )
        };
        let member = |edges: &str| {
            format!("[[package]]\nname = \"one\"\nversion = \"0.1.0\"\ndependencies = [{edges}]\n")
        };
        let extras = [
            registry("itoa", "1.0.0"),
            registry("syn", "1.0.0"),
            registry("syn", "2.0.0"),
        ]
        .concat();
        for (declared, edges, stale) in [
            ("[dependencies]\nitoa = \"1\"\n", "\"itoa\"", false),
            ("[dependencies]\nitoa = \"1\"\n", "", true),
            ("", "\"itoa\"", true),
            ("[dependencies]\nitoa = \"2\"\n", "\"itoa\"", true),
            (
                "[dependencies]\nitoa = { version = \"1\", optional = true }\n",
                "",
                false,
            ),
            (
                "[dependencies]\nitoa = { version = \"2\", optional = true }\n",
                "\"itoa\"",
                true,
            ),
            (
                "[dev-dependencies]\nitoa.workspace = true\n",
                "\"itoa\"",
                false,
            ),
            (
                "[target.'cfg(unix)'.build-dependencies]\nold = { package = \"syn\", version = \"1\" }\n[dependencies]\nsyn = \"2\"\n",
                "\"syn 1.0.0\", \"syn 2.0.0\"",
                false,
            ),
            ("[dependencies]\nsyn = \"2\"\n", "\"syn 1.0.0\"", true),
            ("[dev-dependencies]\none = { path = \".\" }\n", "", false),
        ] {
            let dir = tempdir("cargo_lock");
            for (rel, text) in [
                (
                    "Cargo.toml",
                    "[workspace]\nmembers = [\"one\"]\n[workspace.dependencies]\nitoa = \"1\"\n"
                        .to_owned(),
                ),
                (
                    "one/Cargo.toml",
                    format!("[package]\nname = \"one\"\n{declared}"),
                ),
                ("Cargo.lock", format!("{}{extras}", member(edges))),
            ] {
                write(dir.path(), rel, &text).expect("write");
            }
            assert_eq!(
                cargo_lock_is_stale(&SourceTree::changing(dir.path())),
                Ok(stale),
                "{declared:?} {edges}"
            );
        }
    }

    #[test]
    fn a_broken_lock_is_an_error_with_its_line() {
        let dir = tempdir("cargo_lock");
        write(dir.path(), "Cargo.toml", "[workspace]\n").expect("write");
        for (text, line) in [
            ("version = 4\n[[package\n", 2),
            ("version = 4\n[[package]]\nname = \"one\"\n", 2),
        ] {
            write(dir.path(), "Cargo.lock", text).expect("write");
            let error = cargo_lock_is_stale(&SourceTree::changing(dir.path())).expect_err(text);
            assert_eq!(
                error.location(),
                Some(Location::new("Cargo.lock").with_line(Some(line))),
                "{text}"
            );
        }
    }

    #[test]
    fn a_vendored_crate_is_not_a_member() {
        assert_eq!(
            plan(&[
                ("Cargo.toml", "[workspace]\n"),
                ("third_party/a/.cargo-checksum.json", "{}"),
                ("third_party/a/Cargo.toml", CRATE),
                ("third_party/a/macros/Cargo.toml", CRATE),
            ]),
            Ok(None)
        );
    }

    #[test]
    fn a_path_dependency_of_a_member_is_a_member() {
        assert_eq!(
            plan(&[
                (
                    "Cargo.toml",
                    "[workspace]\nmembers = [\"apps/*\"]\n[workspace.dependencies]\nshared = { path = \"libs/shared\" }\n",
                ),
                (
                    "apps/one/Cargo.toml",
                    "[package]\nname = \"one\"\n[dependencies]\nplain = { path = \"../../libs/plain\" }\nshared.workspace = true\n",
                ),
                (
                    "libs/plain/Cargo.toml",
                    "[package]\nname = \"plain\"\n[dev-dependencies]\nnext = { path = \"../next\" }\n",
                ),
                (
                    "libs/next/Cargo.toml",
                    "[package]\nname = \"next\"\n[target.'cfg(unix)'.build-dependencies]\nlast = { path = \"../last\" }\nplain = { path = \"../plain\" }\n",
                ),
                ("libs/last/Cargo.toml", CRATE),
                ("libs/shared/Cargo.toml", CRATE),
            ]),
            Ok(None)
        );
        assert_eq!(
            plan(&[
                (
                    "Cargo.toml",
                    "[package]\nname = \"root\"\n[dependencies]\na = { path = \"a\" }\n[workspace]\n",
                ),
                ("a/Cargo.toml", CRATE),
            ]),
            Ok(None)
        );
    }

    #[test]
    fn a_gone_default_member_is_dropped() {
        for (old, new) in [
            (
                "members = [\"a\", \"b\"]\ndefault-members = [\"a\", \"b\"]\n",
                "members = [\"a\"]\ndefault-members = [\"a\"]\n",
            ),
            (
                "members = [\"*\"]\ndefault-members = [\"./b/\", \"a\"]\n",
                "members = [\"*\"]\ndefault-members = [\"a\"]\n",
            ),
            (
                "members = [\"a\", \"b\"]\ndefault-members = [\"b\"]\n",
                "members = [\"a\"]\n",
            ),
        ] {
            let table = |body: &str| format!("[workspace]\n{body}resolver = \"3\"\n");
            let members = plan(&[("Cargo.toml", &table(old)), ("a/Cargo.toml", CRATE)])
                .expect("plan")
                .expect("members");
            assert_eq!(members.edit.new, table(new), "{old}");
            assert_eq!(members.gone, ["b"], "{old}");
        }
    }

    #[test]
    fn a_member_in_a_submodule_that_is_not_checked_out_is_kept() {
        let root = "[workspace]\nmembers = [\"libs/foo\", \"vendor/bar/crate\", \"old/gone\"]\n";
        let modules = "[submodule \"foo\"]\n\tpath = libs/foo\n[submodule \"bar\"]\n\tpath = vendor/bar\n[submodule \"old\"]\n\tpath = old\n";
        let members = plan(&[
            ("Cargo.toml", root),
            (".gitmodules", modules),
            ("old/.git", "gitdir: ../.git/modules/old\n"),
        ])
        .expect("plan")
        .expect("members");
        assert_eq!(members.unchecked, ["libs/foo", "vendor/bar"]);
        assert_eq!(members.gone, ["old/gone"]);
        assert_eq!(
            members.edit.new,
            "[workspace]\nmembers = [\"libs/foo\", \"vendor/bar/crate\"]\n"
        );
    }

    #[test]
    fn the_line_endings_are_kept() {
        let old = "# top\r\n[workspace]\r\nmembers = [\r\n  \"a\", # a\r\n  \"c\",\r\n]\r\n# mixed\nresolver = \"3\"\r\n";
        for (crates, new) in [
            (
                &["a", "b", "c"][..],
                old.replace("  \"c\"", "  \"b\",\r\n  \"c\""),
            ),
            (&["a"], old.replace("  \"c\",\r\n", "")),
        ] {
            assert_eq!(after(old, crates), new, "{crates:?}");
        }
    }

    #[test]
    fn a_root_without_a_readable_workspace_is_left_alone() {
        assert_eq!(plan(&[("a/Cargo.toml", CRATE)]), Ok(None));
        assert_eq!(
            plan(&[("Cargo.toml", CRATE), ("a/Cargo.toml", CRATE)]),
            Ok(None)
        );
    }

    #[test]
    fn a_manifest_that_is_not_toml_is_named_with_its_line() {
        let member = ("Cargo.toml", "[workspace]\nmembers = [\"a\"]\n");
        let path = "[package]\nname = \"a\"\n[dependencies]\nb = { path = \"../b\" }\n";
        for (rel, files) in [
            ("Cargo.toml", vec![("Cargo.toml", "[a]\n[workspace\n")]),
            ("a/Cargo.toml", vec![member, ("a/Cargo.toml", TEMPLATE)]),
            (
                "b/Cargo.toml",
                vec![member, ("a/Cargo.toml", path), ("b/Cargo.toml", TEMPLATE)],
            ),
        ] {
            let error = plan(&files).expect_err(rel);
            assert_eq!(
                error.location(),
                Some(Location::new(rel).with_line(Some(2))),
                "{files:?}"
            );
        }
    }
}
