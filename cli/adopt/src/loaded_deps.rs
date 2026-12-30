use alloc::collections::BTreeSet;
use core::fmt::Display;
use std::path::Path;

use dx_error::DxError;
use dx_lockfiles::pnpm;
use dx_module_bazel::{
    Arg, ExtensionUse, ModuleError, ModuleFile, NewTag, RULES_DX, RepoImport, label_path,
};
use dx_module_deps::RULES_DX_DEPS;
use dx_path::label::repo_of;

use crate::AdoptError;
use crate::includes::included_modules;
use crate::load_graph::build_file_labels;
use crate::lock_hubs::LockHubs;
use crate::module_deps::{is_rules_dx_root, module_deps};
use crate::module_pin::{ModuleEdit, read_if_exists};
use crate::source_tree::SourceTree;

const MODULE_FILE: &str = "MODULE.bazel";
const DEFAULT_BROWSER: &str = "chromium";
const TS_MODULE: &str = "aspect_rules_ts";
const TS_COMPILER: &str = "npm_typescript";
const TS_EXTENSION: &str = "typescript";
const TS_BINDING: &str = "rules_ts";
const PROTOBUF_MODULE: &str = "protobuf";
const PROTOBUF_JAVA: &str = "com.google.protobuf:protobuf-java";
const MAVEN: &str = "maven";

const PLAYWRIGHT: &str = "playwright";
const PLAYWRIGHT_PACKAGE: &str = "playwright-core";
const PNPM_LOCK: &str = "pnpm-lock.yaml";

fn refuse(detail: impl Display) -> AdoptError {
    refuse_at(DxError::failure(detail.to_string()))
}

fn refuse_at(detail: DxError) -> AdoptError {
    AdoptError::ModulePin {
        detail,
        path: MODULE_FILE.to_owned(),
    }
}

fn protobuf_java_hubs(root: &Path, modules: &[ModuleFile]) -> Result<BTreeSet<String>, AdoptError> {
    let overridden: BTreeSet<&str> = modules
        .iter()
        .flat_map(ModuleFile::maven_overrides)
        .filter(|&(_, coordinates)| coordinates == PROTOBUF_JAVA)
        .map(|(hub, _)| hub)
        .collect();
    let mut hubs = BTreeSet::new();
    for module in modules {
        for install in module.maven_installs().map_err(refuse)? {
            let Some(label) = install.lock_file else {
                continue;
            };
            if overridden.contains(install.name) || hubs.contains(install.name) {
                continue;
            }
            let path = label_path(label).map_err(refuse)?;
            let Some(text) = read_if_exists(root, &path)? else {
                continue;
            };
            let lock: serde_json::Value =
                serde_json::from_str(&text).map_err(|error| AdoptError::ModulePin {
                    detail: DxError::failure(error.to_string()),
                    path,
                })?;
            if lock
                .get("artifacts")
                .and_then(|artifacts| artifacts.get(PROTOBUF_JAVA))
                .is_some()
            {
                let _new = hubs.insert(install.name.to_owned());
            }
        }
    }
    Ok(hubs)
}

fn insert_protobuf_overrides(
    text: &str,
    hubs: &BTreeSet<String>,
    dx_repo: &str,
    protobuf_repo: &str,
) -> Result<String, ModuleError> {
    let tags: Vec<NewTag> = hubs
        .iter()
        .map(|hub| {
            let named = (hub != MAVEN).then(|| ("name".to_owned(), Arg::Str(hub.clone())));
            let args = named
                .into_iter()
                .chain([
                    ("coordinates".to_owned(), Arg::Str(PROTOBUF_JAVA.to_owned())),
                    (
                        "target".to_owned(),
                        Arg::Str(format!("@{protobuf_repo}//java/core")),
                    ),
                ])
                .collect();
            NewTag {
                args,
                name: "override".to_owned(),
            }
        })
        .collect();
    let file = ModuleFile::parse(text)?;
    let own = format!("@{dx_repo}//java:extensions.bzl");
    let extension = file.maven_extension().unwrap_or(ExtensionUse {
        binding: MAVEN,
        bzl: &own,
        isolate: false,
        name: MAVEN,
    });
    file.insert_extension_block(extension, &tags, &[])
}

fn locks_playwright(root: &Path) -> Result<bool, AdoptError> {
    let Some(text) = read_if_exists(root, PNPM_LOCK)? else {
        return Ok(false);
    };
    let lock = pnpm::lock(&text).map_err(|error| refuse(format!("{PNPM_LOCK}: {error}")))?;
    Ok(lock.is_some_and(|locked| {
        locked
            .packages
            .iter()
            .any(|package| package.name == PLAYWRIGHT_PACKAGE)
    }))
}

fn name_playwright_lock(
    text: &str,
    modules: &[ModuleFile],
    dx_repo: &str,
    browsers: &BTreeSet<String>,
) -> Result<Option<String>, AdoptError> {
    let bzl = format!("@{dx_repo}//typescript:extensions.bzl");
    if modules
        .iter()
        .any(|module| !module.extension_bindings(&bzl, PLAYWRIGHT).is_empty())
    {
        return Ok(None);
    }
    let mut args = vec![("lock".to_owned(), Arg::Str(format!("//:{PNPM_LOCK}")))];
    let opted_in: Vec<String> = browsers
        .iter()
        .filter(|browser| *browser != DEFAULT_BROWSER)
        .cloned()
        .collect();
    if !opted_in.is_empty() {
        args.push(("browsers".to_owned(), Arg::List(opted_in)));
    }
    let from_lock = NewTag {
        args,
        name: "from_lock".to_owned(),
    };
    ModuleFile::parse(text)
        .and_then(|file| {
            file.insert_extension_block(
                ExtensionUse {
                    binding: PLAYWRIGHT,
                    bzl: &bzl,
                    isolate: false,
                    name: PLAYWRIGHT,
                },
                &[from_lock],
                &[],
            )
        })
        .map(Some)
        .map_err(refuse)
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
    let repo_of_module = |name: &'static str| {
        modules
            .iter()
            .find_map(|module| module.repo_name(name))
            .unwrap_or(name)
    };
    let defined = |repo: &str| modules.iter().any(|module| module.defines_repo(repo));
    let needs_ts_compiler =
        loaded.contains(TS_MODULE) && !is_rules_dx_root(root)? && !defined(TS_COMPILER);
    let dx_repo = repo_of_module(RULES_DX);
    let protobuf_repo = repo_of_module(PROTOBUF_MODULE);
    let java_protos = [
        format!("@{dx_repo}//java:proto.bzl"),
        format!("@{protobuf_repo}//bazel:java_proto_library.bzl"),
    ]
    .iter()
    .any(|label| labels.loads.contains(label));
    let protobuf_hubs = if java_protos && !is_rules_dx_root(root)? {
        protobuf_java_hubs(root, &modules)?
    } else {
        BTreeSet::new()
    };
    let mut new = text.clone();
    for &(name, version) in RULES_DX_DEPS {
        let overridden = name == PROTOBUF_MODULE && !protobuf_hubs.is_empty();
        let label = (named.contains(name) || overridden) && !defined(name);
        if !(loaded.contains(name) || label) || declared.contains(name) {
            continue;
        }
        new = ModuleFile::parse(&new)
            .and_then(|file| file.insert_bazel_dep(name, version))
            .map_err(refuse)?;
        notes.push(format!(
            "BUILD files use {name}; {MODULE_FILE} needs bazel_dep {name} {version}"
        ));
    }
    let runs_node = ["typescript", "javascript"].iter().any(|language| {
        labels
            .loads
            .contains(&format!("@{dx_repo}//{language}:defs.bzl"))
    });
    if runs_node
        && !is_rules_dx_root(root)?
        && locks_playwright(root)?
        && let Some(edited) = name_playwright_lock(&new, &modules, dx_repo, &labels.browsers)?
    {
        new = edited;
        notes.push(format!(
            "{PNPM_LOCK} locks {PLAYWRIGHT_PACKAGE}; {MODULE_FILE} needs {PLAYWRIGHT}.from_lock to download its browsers"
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
    if !protobuf_hubs.is_empty() {
        new = insert_protobuf_overrides(&new, &protobuf_hubs, dx_repo, protobuf_repo)
            .map_err(refuse)?;
        notes.extend(protobuf_hubs.iter().map(|hub| {
            format!(
                "Java code generated from .proto files needs the {PROTOBUF_MODULE} runtime of its compiler; {MODULE_FILE} needs a maven.override of {PROTOBUF_JAVA} in {hub}"
            )
        }));
    }
    let edit = (new != text).then(|| ModuleEdit {
        new,
        old: text,
        path: MODULE_FILE.to_owned(),
    });
    Ok(LockHubs {
        edit,
        notes,
        unread: Vec::new(),
        unwritten_locks: Vec::new(),
        unsummed: Vec::new(),
        stale_sums: Vec::new(),
    })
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

    #[test]
    fn a_locked_playwright_is_named_to_its_extension() {
        const LOCK: &str = "lockfileVersion: '9.0'\npackages:\n  playwright-core@1.60.0:\n    resolution: {integrity: sha512-a}\n";
        const BARE: &str = "lockfileVersion: '9.0'\npackages: {}\n";
        let loads = "load(\"@rules_dx//typescript:defs.bzl\", \"typescript_test\")\n";
        let rust = "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\n";
        let named = format!(
            "{MODULE}playwright = use_extension(\"@rules_dx//typescript:extensions.bzl\", \"playwright\")\n"
        );
        let firefox = format!(
            "{loads}typescript_test(name = \"t\", browsers = [\"chromium\", \"firefox\"])\n"
        );
        let opted_in = plan(&[
            ("MODULE.bazel", MODULE),
            ("pnpm-lock.yaml", LOCK),
            ("BUILD.bazel", &firefox),
        ]);
        let written = opted_in.edit.map(|edit| edit.new).unwrap_or_default();
        assert!(written.contains("browsers = [\"firefox\"]"), "{written}");
        for (module, lock, build, adds) in [
            (MODULE, LOCK, loads, true),
            (MODULE, BARE, loads, false),
            (MODULE, LOCK, rust, false),
            (named.as_str(), LOCK, loads, false),
        ] {
            let hubs = plan(&[
                ("MODULE.bazel", module),
                ("pnpm-lock.yaml", lock),
                ("BUILD.bazel", build),
            ]);
            let new = hubs.edit.map(|edit| edit.new).unwrap_or_default();
            assert_eq!(
                new.contains("playwright.from_lock(") && new.contains("//:pnpm-lock.yaml"),
                adds,
                "{build} {lock} {new}"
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
    fn loads_from_an_npm_hub_need_no_module_lines() {
        let (name, block) = npm_hub();
        let module = format!("{MODULE}{block}");
        let build = format!("load(\"@{name}//:defs.bzl\", \"npm_link_all_packages\")\n");
        let hubs = plan(&[
            ("MODULE.bazel", module.as_str()),
            ("BUILD.bazel", build.as_str()),
        ]);
        assert_eq!(hubs, LockHubs::default());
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

    #[test]
    fn a_repository_name_another_owner_defines_is_not_imported_again() {
        let module = format!(
            "{MODULE}bazel_dep(name = \"aspect_rules_ts\", version = \"{}\")\next = use_extension(\"@aspect_rules_ts//ts:extensions.bzl\", \"ext\")\nuse_repo(ext, \"npm_typescript\")\n",
            version("aspect_rules_ts")
        );
        assert_eq!(
            plan(&[
                ("MODULE.bazel", module.as_str()),
                (
                    "api/BUILD.bazel",
                    "load(\"@aspect_rules_ts//ts:defs.bzl\", \"ts_project\")\n",
                ),
            ]),
            LockHubs::default()
        );
    }

    const PROTO_BUILD: &str = "load(\"@rules_dx//java:proto.bzl\", \"java_proto_library\")\n";
    const PROTO_LOCK: &str =
        r#"{"artifacts":{"com.google.protobuf:protobuf-java":{"version":"3.25.5"}}}"#;

    fn maven(hub: &str) -> String {
        format!(
            "maven = use_extension(\"@rules_dx//java:extensions.bzl\", \"maven\")\nmaven.install(\n    name = \"{hub}\",\n    lock_file = \"//:maven_install.json\",\n)\nuse_repo(maven, \"{hub}\")\n"
        )
    }

    fn protobuf_override(name: &str, target: &str) -> String {
        format!(
            "\nmaven.override(\n{name}    coordinates = \"{PROTOBUF_JAVA}\",\n    target = \"{target}\",\n)\n"
        )
    }

    fn proto_plan(module: &str, included: &str, lock: &str, build: &str) -> Option<String> {
        plan(&[
            ("MODULE.bazel", module),
            ("java.MODULE.bazel", included),
            ("maven_install.json", lock),
            ("api/BUILD.bazel", build),
        ])
        .edit
        .map(|edit| edit.new)
    }

    #[test]
    fn generated_java_protos_and_maven_share_one_protobuf_runtime() {
        let hub = maven("maven");
        let dep = format!(
            "bazel_dep(name = \"protobuf\", version = \"{}\")\n",
            version("protobuf")
        );
        let own = protobuf_override("", "@protobuf//java/core");
        let other = maven("libs");
        let renamed = "bazel_dep(name = \"protobuf\", version = \"30.0\", repo_name = \"pb\")\n";
        let include = "include(\"//:java.MODULE.bazel\")\n";
        let binding = "\nmaven = use_extension(\"@rules_dx//java:extensions.bzl\", \"maven\")";
        for (module, included, new) in [
            (
                format!("{MODULE}{hub}"),
                "",
                format!("{MODULE}{dep}{hub}{own}"),
            ),
            (
                format!("{MODULE}{other}"),
                "",
                format!(
                    "{MODULE}{dep}{other}{}",
                    protobuf_override("    name = \"libs\",\n", "@protobuf//java/core")
                ),
            ),
            (
                format!("{MODULE}{renamed}{hub}"),
                "",
                format!(
                    "{MODULE}{renamed}{hub}{}",
                    protobuf_override("", "@pb//java/core")
                ),
            ),
            (
                format!("{MODULE}{include}"),
                hub.as_str(),
                format!("{MODULE}{dep}{include}{binding}{own}"),
            ),
        ] {
            let edited = proto_plan(&module, included, PROTO_LOCK, PROTO_BUILD);
            assert_eq!(edited.as_deref(), Some(new.as_str()), "{module}");
            assert_eq!(
                proto_plan(&new, included, PROTO_LOCK, PROTO_BUILD),
                None,
                "{module}"
            );
        }
    }

    #[test]
    fn maven_keeps_its_protobuf_without_generated_java_protos() {
        let module = format!("{MODULE}{}", maven("maven"));
        let java = "load(\"@rules_dx//java:defs.bzl\", \"java_library\")\n";
        for (lock, build) in [
            (PROTO_LOCK, java),
            (r#"{"artifacts":{"junit:junit":{}}}"#, PROTO_BUILD),
        ] {
            assert_eq!(proto_plan(&module, "", lock, build), None, "{lock}");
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
