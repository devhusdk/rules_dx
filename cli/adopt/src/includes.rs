use std::fs::read_to_string;
use std::io;
use std::path::Path;

use dx_error::{DxError, ErrorKind, Location};
use dx_module_bazel::{MODULE_BAZEL, ModuleFile, include_rel, load_with_includes_labeled};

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
    read_include(root, label, &refused, &|rel, error| {
        read_error(root, rel)(error)
    })
}

#[inline]
pub fn included_modules(root: &Path, text: &str) -> Result<Vec<ModuleFile>, AdoptError> {
    Ok(included_module_files(root, text)?
        .into_iter()
        .map(|(_, module)| module)
        .collect())
}

#[inline]
pub fn included_module_files(
    root: &Path,
    text: &str,
) -> Result<Vec<(String, ModuleFile)>, AdoptError> {
    load_with_includes_labeled(text, &|label| module_include(root, label))
        .map_err(|error| error.into_error(refused))?
        .into_iter()
        .map(|(label, module)| {
            let rel = match label {
                None => MODULE_BAZEL.to_owned(),
                Some(include) => {
                    include_rel("", &include).map_err(|detail| refused(DxError::failure(detail)))?
                }
            };
            Ok((rel, module))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avro_cpp::plan_avro_cpp;
    use crate::loaded_deps::plan_loaded_deps;
    use crate::module_deps::{is_rules_dx_root, module_deps};
    use crate::module_pin::plan_rules_dx_version;
    use crate::source_tree::SourceTree;
    use crate::version::read_module_dependency;
    use std::fs::{create_dir_all, write};

    type Reader = fn(&Path, &str) -> Option<AdoptError>;

    const READERS: [(&str, Reader); 7] = [
        ("included_modules", |root, text| {
            included_modules(root, text).err()
        }),
        ("plan_avro_cpp", |root, _| {
            plan_avro_cpp(&SourceTree::changing(root)).err()
        }),
        ("plan_rules_dx_version", |root, _| {
            plan_rules_dx_version(root, "0.0.2").err()
        }),
        ("read_module_dependency", |root, _| {
            read_module_dependency(root).err()
        }),
        ("module_deps", |root, _| module_deps(root).err()),
        ("is_rules_dx_root", |root, _| is_rules_dx_root(root).err()),
        ("plan_loaded_deps", |root, _| {
            plan_loaded_deps(&SourceTree::changing(root)).err()
        }),
    ];

    #[test]
    fn a_faulty_include_is_refused_and_a_failing_disk_is_a_read_error() {
        let scratch = dx_test_scratch::tempdir("dx-includes-");
        let root = scratch.path();
        create_dir_all(root.join("dir.MODULE.bazel")).expect("dir");
        write(root.join("good.MODULE.bazel"), "bazel_dep(name = \"a\")\n").expect("good");
        write(root.join("more.MODULE.bazel"), "bazel_dep(name = \"b\")\n").expect("more");
        write(root.join("latin1.MODULE.bazel"), b"# caf\xe9\n").expect("latin1");
        write(root.join("open.MODULE.bazel"), "bazel_dep(\n").expect("open");
        write(
            root.join("BUILD.bazel"),
            "avro_cc_library(name = \"events\")\n",
        )
        .expect("build");
        let module = |label: &str| {
            format!(
                "bazel_dep(name = \"rules_dx\", version = \"0.0.1\")\ninclude(\"//:good.MODULE.bazel\")\ninclude(\"{label}\")\n"
            )
        };
        for (label, unreadable, at, want) in [
            (
                "//:gone.MODULE.bazel",
                false,
                Some("gone.MODULE.bazel"),
                "cannot read included //:gone.MODULE.bazel: ",
            ),
            (
                "//:latin1.MODULE.bazel",
                false,
                Some("latin1.MODULE.bazel"),
                "cannot read included //:latin1.MODULE.bazel: ",
            ),
            ("//../x:y.MODULE.bazel", false, None, "leaves the workspace"),
            ("//:open.MODULE.bazel", false, None, "MODULE.bazel"),
            (
                "//:dir.MODULE.bazel",
                true,
                Some("dir.MODULE.bazel"),
                "dir.MODULE.bazel",
            ),
        ] {
            let text = module(label);
            write(root.join(MODULE_BAZEL), &text).expect("module");
            for (reader, read) in READERS {
                let error = read(root, &text).expect(reader);
                let failed_disk = match error {
                    AdoptError::LoadModuleFile { ref detail } => detail.kind() == ErrorKind::Infra,
                    AdoptError::ReadFile { .. } => true,
                    _ => false,
                };
                assert_eq!(failed_disk, unreadable, "{reader} {label}: {error}");
                assert!(
                    error.to_string().contains(want),
                    "{reader} {label}: {error}"
                );
                if let Some(at) = at {
                    assert_eq!(
                        error.location(),
                        Some(Location::new(at)),
                        "{reader} {label}"
                    );
                }
            }
        }
        let text = module("//:more.MODULE.bazel");
        write(root.join(MODULE_BAZEL), &text).expect("module");
        assert_eq!(included_modules(root, &text).expect("loads").len(), 3);
        for (reader, read) in READERS {
            assert_eq!(read(root, &text), None, "{reader}");
        }
    }
}
