use crate::error::AdoptError;
use crate::exclude::is_excluded;
use crate::families::detected_families;
use crate::load_graph::bazelrc_flag_names;
use crate::source_tree::{Listing, SourceTree};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_ecosystems::name_matches;
use dx_generate::{Detected, SyncError, is_clippy_name, is_listed_name, is_unread_name};
use std::fs;
use std::path::Path;

#[inline]
pub fn detected(tree: &SourceTree) -> Result<Detected, SyncError> {
    let listing = tree.listing()?;
    let mut configs = BTreeSet::new();
    for rel in &listing.files {
        let Some(name) = rel
            .rsplit('/')
            .next()
            .filter(|name| is_listed_name(name) || is_unread_name(name))
        else {
            continue;
        };
        if is_there(&tree.root().join(rel), name)?
            && !listing.in_nested_module(rel)
            && !in_excluded_folder(tree, &listing, rel)?
        {
            let _new = configs.insert(rel.clone());
        }
    }
    Ok(Detected {
        configs,
        families: detected_families(tree)?,
        flags: bazelrc_flag_names(tree.root()),
    })
}

#[inline]
pub fn old_formats(
    tree: &SourceTree,
    patterns: &[String],
    together: bool,
) -> Result<Vec<String>, PathIoError> {
    let listing = tree.listing()?;
    let mut picked: BTreeMap<&str, (usize, Vec<String>)> = BTreeMap::new();
    for rel in &listing.files {
        let dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
        let Some(rank) = patterns
            .iter()
            .position(|pattern| is_named(pattern, rel))
            .map(|rank| if together { 0 } else { rank })
        else {
            continue;
        };
        if picked.get(dir).is_some_and(|best| best.0 < rank)
            || is_test_data(dir)
            || !tree.root().join(rel).is_file()
            || listing.in_nested_module(rel)
            || in_excluded_folder(tree, &listing, rel)?
        {
            continue;
        }
        let best = picked.entry(dir).or_insert((rank, Vec::new()));
        if best.0 > rank {
            *best = (rank, Vec::new());
        }
        best.1.push(rel.clone());
    }
    let mut found: Vec<String> = picked.into_values().flat_map(|best| best.1).collect();
    found.sort();
    Ok(found)
}

fn is_named(pattern: &str, rel: &str) -> bool {
    let mut names = rel.rsplit('/');
    pattern
        .rsplit('/')
        .all(|part| names.next().is_some_and(|name| name_matches(part, name)))
}

fn is_test_data(dir: &str) -> bool {
    let parts: Vec<&str> = dir.split('/').collect();
    parts
        .iter()
        .any(|part| matches!(*part, "testdata" | "fixtures"))
        || parts
            .windows(3)
            .any(|window| matches!(*window, ["src", _, "resources"]))
}

#[inline]
pub fn selected_tools(tree: &SourceTree) -> Result<BTreeSet<String>, AdoptError> {
    let root = tree.root();
    let settings = dx_settings::load(root).map_err(|detail| AdoptError::Settings { detail })?;
    let families = detected_families(tree).map_err(|error| AdoptError::Generate {
        detail: error.in_workspace(root),
    })?;
    Ok(dx_generate::selected_configs(&settings, &families)
        .iter()
        .map(|tool| tool.id.to_owned())
        .collect())
}

fn is_there(path: &Path, name: &str) -> Result<bool, PathIoError> {
    if path.is_file() || !is_clippy_name(name) {
        return Ok(path.is_file());
    }
    let found =
        path_io::if_exists(fs::symlink_metadata(path)).map_err(|source| PathIoError::Read {
            path: path.to_path_buf(),
            source,
        })?;
    Ok(found.is_some_and(|metadata| !metadata.is_dir()))
}

fn in_excluded_folder(
    tree: &SourceTree,
    listing: &Listing,
    rel: &str,
) -> Result<bool, PathIoError> {
    let mut dir = rel;
    while let Some((parent, _)) = dir.rsplit_once('/') {
        for name in ["BUILD.bazel", "BUILD"] {
            let build = format!("{parent}/{name}");
            if listing.has(&build)
                && path_io::read_if_exists(&tree.root().join(&build))?
                    .is_some_and(|text| is_excluded(&String::from_utf8_lossy(&text)))
            {
                return Ok(true);
            }
        }
        dir = parent;
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::{tempdir, write};

    #[test]
    fn the_configs_are_the_files_of_the_user_that_this_workspace_checks_with() {
        let dir = tempdir("dx-configs-");
        let root = dir.path();
        for (rel, text) in [
            (".config/rubocop/config.yml", ""),
            (".bazelrc", "import %workspace%/more.bazelrc\n"),
            (".gitignore", "/hidden/\n"),
            (".regal/config.yaml", ""),
            ("BUILD.bazel", ""),
            ("gone/ruff.toml", ""),
            (
                "more.bazelrc",
                "build --@rules_dx//config:config_ty=//:ty\n",
            ),
            ("hidden/ruff.toml", ""),
            ("nested/MODULE.bazel", ""),
            ("nested/ruff.toml", ""),
            ("notes.toml", ""),
            ("pkg/.prettierrc.mjs", ""),
            ("pkg/.stylelintrc.yaml", ""),
            ("pkg/BUILD.bazel", ""),
            ("pkg/deep/biome.json", "{}"),
            ("pkg/deep/go.mod", "module deep\n"),
            ("pyproject.toml", ""),
            ("ruff.toml", ""),
            ("vendor/BUILD.bazel", "# dx:exclude\n"),
            ("vendor/deep/.stylelintrc.yaml", ""),
            ("vendor/deep/ruff.toml", ""),
        ] {
            write(root, rel, text).unwrap();
        }
        dx_test_git::init_main(root, root);
        drop(dx_test_git::git_ok(root, root, &["add", "."]));
        fs::remove_file(root.join("gone/ruff.toml")).unwrap();
        let found = detected(&SourceTree::settled(root)).unwrap();
        assert_eq!(
            found.configs.iter().map(String::as_str).collect::<Vec<_>>(),
            [
                ".config/rubocop/config.yml",
                ".regal/config.yaml",
                "pkg/.prettierrc.mjs",
                "pkg/.stylelintrc.yaml",
                "pkg/deep/biome.json",
                "pkg/deep/go.mod",
                "pyproject.toml",
                "ruff.toml"
            ]
        );
        assert!(found.families.contains("toml"), "{:?}", found.families);
        assert_eq!(
            found.flags.unwrap(),
            BTreeSet::from(["@rules_dx//config:config_ty".to_owned()])
        );
    }

    #[test]
    fn old_formats_are_the_first_match_of_each_folder_or_all_of_them_together() {
        let dir = tempdir("dx-old-formats-");
        let root = dir.path();
        for rel in [
            "app/build.gradle",
            "app/pom.xml",
            "app/src/test/resources/demo/pom.xml",
            "nested/MODULE.bazel",
            "nested/pom.xml",
            "net/deps/a.txt",
            "net/deps/more/b.txt",
            "pom.xml",
            "net/a.csproj",
            "net/b.csproj",
            "testdata/pom.xml",
        ] {
            write(root, rel, "").unwrap();
        }
        write(root, "vendor/BUILD.bazel", "# dx:exclude\n").unwrap();
        write(root, "vendor/pom.xml", "").unwrap();
        dx_test_git::init_main(root, root);
        drop(dx_test_git::git_ok(root, root, &["add", "."]));
        let patterns = ["build.gradle", "pom.xml", "*.csproj", "deps/*.txt"].map(str::to_owned);
        for (together, more) in [(false, None), (true, Some("app/pom.xml"))] {
            let mut expected = vec![
                "app/build.gradle",
                "net/a.csproj",
                "net/b.csproj",
                "net/deps/a.txt",
                "pom.xml",
            ];
            expected.extend(more);
            expected.sort_unstable();
            assert_eq!(
                old_formats(&SourceTree::settled(root), &patterns, together).unwrap(),
                expected
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_clippy_config_that_leads_nowhere_is_still_found() {
        let dir = tempdir("dx-configs-dangling-");
        let root = dir.path();
        for rel in ["gone/clippy.toml", "pkg/lib.rs"] {
            write(root, rel, "").unwrap();
        }
        for rel in ["pkg/.clippy.toml", "pkg/ruff.toml"] {
            std::os::unix::fs::symlink("missing.toml", root.join(rel)).unwrap();
        }
        dx_test_git::init_main(root, root);
        drop(dx_test_git::git_ok(root, root, &["add", "."]));
        fs::remove_file(root.join("gone/clippy.toml")).unwrap();
        let found = detected(&SourceTree::settled(root)).unwrap();
        assert_eq!(
            found.configs.iter().map(String::as_str).collect::<Vec<_>>(),
            ["pkg/.clippy.toml"]
        );
    }
}
