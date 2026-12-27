use alloc::collections::BTreeSet;
use core::fmt::Display;

use dx_error::DxError;
use dx_module_bazel::{Arg, ExtensionUse, ModuleFile, NewTag, RepoImport};
use dx_path::label::repo_of;

use crate::AdoptError;
use crate::includes::included_modules;
use crate::load_graph::build_file_labels;
use crate::lock_hubs::LockHubs;
use crate::module_deps::{is_rules_dx_root, module_deps};
use crate::module_pin::{ModuleEdit, read_if_exists};
use crate::preflight::RULES_DX_DEPS;
use crate::source_tree::SourceTree;

const MODULE_FILE: &str = "MODULE.bazel";
const JS_MODULE: &str = "aspect_rules_js";
const TS_MODULE: &str = "aspect_rules_ts";
const TS_COMPILER: &str = "npm_typescript";
const TS_EXTENSION: &str = "typescript";
const TS_BINDING: &str = "rules_ts";
const RS_MODULE: &str = "rules_rs";
const PROST_REPO: &str = "rules_rust_prost";

fn refuse(detail: impl Display) -> AdoptError {
    refuse_at(DxError::failure(detail.to_string()))
}

fn refuse_at(detail: DxError) -> AdoptError {
    AdoptError::ModulePin {
        detail,
        path: MODULE_FILE.to_owned(),
    }
}

#[inline]
pub fn plan_loaded_deps(tree: &SourceTree) -> Result<LockHubs, AdoptError> {
    let root = tree.root();
    let Some(text) = read_if_exists(root, MODULE_FILE)? else {
        return Ok(LockHubs::default());
    };
    let declared = module_deps(root)?;
    let labels = build_file_labels(tree).map_err(refuse_at)?;
    let loaded: BTreeSet<&str> = labels
        .loads
        .iter()
        .filter_map(|label| repo_of(label))
        .collect();
    let named: BTreeSet<&str> = labels
        .named
        .iter()
        .filter_map(|label| repo_of(label))
        .collect();
    let modules = included_modules(root, &text)?;
    let mut notes = Vec::new();
    let mut links_npm = false;
    for module in &modules {
        match module.npm_translate_locks() {
            Ok(locks) => links_npm |= locks.iter().any(|lock| loaded.contains(lock.name)),
            Err(error) if !declared.contains(JS_MODULE) => notes.push(format!(
                "{error}; cannot tell whether {MODULE_FILE} needs bazel_dep {JS_MODULE}"
            )),
            Err(_) => {}
        }
    }
    let repo_of_module = |name: &'static str| {
        modules
            .iter()
            .find_map(|module| module.repo_name(name))
            .unwrap_or(name)
    };
    let defined = |repo: &str| modules.iter().any(|module| module.defines_repo(repo));
    let needs_prost = loaded.contains(PROST_REPO) && !defined(PROST_REPO);
    let needs_ts_compiler =
        loaded.contains(TS_MODULE) && !is_rules_dx_root(root)? && !defined(TS_COMPILER);
    let mut new = text.clone();
    for &(name, version) in RULES_DX_DEPS {
        let needed = loaded.contains(name)
            || (name == JS_MODULE && links_npm)
            || (name == RS_MODULE && needs_prost);
        let label = named.contains(name) && !defined(name);
        if !(needed || label) || declared.contains(name) {
            continue;
        }
        new = ModuleFile::parse(&new)
            .and_then(|file| file.insert_bazel_dep(name, version))
            .map_err(refuse)?;
        notes.push(format!(
            "BUILD files use {name}; {MODULE_FILE} needs bazel_dep {name} {version}"
        ));
    }
    if needs_ts_compiler {
        let ts_repo = repo_of_module(TS_MODULE);
        let deps = NewTag {
            args: vec![
                (
                    "integrity".to_owned(),
                    Arg::Str(dx_versions::TYPESCRIPT_INTEGRITY.to_owned()),
                ),
                (
                    "version".to_owned(),
                    Arg::Str(dx_versions::TYPESCRIPT_VERSION.to_owned()),
                ),
            ],
            name: "deps".to_owned(),
        };
        new = ModuleFile::parse(&new)
            .and_then(|file| {
                file.insert_extension_block(
                    ExtensionUse {
                        binding: TS_BINDING,
                        bzl: &format!("@{ts_repo}//ts:extensions.bzl"),
                        isolate: false,
                        name: TS_EXTENSION,
                    },
                    &[deps],
                    &[RepoImport::unrenamed(TS_COMPILER)],
                )
            })
            .map_err(refuse)?;
        notes.push(format!(
            "BUILD files load TypeScript rules; {MODULE_FILE} needs use_repo {TS_COMPILER} from the {TS_MODULE} {TS_EXTENSION} extension"
        ));
    }
    if needs_prost {
        new = ModuleFile::parse(&new)
            .and_then(|file| {
                let rs_repo = repo_of_module(RS_MODULE);
                file.insert_extension_block(
                    ExtensionUse {
                        binding: PROST_REPO,
                        bzl: &format!("@{rs_repo}//rs:{PROST_REPO}.bzl"),
                        isolate: false,
                        name: PROST_REPO,
                    },
                    &[],
                    &[RepoImport::unrenamed(PROST_REPO)],
                )
            })
            .map_err(refuse)?;
        notes.push(format!(
            "BUILD files load from {PROST_REPO}; {MODULE_FILE} needs use_repo {PROST_REPO} from the {RS_MODULE} {PROST_REPO} extension"
        ));
    }
    let edit = (new != text).then(|| ModuleEdit {
        new,
        old: text,
        path: MODULE_FILE.to_owned(),
    });
    Ok(LockHubs { edit, notes })
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, write};

    use super::*;

    const MODULE: &str =
        "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";

    fn plan(files: &[(&str, &str)]) -> LockHubs {
        let dir = dx_test_scratch::tempdir("loaded-deps");
        for &(rel, text) in files {
            let path = dir.path().join(rel);
            create_dir_all(path.parent().expect("parent")).expect("mkdir");
            write(path, text).expect("write");
        }
        plan_loaded_deps(&SourceTree::changing(dir.path())).expect("plan")
    }

    fn version(name: &str) -> &'static str {
        RULES_DX_DEPS
            .iter()
            .find(|&&(dep, _)| dep == name)
            .map(|&(_, version)| version)
            .expect("pinned")
    }

    #[test]
    fn loaded_rule_sets_get_a_bazel_dep_at_the_rules_dx_pin() {
        let hubs = plan(&[
            ("MODULE.bazel", MODULE),
            (
                "web/BUILD.bazel",
                "load(\"@aspect_rules_js//js:defs.bzl\", \"js_library\")\nload(\"@vendored//:defs.bzl\", \"npm_link_all_packages\")\n",
            ),
            (
                "ts/BUILD",
                "load(\"@aspect_rules_ts//ts:defs.bzl\", \"ts_project\")\nload(\"@aspect_rules_js//npm:defs.bzl\", \"npm_package\")\nload(\"//tools:defs.bzl\", \"x\")\n",
            ),
        ]);
        let edit = hubs.edit.expect("edit");
        assert_eq!(
            edit.new,
            format!(
                "{MODULE}bazel_dep(name = \"aspect_rules_js\", version = \"{}\")\nbazel_dep(name = \"aspect_rules_ts\", version = \"{}\")\n{}",
                version("aspect_rules_js"),
                version("aspect_rules_ts"),
                ts_block(),
            )
        );
        assert_eq!(hubs.notes.len(), 3, "{:?}", hubs.notes);
    }

    #[test]
    fn a_label_gets_a_bazel_dep_when_nothing_else_names_its_repository() {
        let build = (
            "api/BUILD.bazel",
            "load(\"@rules_dx//protobuf:defs.bzl\", \"protobuf_library\")\n\nprotobuf_library(\n    name = \"api_proto\",\n    srcs = [\"api.proto\"],\n    deps = [\"@protobuf//:timestamp_proto\"],\n)\n",
        );
        let hubs = plan(&[("MODULE.bazel", MODULE), build]);
        assert_eq!(
            hubs.edit.expect("edit").new,
            format!(
                "{MODULE}bazel_dep(name = \"protobuf\", version = \"{}\")\n",
                version("protobuf")
            )
        );
        for line in [
            "bazel_dep(name = \"protobuf\", version = \"30.0\")\n",
            "use_repo(ext, \"protobuf\")\n",
        ] {
            let module = format!("{MODULE}{line}");
            assert_eq!(
                plan(&[("MODULE.bazel", module.as_str()), build]).edit,
                None,
                "{line}"
            );
        }
    }

    #[test]
    fn computed_toolchain_registrations_do_not_block_the_plan() {
        let computed = "register_toolchains(*TOOLCHAINS)\n";
        let module = format!("{MODULE}{computed}");
        let hubs = plan(&[
            ("MODULE.bazel", module.as_str()),
            (
                "web/BUILD.bazel",
                "load(\"@aspect_rules_js//js:defs.bzl\", \"js_library\")\n",
            ),
        ]);
        assert_eq!(
            hubs.edit.expect("edit").new,
            format!(
                "{MODULE}bazel_dep(name = \"aspect_rules_js\", version = \"{}\")\n{computed}",
                version("aspect_rules_js"),
            )
        );
    }

    #[test]
    fn a_computed_npm_lock_is_noted_only_when_it_decides_a_bazel_dep() {
        let npm = "npm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = NAME)\n";
        let declared = format!("bazel_dep(name = \"{JS_MODULE}\", version = \"1.0.0\")\n");
        for (module, noted) in [
            (format!("{MODULE}{npm}"), true),
            (format!("{MODULE}{declared}{npm}"), false),
        ] {
            let hubs = plan(&[("MODULE.bazel", module.as_str())]);
            assert!(hubs.edit.is_none(), "{module}");
            assert_eq!(
                hubs.notes.iter().any(|note| note.contains(JS_MODULE)),
                noted,
                "{:?}",
                hubs.notes
            );
        }
    }

    fn ts_block() -> String {
        format!(
            "\nrules_ts = use_extension(\"@aspect_rules_ts//ts:extensions.bzl\", \"typescript\")\nrules_ts.deps(\n    integrity = \"{}\",\n    version = \"{}\",\n)\nuse_repo(rules_ts, \"npm_typescript\")\n",
            dx_versions::TYPESCRIPT_INTEGRITY,
            dx_versions::TYPESCRIPT_VERSION,
        )
    }

    #[test]
    fn rules_dx_typescript_loads_need_no_module_lines() {
        let hubs = plan(&[
            ("MODULE.bazel", MODULE),
            (
                "web/BUILD.bazel",
                "load(\"@rules_dx//typescript:defs.bzl\", \"typescript_library\")\n",
            ),
        ]);
        assert!(hubs.edit.is_none(), "{:?}", hubs.edit.map(|edit| edit.new));
        assert!(hubs.notes.is_empty(), "{:?}", hubs.notes);
    }

    #[test]
    fn an_imported_compiler_repository_is_left_alone() {
        for module in [
            format!("{MODULE}include(\"//:ts.MODULE.bazel\")\n"),
            format!(
                "{MODULE}bazel_dep(name = \"aspect_rules_ts\", version = \"{}\")\nts = use_extension(\"@aspect_rules_ts//ts:extensions.bzl\", \"typescript\")\nuse_repo(ts, \"npm_typescript\")\n",
                version("aspect_rules_ts")
            ),
        ] {
            let hubs = plan(&[
                ("MODULE.bazel", module.as_str()),
                (
                    "ts.MODULE.bazel",
                    "typescript = use_extension(\"@aspect_rules_ts//ts:extensions.bzl\", \"typescript\")\nuse_repo(typescript, \"npm_typescript\")\n",
                ),
                (
                    "web/BUILD.bazel",
                    "load(\"@aspect_rules_ts//ts:defs.bzl\", \"ts_project\")\nload(\"@rules_dx//typescript:defs.bzl\", \"typescript_library\")\n",
                ),
            ]);
            let new = hubs.edit.map(|edit| edit.new);
            assert!(
                new.as_deref()
                    .is_none_or(|text| !text.contains("rules_ts = use_extension")),
                "{new:?}"
            );
        }
    }

    fn npm_hub() -> (&'static str, String) {
        let hub = dx_families::hub("npm").expect("npm hub");
        let lock = hub.lock.as_deref().expect("npm lock");
        let name = hub.hub.as_str();
        (
            name,
            format!(
                "npm = use_extension(\"@rules_dx//javascript:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(\n    name = \"{name}\",\n    pnpm_lock = \"//:{lock}\",\n)\nuse_repo(npm, \"{name}\")\n"
            ),
        )
    }

    #[test]
    fn loads_from_an_npm_hub_get_aspect_rules_js() {
        let (name, block) = npm_hub();
        let module = format!("{MODULE}include(\"//:js.MODULE.bazel\")\n");
        let build = format!("load(\"@{name}//:defs.bzl\", \"npm_link_all_packages\")\n");
        let hubs = plan(&[
            ("MODULE.bazel", module.as_str()),
            ("js.MODULE.bazel", block.as_str()),
            ("BUILD.bazel", build.as_str()),
        ]);
        let edit = hubs.edit.expect("edit");
        assert_eq!(
            edit.new,
            format!(
                "{MODULE}bazel_dep(name = \"aspect_rules_js\", version = \"{}\")\ninclude(\"//:js.MODULE.bazel\")\n",
                version("aspect_rules_js")
            )
        );
    }

    #[test]
    fn an_npm_hub_nothing_loads_from_adds_no_dep() {
        let module = format!("{MODULE}{}", npm_hub().1);
        let hubs = plan(&[
            ("MODULE.bazel", module.as_str()),
            (
                "BUILD.bazel",
                "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\n",
            ),
        ]);
        assert_eq!(hubs.edit, None);
    }

    #[test]
    fn declared_and_unpinned_repos_are_left_alone() {
        let hubs = plan(&[
            (
                "MODULE.bazel",
                "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\ninclude(\"//:js.MODULE.bazel\")\n",
            ),
            (
                "js.MODULE.bazel",
                "bazel_dep(name = \"aspect_rules_js\", version = \"0.1.0\")\n",
            ),
            (
                "BUILD.bazel",
                "load(\"@aspect_rules_js//js:defs.bzl\", \"js_library\")\nload(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\nload(\"@app//:defs.bzl\", \"x\")\nload(\"@somewhere_else//:defs.bzl\", \"y\")\n",
            ),
        ]);
        assert_eq!(hubs.edit, None);
        assert!(hubs.notes.is_empty(), "{:?}", hubs.notes);
    }

    #[test]
    fn ignored_directories_are_not_read() {
        let hubs = plan(&[
            ("MODULE.bazel", MODULE),
            ("REPO.bazel", "ignore_directories([\"vendor\"])\n"),
            (
                "vendor/BUILD.bazel",
                "load(\"@aspect_rules_ts//ts:defs.bzl\", \"ts_project\")\n",
            ),
        ]);
        assert_eq!(hubs.edit, None);
    }

    const PROST_BLOCK: &str = "\nrules_rust_prost = use_extension(\"@rules_rs//rs:rules_rust_prost.bzl\", \"rules_rust_prost\")\nuse_repo(rules_rust_prost, \"rules_rust_prost\")\n";
    const PROST_LOAD: &str = "load(\"@rules_rust_prost//:defs.bzl\", \"rust_prost_library\")\n";

    #[test]
    fn prost_loads_get_rules_rs_and_the_compat_repo() {
        let hubs = plan(&[("MODULE.bazel", MODULE), ("api/BUILD.bazel", PROST_LOAD)]);
        let edit = hubs.edit.expect("edit");
        assert_eq!(
            edit.new,
            format!(
                "{MODULE}bazel_dep(name = \"rules_rs\", version = \"{}\")\n{PROST_BLOCK}",
                version("rules_rs")
            )
        );
        assert_eq!(hubs.notes.len(), 2, "{:?}", hubs.notes);
    }

    #[test]
    fn an_imported_prost_repo_is_left_alone() {
        let module = format!(
            "{MODULE}bazel_dep(name = \"rules_rs\", version = \"{}\")\n{PROST_BLOCK}",
            version("rules_rs")
        );
        let hubs = plan(&[
            ("MODULE.bazel", module.as_str()),
            ("api/BUILD.bazel", PROST_LOAD),
        ]);
        assert_eq!(hubs.edit, None);
        assert!(hubs.notes.is_empty(), "{:?}", hubs.notes);
    }

    #[test]
    fn a_repository_name_another_owner_defines_is_not_imported_again() {
        for (define, load) in [
            (
                "bazel_dep(name = \"rules_rust_prost\", version = \"0.70.0\")\n".to_owned(),
                PROST_LOAD,
            ),
            (
                format!(
                    "bazel_dep(name = \"aspect_rules_ts\", version = \"{}\")\next = use_extension(\"@aspect_rules_ts//ts:extensions.bzl\", \"ext\")\nuse_repo(ext, \"npm_typescript\")\n",
                    version("aspect_rules_ts")
                ),
                "load(\"@aspect_rules_ts//ts:defs.bzl\", \"ts_project\")\n",
            ),
        ] {
            let module = format!("{MODULE}{define}");
            assert_eq!(
                plan(&[("MODULE.bazel", module.as_str()), ("api/BUILD.bazel", load)]),
                LockHubs::default()
            );
        }
    }

    #[test]
    fn a_workspace_without_module_bazel_plans_nothing() {
        let hubs = plan(&[(
            "BUILD.bazel",
            "load(\"@aspect_rules_js//js:defs.bzl\", \"js_library\")\n",
        )]);
        assert_eq!(hubs, LockHubs::default());
    }
}
