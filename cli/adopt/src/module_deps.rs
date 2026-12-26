use alloc::collections::BTreeSet;
use std::path::Path;

use dx_atomic_fs::path_io::PathIoError;
use dx_error::{DxError, Location};

use crate::AdoptError;
use crate::includes::included_modules;

#[inline]
pub fn module_deps(root: &Path) -> Result<BTreeSet<String>, AdoptError> {
    named_calls(root, &["bazel_dep", "module"])
}

#[inline]
pub fn is_rules_dx_root(root: &Path) -> Result<bool, AdoptError> {
    Ok(named_calls(root, &["module"])?.contains("rules_dx"))
}

pub(crate) fn rules_dx_repo(root: &Path) -> Result<String, AdoptError> {
    dx_module_bazel::rules_dx_repo(root).map_err(|detail| AdoptError::LoadModuleFile { detail })
}

#[inline]
pub fn module_text(root: &Path) -> Result<String, AdoptError> {
    dx_module_bazel::read_module(&root.join("MODULE.bazel"))
        .map_err(|error| unreadable(root, &error))
}

fn unreadable(root: &Path, error: &PathIoError) -> AdoptError {
    AdoptError::LoadModuleFile {
        detail: DxError::failure(error.to_string())
            .with_location(Some(Location::within(root, error.path()))),
    }
}

fn named_calls(root: &Path, call_names: &[&str]) -> Result<BTreeSet<String>, AdoptError> {
    Ok(included_modules(root, &module_text(root)?)?
        .iter()
        .flat_map(dx_module_bazel::ModuleFile::calls)
        .filter(|call| call_names.contains(&call.name.as_str()))
        .filter_map(|call| call.str("name").map(str::to_owned))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_an_absent_module_file_names_nothing() {
        let scratch = dx_test_scratch::tempdir("dx-module-deps-");
        let root = scratch.path();
        let module = root.join("MODULE.bazel");
        assert_eq!(module_deps(root), Ok(BTreeSet::new()));
        assert_eq!(is_rules_dx_root(root), Ok(false));
        fs::write(
            &module,
            "module(name = \"rules_dx\")\nbazel_dep(name = \"a\", version = \"1\")\n",
        )
        .expect("module");
        assert_eq!(
            module_deps(root),
            Ok(BTreeSet::from(["a".to_owned(), "rules_dx".to_owned()]))
        );
        assert_eq!(is_rules_dx_root(root), Ok(true));
        fs::write(&module, "bazel_dep(\n").expect("broken");
        let broken = [module_deps(root).err(), is_rules_dx_root(root).err()];
        fs::remove_file(&module).expect("remove");
        fs::create_dir_all(&module).expect("folder");
        let unreadable = [module_deps(root).err(), is_rules_dx_root(root).err()];
        for error in broken.into_iter().chain(unreadable) {
            let place = error.as_ref().and_then(AdoptError::location);
            assert_eq!(
                place.as_ref().map(Location::file),
                Some("MODULE.bazel"),
                "{error:?}"
            );
        }
    }
}
