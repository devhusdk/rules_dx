use std::fs;
use std::path::Path;

use dx_atomic_fs::path_io::if_exists;
use globset::{GlobBuilder, GlobMatcher};
use toml_edit::{Array, DocumentMut, Item, TableLike, Value, value};

use crate::AdoptError;
use crate::dependency_sets::GLOB_META;
use crate::lock_hubs::{Excludes, in_dir, skipped_dir};
use crate::module_pin::{ModuleEdit, read_error, read_if_exists, read_listed};
use crate::source_tree::{Listing, SourceTree};

const MANIFEST: &str = "Cargo.toml";

#[derive(Debug, Eq, PartialEq)]
pub struct CargoMembers {
    pub added: Vec<String>,
    pub edit: ModuleEdit,
    pub gone: Vec<String>,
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
    Ok(read_listed(root, &in_dir(dir, MANIFEST))?.and_then(|text| text.parse().ok()))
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
    let listing = tree.listing();
    let mut excludes = Excludes::new(tree.root());
    let mut found = Vec::new();
    for file in &listing.files {
        let Some((dir, MANIFEST)) = file.rsplit_once('/') else {
            continue;
        };
        if !members.iter().any(|member| member == dir)
            && !globs.iter().any(|glob| glob.is_match(dir))
            && !kept_out.iter().any(|parent| under(dir, parent))
            && !dir.split('/').any(skipped_dir)
            && !listing.in_nested_module(file)
            && !excludes.covers(dir)?
            && joins_root_workspace(tree.root(), &listing, dir)?
        {
            found.push(dir.to_owned());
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
        .map_err(read_error(&rel))?
        .is_none())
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

#[inline]
pub fn plan_cargo_members(tree: &SourceTree) -> Result<Option<CargoMembers>, AdoptError> {
    let root = tree.root();
    let Some(old) = read_if_exists(root, MANIFEST)? else {
        return Ok(None);
    };
    let Ok(mut doc) = old.parse::<DocumentMut>() else {
        return Ok(None);
    };
    let Some(workspace) = doc.get_mut("workspace").and_then(Item::as_table_like_mut) else {
        return Ok(None);
    };
    let members = paths(workspace, "members");
    let added = missing(tree, &members, &paths(workspace, "exclude"))?;
    let mut gone = Vec::new();
    for member in members {
        if is_gone(root, &member)? {
            gone.push(member);
        }
    }
    if added.is_empty() && gone.is_empty() {
        return Ok(None);
    }
    let Some(array) = workspace
        .entry("members")
        .or_insert_with(|| value(Array::new()))
        .as_array_mut()
    else {
        return Ok(None);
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
    for member in &added {
        add_member(array, member);
    }
    Ok(Some(CargoMembers {
        added,
        edit: ModuleEdit {
            new: doc.to_string(),
            old,
            path: MANIFEST.to_owned(),
        },
        gone,
    }))
}

#[cfg(test)]
mod tests {
    use super::{CargoMembers, plan_cargo_members};
    use crate::{AdoptError, SourceTree};
    use dx_test_scratch::{tempdir, write};

    const CRATE: &str = "[package]\nname = \"a\"\n";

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
            ("a/Cargo.toml", "[package\n", None),
            (
                "a/b/Cargo.toml",
                CRATE,
                Some(("a/Cargo.toml", "[workspace]\n")),
            ),
            ("a/b/Cargo.toml", CRATE, Some(("a/MODULE.bazel", ""))),
            ("a/b/Cargo.toml", CRATE, Some((".bazelignore", "a\n"))),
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
    fn a_root_without_a_readable_workspace_is_left_alone() {
        assert_eq!(plan(&[("a/Cargo.toml", CRATE)]), Ok(None));
        assert_eq!(
            plan(&[("Cargo.toml", CRATE), ("a/Cargo.toml", CRATE)]),
            Ok(None)
        );
        assert_eq!(
            plan(&[("Cargo.toml", "[workspace\n"), ("a/Cargo.toml", CRATE)]),
            Ok(None)
        );
    }
}
