use crate::error::AdoptError;
use crate::exclude::is_excluded;
use crate::families::detected_families;
use crate::source_tree::{Listing, SourceTree};
use alloc::collections::BTreeSet;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_generate::{Detected, is_config_name};

#[inline]
pub fn detected(tree: &SourceTree) -> Result<Detected, PathIoError> {
    let listing = tree.listing()?;
    let mut configs = BTreeSet::new();
    for rel in &listing.files {
        if rel.rsplit('/').next().is_some_and(is_config_name)
            && tree.root().join(rel).is_file()
            && !listing.in_nested_module(rel)
            && !in_excluded_folder(tree, &listing, rel)?
        {
            let _new = configs.insert(rel.clone());
        }
    }
    Ok(Detected {
        configs,
        families: detected_families(tree)?,
    })
}

#[inline]
pub fn selected_tools(tree: &SourceTree) -> Result<BTreeSet<String>, AdoptError> {
    let root = tree.root();
    let settings = dx_settings::load(root).map_err(|detail| AdoptError::Settings { detail })?;
    let families = detected_families(tree).map_err(|error| AdoptError::path_io(root, &error))?;
    Ok(dx_generate::selected_configs(&settings, &families)
        .iter()
        .map(|tool| tool.id.to_owned())
        .collect())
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
    use std::fs;

    #[test]
    fn the_configs_are_the_files_of_the_user_that_this_workspace_checks_with() {
        let dir = tempdir("dx-configs-");
        let root = dir.path();
        for (rel, text) in [
            (".gitignore", "/hidden/\n"),
            ("BUILD.bazel", ""),
            ("gone/ruff.toml", ""),
            ("hidden/ruff.toml", ""),
            ("nested/MODULE.bazel", ""),
            ("nested/ruff.toml", ""),
            ("notes.toml", ""),
            ("pkg/BUILD.bazel", ""),
            ("pkg/deep/biome.json", "{}"),
            ("pyproject.toml", ""),
            ("ruff.toml", ""),
            ("vendor/BUILD.bazel", "# dx:exclude\n"),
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
            ["pkg/deep/biome.json", "pyproject.toml", "ruff.toml"]
        );
        assert!(found.families.contains("toml"), "{:?}", found.families);
    }
}
