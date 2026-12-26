use core::fmt::Display;
use core::iter::once;
use std::path::Path;

use dx_error::DxError;
use dx_module_bazel::{Call, ModuleFile, Value, respell_rules_dx, rules_dx_repo_in};

use crate::AdoptError;
use crate::includes::included_modules;
use crate::module_pin::{ModuleEdit, parse_error, read_if_exists};
use crate::source_tree::SourceTree;

const MODULE_FILE: &str = "MODULE.bazel";
const MODULE_NAME: &str = "avro-cpp";
const FMT_MODULE: &str = "fmt";
const CC_MODULE: &str = "rules_cc";
const EXTENSION_BZL: &str = "@rules_dx//avro:extensions.bzl";
const EXTENSION: &str = "avro_cc";
const REPO: &str = "dx_avro_cpp";

#[derive(Debug, Default, Eq, PartialEq)]
pub struct AvroCpp {
    pub edits: Vec<ModuleEdit>,
    pub notes: Vec<String>,
}

#[derive(Default)]
struct Found {
    avro_cc: bool,
    schema: bool,
}

fn refuse(detail: impl Display) -> AdoptError {
    refuse_at(DxError::failure(detail.to_string()))
}

fn refuse_at(detail: DxError) -> AdoptError {
    AdoptError::ModulePin {
        detail,
        path: MODULE_FILE.to_owned(),
    }
}

fn scan(tree: &SourceTree) -> Result<Found, AdoptError> {
    let unlisted = |error| AdoptError::path_io(tree.root(), &error);
    let listing = tree.listing().map_err(unlisted)?;
    let visible = |rel: &str| {
        !rel.split('/').any(|name| {
            name.starts_with('.')
                || name.starts_with("bazel-")
                || matches!(name, "node_modules" | "target")
        }) && !listing.in_nested_module(rel)
    };
    let mut avro_cc = false;
    for build in tree.build_files().map_err(unlisted)?.iter() {
        if !visible(&build.rel) {
            continue;
        }
        let text = build
            .text
            .as_deref()
            .map_err(|error| AdoptError::ReadFile {
                detail: error.clone(),
                path: build.rel.clone(),
            })?;
        if text.contains("avro_cc_library") {
            let file = ModuleFile::parse_build(text)
                .map_err(|error| parse_error(&build.rel, error.line())(error))?;
            avro_cc |= file.calls_named("avro_cc_library").next().is_some();
        }
    }
    let schema = !avro_cc
        && listing.files.iter().any(|rel| {
            Path::new(rel).extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("avsc") || ext.eq_ignore_ascii_case("avdl")
            }) && visible(rel)
        });
    Ok(Found { avro_cc, schema })
}

fn overrides(file: &ModuleFile, binding: &str) -> bool {
    file.calls_named("override_repo").any(|call| {
        call.positional
            .first()
            .is_some_and(|value| *value == Value::Ident(binding.to_owned()))
            && call.named.iter().any(|pair| pair.0 == REPO)
    })
}

fn module_override<'file>(file: &'file ModuleFile, name: &str) -> Option<&'file Call> {
    file.calls()
        .iter()
        .find(|call| call.name.ends_with("_override") && call.str("module_name") == Some(name))
}

fn append(out: &mut String, block: &str) {
    let eol = if out.contains("\r\n") { "\r\n" } else { "\n" };
    if !out.ends_with('\n') {
        out.push_str(eol);
    }
    if !out.trim().is_empty() {
        out.push_str(eol);
    }
    out.push_str(&block.replace('\n', eol));
}

fn any_override<'file>(
    file: &'file ModuleFile,
    includes: &'file [ModuleFile],
    name: &str,
) -> Option<&'file Call> {
    once(file)
        .chain(includes)
        .find_map(|module| module_override(module, name))
}

fn plan_overrides(includes: &[ModuleFile], out: &mut String) -> Result<(), AdoptError> {
    let file = ModuleFile::parse(out).map_err(refuse)?;
    if any_override(&file, includes, FMT_MODULE).is_none() {
        append(
            out,
            &format!(
                "single_version_override(\n    module_name = \"{FMT_MODULE}\",\n    version = \"{}\",\n)\n",
                dx_versions::FMT_VERSION
            ),
        );
    }
    Ok(())
}

fn is_rules_dx(file: &ModuleFile) -> bool {
    file.calls_named("module")
        .any(|call| call.str("name") == Some("rules_dx"))
}

#[inline]
pub fn plan_avro_cpp(tree: &SourceTree) -> Result<AvroCpp, AdoptError> {
    let root = tree.root();
    let Some(text) = read_if_exists(root, MODULE_FILE)? else {
        return Ok(AvroCpp::default());
    };
    let found = scan(tree)?;
    if !found.avro_cc && !found.schema {
        return Ok(AvroCpp::default());
    }
    let mut modules = included_modules(root, &text)?.into_iter();
    let Some(mut file) = modules.next() else {
        return Ok(AvroCpp::default());
    };
    let includes: Vec<ModuleFile> = modules.collect();
    if is_rules_dx(&file) {
        return Ok(AvroCpp::default());
    }
    let has_dep = |module: &ModuleFile, name: &str| {
        once(module)
            .chain(&includes)
            .any(|candidate| candidate.bazel_dep(name).is_ok())
    };
    if !found.avro_cc && !has_dep(&file, CC_MODULE) {
        return Ok(AvroCpp::default());
    }
    let mut out = text.clone();
    if !has_dep(&file, MODULE_NAME) {
        out = file
            .insert_bazel_dep(MODULE_NAME, dx_versions::AVRO_CPP_VERSION)
            .map_err(refuse)?;
        file = ModuleFile::parse(&out).map_err(refuse)?;
    }
    let extension_bzl = respell_rules_dx(
        rules_dx_repo_in(once(&file).chain(&includes)).map_err(refuse)?,
        EXTENSION_BZL,
    );
    let included_override = includes.iter().any(|module| {
        module
            .extension_bindings(&extension_bzl, EXTENSION)
            .iter()
            .any(|&(name, _)| overrides(module, name))
    });
    let existing = file.extension_bindings(&extension_bzl, EXTENSION);
    let bound = existing.first().map(|&(name, _)| name.to_owned());
    if !included_override && !bound.as_deref().is_some_and(|name| overrides(&file, name)) {
        let binding = bound.clone().unwrap_or_else(|| EXTENSION.to_owned());
        let header = if bound.is_none() {
            format!("{binding} = use_extension(\"{extension_bzl}\", \"{EXTENSION}\")\n")
        } else {
            String::new()
        };
        let block = format!("{header}override_repo({binding}, {REPO} = \"{MODULE_NAME}\")\n");
        append(&mut out, &block);
    }
    let mut edits = Vec::new();
    plan_overrides(&includes, &mut out)?;
    drop(ModuleFile::parse(&out).map_err(refuse)?);
    if out != text {
        edits.push(ModuleEdit {
            new: out,
            old: text,
            path: MODULE_FILE.to_owned(),
        });
    }
    Ok(AvroCpp {
        edits,
        notes: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::{tempdir, write};

    const MODULE: &str =
        "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";
    const BUILD: &str = "avro_cc_library(\n    name = \"user_cc\",\n)\n";

    fn overrides_block() -> String {
        format!(
            "\nsingle_version_override(\n    module_name = \"fmt\",\n    version = \"{}\",\n)\n",
            dx_versions::FMT_VERSION
        )
    }

    fn paths(plan: &AvroCpp) -> Vec<&str> {
        plan.edits.iter().map(|edit| edit.path.as_str()).collect()
    }

    fn module_edit(plan: &AvroCpp) -> &ModuleEdit {
        plan.edits
            .iter()
            .find(|edit| edit.path == MODULE_FILE)
            .expect("MODULE.bazel edit")
    }

    fn apply(dir: &Path, plan: &AvroCpp) {
        for edit in &plan.edits {
            write(dir, &edit.path, &edit.new).unwrap();
        }
    }

    #[test]
    fn adds_the_dependency_and_overrides_the_first_time() {
        let dir = tempdir("avro_cpp_first");
        write(dir.path(), MODULE_FILE, MODULE).unwrap();
        write(dir.path(), "svc/BUILD.bazel", BUILD).unwrap();
        let plan = plan_avro_cpp(&SourceTree::changing(dir.path())).expect("plan");
        assert_eq!(paths(&plan), [MODULE_FILE]);
        let want = format!(
            "{MODULE}bazel_dep(name = \"avro-cpp\", version = \"{}\")\n\navro_cc = use_extension(\"@rules_dx//avro:extensions.bzl\", \"avro_cc\")\noverride_repo(avro_cc, dx_avro_cpp = \"avro-cpp\")\n{}",
            dx_versions::AVRO_CPP_VERSION,
            overrides_block()
        );
        assert_eq!(module_edit(&plan).new, want);
    }

    #[test]
    fn a_second_run_plans_nothing() {
        let renamed = MODULE.replace("\"1.0.0\"", "\"1.0.0\", repo_name = \"dx\"");
        for (module, bzl) in [
            (MODULE, "@rules_dx//avro:extensions.bzl"),
            (&renamed, "@dx//avro:extensions.bzl"),
        ] {
            let dir = tempdir("avro_cpp_again");
            write(dir.path(), MODULE_FILE, module).unwrap();
            write(dir.path(), "svc/BUILD.bazel", BUILD).unwrap();
            let plan = plan_avro_cpp(&SourceTree::changing(dir.path())).expect("plan");
            let written = ModuleFile::parse(&module_edit(&plan).new).expect("module");
            assert_eq!(written.extension_bindings(bzl, EXTENSION).len(), 1);
            apply(dir.path(), &plan);
            assert_eq!(
                plan_avro_cpp(&SourceTree::changing(dir.path())).expect("plan"),
                AvroCpp::default()
            );
        }
    }

    #[test]
    fn keeps_a_dependency_and_extension_the_user_wrote() {
        let dir = tempdir("avro_cpp_user");
        let module = format!(
            "{MODULE}bazel_dep(name = \"avro-cpp\", version = \"1.11.0\")\nx = use_extension(\"@rules_dx//avro:extensions.bzl\", \"avro_cc\")\n"
        );
        write(dir.path(), MODULE_FILE, &module).unwrap();
        write(dir.path(), "BUILD.bazel", BUILD).unwrap();
        let plan = plan_avro_cpp(&SourceTree::changing(dir.path())).expect("plan");
        assert_eq!(
            module_edit(&plan).new,
            format!(
                "{module}\noverride_repo(x, dx_avro_cpp = \"avro-cpp\")\n{}",
                overrides_block()
            )
        );
    }

    #[test]
    fn keeps_an_override_the_user_wrote() {
        let dir = tempdir("avro_cpp_archive");
        let module = format!(
            "{MODULE}archive_override(\n    module_name = \"avro-cpp\",\n    urls = [\"https://example.com/avro.tar.gz\"],\n)\n"
        );
        write(dir.path(), MODULE_FILE, &module).unwrap();
        write(dir.path(), "BUILD.bazel", BUILD).unwrap();
        let plan = plan_avro_cpp(&SourceTree::changing(dir.path())).expect("plan");
        assert_eq!(paths(&plan), [MODULE_FILE]);
        let new = ModuleFile::parse(&module_edit(&plan).new).expect("MODULE.bazel parses");
        let overrides: Vec<(&str, Option<&str>)> = new
            .calls()
            .iter()
            .filter(|call| call.name.ends_with("_override"))
            .map(|call| (call.name.as_str(), call.str("module_name")))
            .collect();
        assert_eq!(
            overrides,
            [
                ("archive_override", Some("avro-cpp")),
                ("single_version_override", Some("fmt"))
            ]
        );
    }

    #[test]
    fn an_included_file_with_everything_plans_no_edit() {
        let dir = tempdir("avro_cpp_included");
        write(dir.path(), MODULE_FILE, MODULE).unwrap();
        write(dir.path(), "BUILD.bazel", BUILD).unwrap();
        let first = plan_avro_cpp(&SourceTree::changing(dir.path())).expect("plan");
        apply(dir.path(), &first);
        let deps = module_edit(&first)
            .new
            .strip_prefix(MODULE)
            .expect("appended after the root");
        write(dir.path(), "deps.MODULE.bazel", deps).unwrap();
        let module = format!("{MODULE}include(\"//:deps.MODULE.bazel\")\n");
        write(dir.path(), MODULE_FILE, &module).unwrap();
        assert_eq!(
            plan_avro_cpp(&SourceTree::changing(dir.path())).expect("plan"),
            AvroCpp::default()
        );
    }

    #[test]
    fn an_included_dependency_and_override_are_not_planned_again() {
        let dir = tempdir("avro_cpp_included_dep");
        let module = format!("{MODULE}include(\"//:deps.MODULE.bazel\")\n");
        write(dir.path(), MODULE_FILE, &module).unwrap();
        write(
            dir.path(),
            "deps.MODULE.bazel",
            "bazel_dep(name = \"avro-cpp\", version = \"1.11.0\")\nsingle_version_override(\n    module_name = \"fmt\",\n    version = \"10.0.0\",\n)\n",
        )
        .unwrap();
        write(dir.path(), "BUILD.bazel", BUILD).unwrap();
        let plan = plan_avro_cpp(&SourceTree::changing(dir.path())).expect("plan");
        let new = &module_edit(&plan).new;
        assert!(!new.contains("bazel_dep(name = \"avro-cpp\""));
        assert!(!new.contains("module_name = \"fmt\""));
        assert!(new.contains("override_repo(avro_cc, dx_avro_cpp = \"avro-cpp\")"));
    }

    #[test]
    fn a_build_file_that_does_not_parse_is_an_error_that_names_it() {
        let dir = tempdir("avro_cpp_broken");
        write(dir.path(), MODULE_FILE, MODULE).unwrap();
        write(
            dir.path(),
            "svc/BUILD.bazel",
            "x = 1\navro_cc_library(name = = 1)\n",
        )
        .unwrap();
        let error = plan_avro_cpp(&SourceTree::changing(dir.path())).expect_err("broken");
        let AdoptError::ParseFile { path, .. } = &error else {
            panic!("{error:?}");
        };
        assert_eq!(path, "svc/BUILD.bazel");
    }

    #[test]
    fn only_a_visible_use_of_avro_in_the_main_module_fires() {
        type Files<'a> = &'a [(&'a str, &'a str)];
        const NESTED: (&str, &str) = ("sub/MODULE.bazel", "module(name = \"sub\")\n");
        const RULES_CC: &str = "bazel_dep(name = \"rules_cc\", version = \"0.2.0\")\n";
        const SCHEMA: &str = "{\"type\": \"string\"}\n";
        let with_rules_cc = format!("{MODULE}{RULES_CC}");
        let with_include = format!("{MODULE}include(\"//:deps.MODULE.bazel\")\n");
        let cases: &[(&str, &str, Files<'_>, bool)] = &[
            (
                "a nested package",
                MODULE,
                &[("a/b/c/BUILD.bazel", BUILD)],
                true,
            ),
            (
                "a call with a space before its arguments",
                MODULE,
                &[("BUILD.bazel", "avro_cc_library (name = \"u\")\n")],
                true,
            ),
            (
                "a call on the line of its load",
                MODULE,
                &[(
                    "BUILD",
                    "load(\"@rules_dx//avro:defs.bzl\", \"avro_cc_library\"); avro_cc_library(name = \"u\")\n",
                )],
                true,
            ),
            (
                "a schema with rules_cc",
                &with_rules_cc,
                &[("svc/user.avsc", SCHEMA)],
                true,
            ),
            (
                "a schema with rules_cc in an include",
                &with_include,
                &[("deps.MODULE.bazel", RULES_CC), ("svc/user.avsc", SCHEMA)],
                true,
            ),
            (
                "a schema without rules_cc",
                MODULE,
                &[("svc/user.avsc", SCHEMA)],
                false,
            ),
            (
                "a schema in a nested module",
                &with_rules_cc,
                &[NESTED, ("sub/user.avdl", "protocol P {}\n")],
                false,
            ),
            (
                "a call in a nested module",
                MODULE,
                &[NESTED, ("sub/BUILD.bazel", BUILD)],
                false,
            ),
            (
                "rules_dx itself",
                "module(name = \"rules_dx\")\n",
                &[("BUILD.bazel", BUILD)],
                false,
            ),
            (
                "another avro rule",
                MODULE,
                &[("BUILD.bazel", "avro_library(name = \"u\")\n")],
                false,
            ),
        ];
        for &(name, module, files, fires) in cases {
            let dir = tempdir("avro_cpp_fires");
            write(dir.path(), MODULE_FILE, module).unwrap();
            for &(path, text) in files {
                write(dir.path(), path, text).unwrap();
            }
            let plan = plan_avro_cpp(&SourceTree::changing(dir.path())).expect("plan");
            if fires {
                assert!(
                    module_edit(&plan)
                        .new
                        .contains("override_repo(avro_cc, dx_avro_cpp = \"avro-cpp\")"),
                    "{name}"
                );
            } else {
                assert_eq!(plan, AvroCpp::default(), "{name}");
            }
        }
    }
}
