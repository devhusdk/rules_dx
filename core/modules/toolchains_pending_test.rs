//! Shrink-only ratchet: every language registers its toolchains through `//toolchains/<lang>:all`, and the pending lists only shrink (#15298).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use dx_module_bazel::{ModuleFile, Value};
use serde_json::Value as Json;

/// Patch file names that make an upstream module's own registrations lazy.
const LAZY_PATCHES: &[&str] = &[
    "register_toolchains_dev.patch",
    "registered_toolchains_lazy.patch",
    "registered_toolchains_load_free.patch",
];

/// Label prefixes mapped to the language that owns them; the `@dx_toolchains//<name>` hub packages name their own language.
/// An empty language is a package that re-registers the toolchains of lazy-patched upstream modules and belongs to no language.
const OWNERS: &[(&str, &str)] = &[
    ("//apple/private/toolchain:", ""),
    ("//core/proto:", "protoc"),
    ("//dart/private/toolchain:", ""),
    ("//deploy/private/oci_toolchains:", "oci"),
    ("//flutter/private/toolchain:", ""),
    ("//java/private/toolchain:", "java"),
    ("@android_ndk_toolchain//", "android"),
    ("@dx_cc_toolchains//", "cc"),
    ("@dx_python_toolchains//", "python"),
    ("@dx_rust_msvc_toolchains//", "rust"),
    ("@dx_rust_musl_toolchains//", "rust"),
    ("@dx_rust_toolchains//", "rust"),
    ("@dx_rustfmt_toolchains//", "rust"),
    ("@dx_scala_toolchains//", "scala"),
    ("@python_interpreters//", "python"),
    ("@rust_toolchains//", "rust"),
    ("@rules_rust_prost//", "rust"),
    ("@rules_rust_wasm_bindgen//", "rust"),
];

struct Pending {
    languages: Vec<String>,
    upstream: Vec<String>,
}

fn pending(text: &str) -> Pending {
    let value: Json = serde_json::from_str(text).expect("parse toolchains_pending.json");
    let list = |key: &str| -> Vec<String> {
        value[key]
            .as_array()
            .unwrap_or_else(|| panic!("toolchains_pending.json has no {key} list"))
            .iter()
            .map(|item| item.as_str().expect("string entry").to_owned())
            .collect()
    };
    Pending {
        languages: list("languages"),
        upstream: list("upstream"),
    }
}

/// The language that owns `label`, or None when `label` is the generated `//toolchains/<lang>:all`.
fn owner(label: &str) -> Result<Option<String>, String> {
    if let Some(rest) = label.strip_prefix("//toolchains/") {
        return Ok(match rest.split_once(':') {
            Some((_, "all")) => None,
            Some((lang, _)) => Some(lang.to_owned()),
            None => Some(rest.to_owned()),
        });
    }
    if let Some(rest) = label.strip_prefix("@dx_toolchains//") {
        let name = rest.split(':').next().unwrap_or(rest);
        return Ok(Some(name.to_owned()));
    }
    OWNERS
        .iter()
        .find(|(prefix, _)| label.starts_with(prefix))
        .map(|(_, lang)| (!lang.is_empty()).then(|| (*lang).to_owned()))
        .ok_or_else(|| format!("add the prefix of {label} to OWNERS in toolchains_pending_test.rs"))
}

/// Names the hub builds from `_GENERATED`.
fn hub_generated(hub: &str) -> Vec<String> {
    hub.split("_GENERATED = {")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .into_iter()
        .flat_map(str::lines)
        .filter_map(|line| line.trim().strip_prefix('"')?.split('"').next())
        .map(str::to_owned)
        .collect()
}

/// Old registrations by language, each with where it comes from.
fn old_registrations(
    module: &ModuleFile,
    hub: &str,
) -> Result<BTreeMap<String, Vec<String>>, Vec<String>> {
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut errors = Vec::new();
    for call in module.calls_named("register_toolchains") {
        for item in &call.positional {
            let Value::Str(label) = item else {
                errors.push(format!(
                    "MODULE.bazel:{}: register_toolchains takes a computed label; write literal labels",
                    call.line
                ));
                continue;
            };
            match owner(&label.value) {
                Ok(Some(lang)) => found.entry(lang).or_default().push(format!(
                    "MODULE.bazel:{} registers {}",
                    call.line, label.value
                )),
                Ok(None) => {}
                Err(error) => errors.push(error),
            }
        }
    }
    for call in module.calls_named("dx_toolchains.package") {
        if let Some(name) = call.str("name") {
            found.entry(name.to_owned()).or_default().push(format!(
                "MODULE.bazel:{} declares the hub package {name}",
                call.line
            ));
        }
    }
    for name in hub_generated(hub) {
        found
            .entry(name.clone())
            .or_default()
            .push(format!("toolchains_hub.bzl builds the hub package {name}"));
    }
    if errors.is_empty() {
        Ok(found)
    } else {
        Err(errors)
    }
}

fn sorted_problems(label: &str, list: &[String]) -> Vec<String> {
    let mut want = list.to_vec();
    want.sort();
    want.dedup();
    if want == list {
        Vec::new()
    } else {
        vec![format!(
            "sort and dedupe the {label} list in toolchains_pending.json"
        )]
    }
}

/// Every way the module, the hub and the generated packages disagree with the languages list.
fn language_problems(
    module: &ModuleFile,
    hub: &str,
    pending: &[String],
    migrated: &BTreeSet<String>,
) -> Vec<String> {
    let mut problems = sorted_problems("languages", pending);
    let found = match old_registrations(module, hub) {
        Ok(found) => found,
        Err(errors) => return errors,
    };
    for (lang, places) in &found {
        if !pending.contains(lang) {
            problems.push(format!(
                "{}; register //toolchains/{lang}:all from a lang.json toolchains block instead of adding {lang} to toolchains_pending.json",
                places[0]
            ));
        }
    }
    for lang in pending {
        if found.contains_key(lang) {
            continue;
        }
        let why = if migrated.contains(lang) {
            "it is migrated"
        } else {
            "nothing registers it outside //toolchains"
        };
        problems.push(format!(
            "remove {lang} from toolchains_pending.json languages; {why}"
        ));
    }
    problems
}

fn lazy_patches(module: &ModuleFile, name: &str, exists: &dyn Fn(&str) -> bool) -> Vec<String> {
    let Ok(call) = module.single_version_override(name) else {
        return Vec::new();
    };
    let dir = format!("//patches/{name}:");
    call.str_list("patches")
        .into_iter()
        .filter_map(|label| label.strip_prefix(dir.as_str()))
        .filter(|file| LAZY_PATCHES.contains(file) && exists(&format!("patches/{name}/{file}")))
        .map(str::to_owned)
        .collect()
}

/// Every listed module that is gone, dev only, or already patched lazy.
fn upstream_problems(
    module: &ModuleFile,
    listed: &[String],
    exists: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut problems = sorted_problems("upstream", listed);
    for name in listed {
        let live = module.calls_named("bazel_dep").any(|call| {
            call.str("name") == Some(name.as_str())
                && !matches!(call.arg("dev_dependency"), Some(Value::Ident(value)) if value == "True")
        });
        if !live {
            problems.push(format!(
                "remove {name} from toolchains_pending.json upstream; MODULE.bazel has no non-dev bazel_dep on it"
            ));
            continue;
        }
        if let Some(patch) = lazy_patches(module, name, exists).first() {
            problems.push(format!(
                "remove {name} from toolchains_pending.json upstream; patches/{name}/{patch} already makes it lazy"
            ));
        }
    }
    problems
}

fn migrated(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for entry in std::fs::read_dir(root.join("toolchains")).expect("read toolchains") {
        let lang = entry
            .expect("entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        let manifest = root.join(&lang).join("lang.json");
        let block = std::fs::read_to_string(&manifest)
            .ok()
            .and_then(|text| serde_json::from_str::<Json>(&text).ok())
            .is_some_and(|json| json.get("toolchains").is_some());
        if block
            && root
                .join("toolchains")
                .join(&lang)
                .join("BUILD.bazel")
                .is_file()
        {
            found.insert(lang);
        }
    }
    found
}

fn checkout_state() -> (ModuleFile, String, Pending, std::path::PathBuf) {
    let root = dx_testing::rules_dx_source().unwrap();
    let module =
        ModuleFile::parse(&dx_testing::read_runfiles("MODULE.bazel")).expect("parse MODULE.bazel");
    let hub =
        std::fs::read_to_string(root.join("core/private/toolchains_hub.bzl")).expect("read hub");
    let list = pending(&dx_testing::read_runfiles(
        "core/modules/toolchains_pending.json",
    ));
    (module, hub, list, root)
}

#[test]
fn no_new_language_registers_outside_its_generated_package() {
    let (module, hub, list, root) = checkout_state();
    let problems = language_problems(&module, &hub, &list.languages, &migrated(&root));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn upstream_modules_only_leave_the_pending_list() {
    let (module, _, list, root) = checkout_state();
    let problems = upstream_problems(&module, &list.upstream, &|path| root.join(path).is_file());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

const MODULE: &str = "register_toolchains(\"//toolchains/ruby:all\", \"@dx_rust_toolchains//:all\")\n\
    bazel_dep(name = \"rules_kotlin\", version = \"1\")\n\
    single_version_override(module_name = \"rules_kotlin\", patches = [\"//patches/rules_kotlin:registered_toolchains_lazy.patch\"])\n";
const HUB: &str = "_GENERATED = {\n    \"d\": d_toolchains,\n}\n";

fn names(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn a_language_outside_the_list_is_rejected() {
    let module = ModuleFile::parse(MODULE).unwrap();
    let problems = language_problems(&module, HUB, &names(&["d"]), &BTreeSet::new());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("MODULE.bazel:1 registers @dx_rust_toolchains//:all"),
        "{problems:?}"
    );
}

#[test]
fn the_hub_registering_an_unlisted_language_is_rejected() {
    let module = ModuleFile::parse(MODULE).unwrap();
    let problems = language_problems(&module, HUB, &names(&["rust"]), &BTreeSet::new());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("toolchains_hub.bzl builds the hub package d"),
        "{problems:?}"
    );
}

#[test]
fn a_migrated_language_must_leave_the_list() {
    let module = ModuleFile::parse(MODULE).unwrap();
    let migrated = BTreeSet::from(["ruby".to_owned()]);
    let problems = language_problems(&module, HUB, &names(&["d", "ruby", "rust"]), &migrated);
    assert_eq!(
        problems,
        vec!["remove ruby from toolchains_pending.json languages; it is migrated"]
    );
}

#[test]
fn an_unsorted_list_is_rejected() {
    let module = ModuleFile::parse(MODULE).unwrap();
    let problems = language_problems(&module, HUB, &names(&["rust", "d"]), &BTreeSet::new());
    assert_eq!(
        problems,
        vec!["sort and dedupe the languages list in toolchains_pending.json"]
    );
}

#[test]
fn a_lazy_patched_upstream_module_must_leave_the_list() {
    let module = ModuleFile::parse(MODULE).unwrap();
    let problems = upstream_problems(&module, &names(&["rules_kotlin"]), &|_| true);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("remove rules_kotlin from toolchains_pending.json upstream"),
        "{problems:?}"
    );
    let unpatched = upstream_problems(&module, &names(&["rules_kotlin"]), &|_| false);
    assert!(unpatched.is_empty(), "{unpatched:?}");
}

#[test]
fn a_dropped_upstream_module_must_leave_the_list() {
    let module = ModuleFile::parse(MODULE).unwrap();
    let problems = upstream_problems(&module, &names(&["rules_gone"]), &|_| false);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("has no non-dev bazel_dep"),
        "{problems:?}"
    );
}
