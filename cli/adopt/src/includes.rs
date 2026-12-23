use std::fs::read_to_string;
use std::io;
use std::path::Path;

use dx_error::{DxError, ErrorKind, Location};
use dx_module_bazel::{MODULE_BAZEL, ModuleFile, include_rel, load_with_includes};

use crate::AdoptError;
use crate::module_pin::read_error;

pub(crate) fn read_include<E>(
    root: &Path,
    label: &str,
    refused: &dyn Fn(DxError) -> E,
    unreadable: &dyn Fn(&str, io::Error) -> E,
) -> Result<String, E> {
    let rel = include_rel("", label).map_err(|detail| refused(DxError::failure(detail)))?;
    read_to_string(root.join(&rel)).map_err(|error| {
        if ErrorKind::of_io(&error) == ErrorKind::Infra {
            unreadable(&rel, error)
        } else {
            refused(
                DxError::failure(format!("cannot read included {label}: {error}"))
                    .with_location(Some(Location::new(rel.as_str()))),
            )
        }
    })
}

pub(crate) fn include_text(root: &Path, label: &str) -> Result<String, DxError> {
    read_include(root, label, &|detail| detail, &|rel, error| {
        DxError::infra(format!("cannot read included {label}: {error}"))
            .with_location(Some(Location::new(rel)))
    })
}

fn refused(detail: DxError) -> AdoptError {
    AdoptError::ModulePin {
        detail,
        path: MODULE_BAZEL.to_owned(),
    }
}

pub(crate) fn module_include(root: &Path, label: &str) -> Result<String, AdoptError> {
    read_include(root, label, &refused, &|rel, error| read_error(rel)(error))
}

#[inline]
pub fn included_modules(root: &Path, text: &str) -> Result<Vec<ModuleFile>, AdoptError> {
    load_with_includes(text, &|label| module_include(root, label))
        .map_err(|error| error.into_error(refused))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{create_dir_all, write};

    #[test]
    fn a_faulty_include_is_refused_and_a_failing_disk_is_a_read_error() {
        let scratch = dx_test_scratch::tempdir("dx-includes-");
        let root = scratch.path();
        create_dir_all(root.join("dir.MODULE.bazel")).expect("dir");
        write(root.join("good.MODULE.bazel"), "bazel_dep(name = \"a\")\n").expect("good");
        write(root.join("latin1.MODULE.bazel"), b"# caf\xe9\n").expect("latin1");
        write(root.join("open.MODULE.bazel"), "bazel_dep(\n").expect("open");
        for (label, unreadable, want) in [
            (
                "//:gone.MODULE.bazel",
                false,
                "cannot read included //:gone.MODULE.bazel: ",
            ),
            (
                "//:latin1.MODULE.bazel",
                false,
                "cannot read included //:latin1.MODULE.bazel: ",
            ),
            ("//../x:y.MODULE.bazel", false, "leaves the workspace"),
            ("//:open.MODULE.bazel", false, "MODULE.bazel: "),
            ("//:dir.MODULE.bazel", true, "dir.MODULE.bazel"),
        ] {
            let text = format!("include(\"//:good.MODULE.bazel\")\ninclude(\"{label}\")\n");
            let error = included_modules(root, &text).expect_err(label);
            assert_eq!(
                matches!(error, AdoptError::ReadFile { .. }),
                unreadable,
                "{label}: {error}"
            );
            assert!(error.to_string().contains(want), "{label}: {error}");
        }
        let loaded = included_modules(root, "include(\"//:good.MODULE.bazel\")\n").expect("loads");
        assert_eq!(loaded.len(), 2);
    }
}
