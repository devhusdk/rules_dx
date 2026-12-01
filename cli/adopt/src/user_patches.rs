use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

use dx_module_bazel::{Call, ModuleFile, Value, compare_module_versions};
use dx_user_patches::{GO_SDK_VERSION, GO_SDKS};
pub use dx_user_patches::{MODULES, Module};

use crate::AdoptError;
use crate::module_pin::ModuleEdit;
use crate::module_pins;

const MODULE_FILE: &str = "MODULE.bazel";
const DIR: &str = "third_party/rules_dx";
const PACKAGE: &str = "//third_party/rules_dx:";
const INCLUDE_FILE: &str = "rules_dx.MODULE.bazel";
const INCLUDE_LABEL: &str = "//third_party/rules_dx:rules_dx.MODULE.bazel";
const HEADER: &str = "# Managed by dx generate: the patches rules_dx gives its users, pinned to the versions it tests.\n\n";
const BUILD_HEADER: &str = "# Managed by dx generate; it rewrites this directory.\n\n";
const GITATTRIBUTES: &str = "* -text\n";
const OTHER_OVERRIDES: [&str; 4] = [
    "archive_override",
    "git_override",
    "local_path_override",
    "multiple_version_override",
];
const ROOT_LABELS: [(&str, &str); 2] = [
    ("@@//config:", "@@rules_dx+//config:"),
    ("@@//patches/", "@@rules_dx+//patches/"),
];
const GO_MODULE: &str = "rules_go";
const GO_SHADOW_PATCH: &str = "root_sdk_toolchains.patch";
const GO_BINDING: &str = "dx_go_sdk";
const GO_SDK_TAGS: [&str; 4] = ["download", "from_file", "host", "wrap"];
const GO_SHADOW_TAG: &str = "ignore_shadowed_dependency_sdks";

#[derive(Debug, Default, Eq, PartialEq)]
pub struct UserPatches {
    pub edits: Vec<ModuleEdit>,
    pub removals: Vec<String>,
    pub notes: Vec<String>,
}

fn refuse(detail: impl std::fmt::Display) -> AdoptError {
    AdoptError::ModulePin {
        path: MODULE_FILE.to_owned(),
        detail: detail.to_string(),
    }
}

enum Decision<'a> {
    Include,
    Merge(&'a Call, Vec<(String, String)>),
    Skip(String),
}

pub fn plan_user_patches(root: &Path) -> Result<UserPatches, AdoptError> {
    plan_pinned(root, MODULES, &module_pins::table())
}

pub fn without_include(text: &str) -> String {
    let Ok(file) = ModuleFile::parse(text) else {
        return text.to_owned();
    };
    let mut out = text.to_owned();
    for range in include_lines(text, &file).into_iter().rev() {
        out.replace_range(range, "");
    }
    out
}

pub fn apply(root: &Path, plan: &UserPatches) -> Result<Vec<String>, AdoptError> {
    let mut wrote = Vec::new();
    for edit in &plan.edits {
        crate::module_pin::write_edit_or_create(root, edit)?;
        wrote.push(edit.path.clone());
    }
    for path in &plan.removals {
        std::fs::remove_file(root.join(path)).map_err(|error| AdoptError::WriteFile {
            path: path.clone(),
            detail: error.to_string(),
        })?;
        wrote.push(format!("removed:{path}"));
    }
    Ok(wrote)
}

fn include_lines(text: &str, file: &ModuleFile) -> Vec<Range<usize>> {
    file.calls_named("include")
        .filter(|call| first_str(call, 0, "label") == Some(INCLUDE_LABEL))
        .map(|call| {
            let start = text
                .get(..call.span.start)
                .and_then(|before| before.rfind('\n'))
                .unwrap_or(0);
            start..call.span.end
        })
        .collect()
}

pub fn plan_with<'a>(
    root: &Path,
    modules: impl IntoIterator<Item = &'a Module>,
) -> Result<UserPatches, AdoptError> {
    plan_pinned(root, modules, &[])
}

pub fn plan_pinned<'a>(
    root: &Path,
    modules: impl IntoIterator<Item = &'a Module>,
    pins: &[(&str, &str)],
) -> Result<UserPatches, AdoptError> {
    let Ok(text) = std::fs::read_to_string(root.join(MODULE_FILE)) else {
        return Ok(UserPatches::default());
    };
    let mut files = load_modules(root, &text)?.into_iter();
    let Some(file) = files.next() else {
        return Ok(UserPatches::default());
    };
    let Some(rules_dx) = rules_dx_dep(&file) else {
        return Ok(UserPatches::default());
    };
    let included: Vec<ModuleFile> = files.collect();
    let user: Vec<&Call> = file.calls().iter().collect();
    let included: Vec<&Call> = included.iter().flat_map(ModuleFile::calls).collect();

    let mut plan = UserPatches::default();
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut body = String::new();
    let mut patched: Vec<&Module> = Vec::new();
    let mut go = None;
    for module in modules {
        let in_graph = !module.opt_in
            || user
                .iter()
                .chain(&included)
                .any(|call| call.name == "bazel_dep" && call.str("name") == Some(module.name));
        if !in_graph {
            continue;
        }
        let version = format!("\"{}\"", module.version);
        let ours = labels(module);
        match decide(&text, module, &user, &included) {
            Decision::Skip(reason) => {
                plan.notes.push(format!(
                    "warning: {MODULE_FILE} {reason}, so the rules_dx patches for {} do not apply",
                    module.name
                ));
                continue;
            }
            Decision::Include => {
                let args = [("version".to_owned(), version)];
                body.push_str(&override_text(
                    module.name,
                    module.patch_strip,
                    &ours,
                    &args,
                ));
                body.push_str("\n\n");
            }
            Decision::Merge(call, args) => {
                let mut args = without(args, &["version"]);
                args.insert(0, ("version".to_owned(), version));
                let patches = [their_patches(call), ours].concat();
                edits.push((
                    call.span.clone(),
                    override_text(module.name, module.patch_strip, &patches, &args),
                ));
            }
        }
        patched.push(module);
        if module.name == GO_MODULE
            && module
                .patches
                .iter()
                .any(|patch| patch.file == GO_SHADOW_PATCH)
        {
            go = Some(module.version);
        }
    }
    for call in user
        .iter()
        .filter(|call| call.name == "single_version_override")
    {
        let merged = edits.iter().any(|(range, _)| *range == call.span);
        if merged || !call.str_list("patches").iter().any(|label| is_ours(label)) {
            continue;
        }
        if let Some(args) = arguments(&text, call) {
            let name = call.str("module_name").unwrap_or_default();
            let strip = args
                .iter()
                .find(|(key, _)| key == "patch_strip")
                .and_then(|(_, value)| value.parse().ok())
                .unwrap_or(0);
            edits.push((
                call.span.clone(),
                override_text(name, strip, &their_patches(call), &args),
            ));
        }
    }
    body.push_str(&pin_text(root, &user, &included, &patched, pins));
    if let Some(version) = go {
        body.push_str(&go_sdk_text(&user, &included, version));
    }
    let present = include_lines(&text, &file);
    if body.is_empty() {
        edits.extend(present.into_iter().map(|range| (range, String::new())));
    } else if present.is_empty() {
        let eol = dx_merge::block::eol(&text);
        let at = rules_dx.span.end;
        edits.push((at..at, format!("{eol}include(\"{INCLUDE_LABEL}\")")));
    }
    let mut out = text.clone();
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    for (range, replacement) in edits {
        out.replace_range(range, &replacement);
    }
    ModuleFile::parse(&out).map_err(refuse)?;
    let mut wanted = BTreeSet::new();
    let mut want = |path: String, content: &str, plan: &mut UserPatches| {
        plan.edits.extend(file_edit(root, path.clone(), content));
        wanted.insert(path);
    };
    if !patched.is_empty() {
        let names: Vec<String> = patched
            .iter()
            .flat_map(|module| {
                module
                    .patches
                    .iter()
                    .map(|patch| file_name(module, patch.file))
            })
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let build = format!("{BUILD_HEADER}exports_files({})\n", string_list(&names, 0));
        want(format!("{DIR}/.gitattributes"), GITATTRIBUTES, &mut plan);
        want(format!("{DIR}/BUILD.bazel"), &build, &mut plan);
        for module in &patched {
            for patch in module.patches {
                want(
                    format!("{DIR}/{}", file_name(module, patch.file)),
                    &consumer_text(patch.text),
                    &mut plan,
                );
            }
        }
    }
    if !body.is_empty() {
        let include = format!("{HEADER}{}\n", body.trim_end());
        want(format!("{DIR}/{INCLUDE_FILE}"), &include, &mut plan);
    }
    plan.removals = stale_files(root, &wanted);
    if out != text {
        plan.edits.push(ModuleEdit {
            path: MODULE_FILE.to_owned(),
            old: text,
            new: out,
        });
    }
    Ok(plan)
}

fn consumer_text(text: &str) -> String {
    ROOT_LABELS
        .iter()
        .fold(text.to_owned(), |text, (root, consumer)| {
            text.replace(root, consumer)
        })
}

fn load_modules(root: &Path, text: &str) -> Result<Vec<ModuleFile>, AdoptError> {
    let read_include = |label: &str| -> Result<String, AdoptError> {
        if label == INCLUDE_LABEL {
            return Ok(String::new());
        }
        let rel = dx_module_bazel::include_rel("", label).map_err(refuse)?;
        std::fs::read_to_string(root.join(rel))
            .map_err(|e| refuse(format!("cannot read included {label}: {e}")))
    };
    dx_module_bazel::load_with_includes(text, &read_include)
        .map_err(|error| error.into_error(refuse))
}

fn rules_dx_dep(file: &ModuleFile) -> Option<&Call> {
    if file
        .calls_named("module")
        .any(|call| call.str("name") == Some("rules_dx"))
    {
        return None;
    }
    file.calls_named("bazel_dep")
        .find(|call| call.str("name") == Some("rules_dx"))
}

fn file_edit(root: &Path, path: String, want: &str) -> Option<ModuleEdit> {
    let old = std::fs::read_to_string(root.join(&path)).unwrap_or_default();
    (old != want).then(|| ModuleEdit {
        path,
        old,
        new: want.to_owned(),
    })
}

fn stale_files(root: &Path, wanted: &BTreeSet<String>) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root.join(DIR)) else {
        return Vec::new();
    };
    let mut stale: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| format!("{DIR}/{}", entry.file_name().to_string_lossy()))
        .filter(|path| !wanted.contains(path))
        .collect();
    stale.sort();
    stale
}

fn file_name(module: &Module, patch: &str) -> String {
    format!("{}.{patch}", module.name)
}

fn labels(module: &Module) -> Vec<String> {
    module
        .patches
        .iter()
        .map(|patch| format!("{PACKAGE}{}", file_name(module, patch.file)))
        .collect()
}

fn is_ours(label: &str) -> bool {
    label.starts_with(PACKAGE)
}

fn names(call: &Call, name: &str) -> bool {
    call.str("module_name") == Some(name)
}

fn their_patches(call: &Call) -> Vec<String> {
    call.str_list("patches")
        .into_iter()
        .filter(|label| !is_ours(label))
        .map(str::to_owned)
        .collect()
}

fn decide<'a>(text: &str, module: &Module, user: &[&'a Call], included: &[&Call]) -> Decision<'a> {
    let name = module.name;
    if let Some(call) = user
        .iter()
        .chain(included)
        .find(|call| OTHER_OVERRIDES.contains(&call.name.as_str()) && names(call, name))
    {
        return Decision::Skip(format!("has a {} for {name}", call.name));
    }
    if included
        .iter()
        .any(|call| call.name == "single_version_override" && names(call, name))
    {
        return Decision::Skip(format!("includes a single_version_override for {name}"));
    }
    if let Some(version) = user
        .iter()
        .chain(included)
        .filter(|call| call.name == "bazel_dep" && call.str("name") == Some(name))
        .find_map(|call| call.str("version"))
        .filter(|version| compare_module_versions(version, module.version).is_gt())
    {
        return Decision::Skip(format!(
            "asks for {name} {version}, and the patches are for {}",
            module.version
        ));
    }
    let Some(call) = user
        .iter()
        .copied()
        .find(|call| call.name == "single_version_override" && names(call, name))
    else {
        return Decision::Include;
    };
    let Some(args) = arguments(text, call) else {
        return Decision::Skip(format!(
            "has a single_version_override for {name} that dx cannot rewrite"
        ));
    };
    match call.arg("version") {
        None => {}
        Some(Value::Str(version)) if version.value == module.version => {}
        Some(_) => {
            return Decision::Skip(format!(
                "pins {name} to another version than {}",
                module.version
            ));
        }
    }
    if call.arg("patches").is_some_and(|value| {
        !matches!(value, Value::List(items) if items.iter().all(|item| matches!(item, Value::Str(_))))
    }) {
        return Decision::Skip(format!("has a computed patches list for {name}"));
    }
    let strip = args
        .iter()
        .find(|(key, _)| key == "patch_strip")
        .map_or("0", |(_, value)| value.as_str());
    if !their_patches(call).is_empty() && strip != module.patch_strip.to_string() {
        return Decision::Skip(format!(
            "patches {name} with another patch_strip than {}",
            module.patch_strip
        ));
    }
    Decision::Merge(call, args)
}

fn pin_text(
    root: &Path,
    user: &[&Call],
    included: &[&Call],
    patched: &[&Module],
    pins: &[(&str, &str)],
) -> String {
    let locked = module_pins::locked_versions(root);
    let mut pins = pins.to_vec();
    pins.sort_unstable();
    let mut text = String::new();
    for (name, tested) in pins {
        let all = || user.iter().chain(included);
        let overridden = all().any(|call| {
            (OTHER_OVERRIDES.contains(&call.name.as_str())
                || call.name == "single_version_override")
                && names(call, name)
        });
        let asked_higher = all()
            .filter(|call| call.name == "bazel_dep" && call.str("name") == Some(name))
            .filter_map(|call| call.str("version"))
            .any(|version| compare_module_versions(version, tested).is_gt());
        if overridden || asked_higher || patched.iter().any(|module| module.name == name) {
            continue;
        }
        let version = module_pins::pinned_version(name, tested, &locked);
        text.push_str(&format!(
            "single_version_override(\n    module_name = \"{name}\",\n    version = \"{version}\",\n)\n\n"
        ));
    }
    text
}

fn string_list(items: &[&str], indent: usize) -> String {
    match items {
        [] => "[]".to_owned(),
        [one] => format!("[\"{one}\"]"),
        many => {
            let pad = " ".repeat(indent + 4);
            let lines: String = many
                .iter()
                .map(|item| format!("{pad}\"{item}\",\n"))
                .collect();
            format!("[\n{lines}{}]", " ".repeat(indent))
        }
    }
}

fn override_text(name: &str, strip: u32, patches: &[String], args: &[(String, String)]) -> String {
    let mut text = format!("single_version_override(\n    module_name = \"{name}\",\n");
    if !patches.is_empty() {
        let patches: Vec<&str> = patches.iter().map(String::as_str).collect();
        text.push_str(&format!("    patch_strip = {strip},\n"));
        text.push_str(&format!("    patches = {},\n", string_list(&patches, 4)));
    }
    for (key, value) in without(args.to_vec(), &["module_name", "patch_strip", "patches"]) {
        text.push_str(&format!("    {key} = {value},\n"));
    }
    text.push(')');
    text
}

fn without(args: Vec<(String, String)>, keys: &[&str]) -> Vec<(String, String)> {
    args.into_iter()
        .filter(|(key, _)| !keys.contains(&key.as_str()))
        .collect()
}

fn go_sdk_text(user: &[&Call], included: &[&Call], version: &str) -> String {
    let all: Vec<&Call> = user.iter().chain(included).copied().collect();
    let dep = all
        .iter()
        .find(|call| call.name == "bazel_dep" && call.str("name") == Some(GO_MODULE));
    let repo = dep
        .and_then(|call| call.str("repo_name").or_else(|| call.str("name")))
        .unwrap_or(GO_MODULE);
    let bzl = format!("@{repo}//go:extensions.bzl");
    let bindings: Vec<&str> = all
        .iter()
        .filter(|call| call.name == "use_extension")
        .filter(|call| {
            first_str(call, 0, "extension_bzl_file") == Some(bzl.as_str())
                && first_str(call, 1, "extension_name") == Some("go_sdk")
        })
        .filter_map(|call| call.binding.as_deref())
        .filter(|binding| *binding != GO_BINDING)
        .collect();
    let tagged = |tag: &str| {
        all.iter().any(|call| {
            bindings
                .iter()
                .any(|binding| call.name == format!("{binding}.{tag}"))
        })
    };
    let has_sdk = GO_SDK_TAGS.iter().any(|tag| tagged(tag));
    let has_shadow = tagged(GO_SHADOW_TAG);
    let mut text = String::new();
    if dep.is_none() {
        text.push_str(&format!(
            "bazel_dep(name = \"{GO_MODULE}\", version = \"{version}\", dev_dependency = True)\n"
        ));
    }
    if has_sdk && has_shadow {
        return text;
    }
    text.push_str(&format!(
        "{GO_BINDING} = use_extension(\"{bzl}\", \"go_sdk\", dev_dependency = True)\n"
    ));
    if !has_sdk {
        let sdks: String = GO_SDKS
            .iter()
            .map(|(platform, archive, sha)| {
                format!(
                    "        \"{platform}\": [\n            \"{archive}\",\n            \"{sha}\",\n        ],\n"
                )
            })
            .collect();
        text.push_str(&format!(
            "{GO_BINDING}.download(\n    sdks = {{\n{sdks}    }},\n    version = \"{GO_SDK_VERSION}\",\n)\n"
        ));
    }
    if !has_shadow {
        text.push_str(&format!("{GO_BINDING}.{GO_SHADOW_TAG}()\n"));
    }
    text
}

fn first_str<'a>(call: &'a Call, index: usize, key: &str) -> Option<&'a str> {
    match call.positional.get(index).or_else(|| call.arg(key)) {
        Some(Value::Str(literal)) => Some(&literal.value),
        _ => None,
    }
}

fn arguments(text: &str, call: &Call) -> Option<Vec<(String, String)>> {
    if call.unpacked || !call.positional.is_empty() {
        return None;
    }
    let source = text.get(call.span.clone())?;
    let open = source.find('(')?;
    let inner = source.get(open + 1..source.rfind(')')?)?;
    let mut out = Vec::new();
    for part in split_top_level(inner) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (key, value) = part.split_once('=')?;
        out.push((key.trim().to_owned(), value.trim().to_owned()));
    }
    Some(out)
}

fn split_top_level(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '#' => while chars.next_if(|next| *next != '\n').is_some() {},
            '"' | '\'' => {
                current.push(c);
                while let Some(next) = chars.next() {
                    current.push(next);
                    if next == '\\' {
                        if let Some(escaped) = chars.next() {
                            current.push(escaped);
                        }
                    } else if next == c {
                        break;
                    }
                }
            }
            '(' | '[' | '{' => {
                depth += 1;
                current.push(c);
            }
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                current.push(c);
            }
            ',' if depth == 0 => parts.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    parts.push(current);
    parts
}

#[cfg(test)]
#[path = "user_patches_tests.rs"]
mod tests;
