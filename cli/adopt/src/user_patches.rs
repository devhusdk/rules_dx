use core::cmp::Reverse;
use core::fmt::Display;
use core::mem;
use crate::module_pin;
use dx_merge::block;
use std::fs;
extern crate alloc;
use alloc::collections::BTreeSet;
use core::ops::Range;
use std::path::Path;
use dx_module_bazel::{Call, ModuleFile, Value, compare_module_versions};
use dx_user_patches::{GO_SDK_VERSION, GO_SDKS};
pub use dx_user_patches::{MODULES, Module, Patch};
use crate::AdoptError;
use crate::module_pin::ModuleEdit;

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

const ROOT_REPO: &str = "@@//";

const CONSUMER_REPO: &str = "@@rules_dx+//";

const GO_MODULE: &str = "rules_go";

const GO_SHADOW_PATCH: &str = "root_sdk_toolchains.patch";

const GO_BINDING: &str = "dx_go_sdk";

const GO_SDK_TAGS: [&str; 4] = ["download", "from_file", "host", "wrap"];

const GO_SHADOW_TAG: &str = "ignore_shadowed_dependency_sdks";

/// User patches.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct UserPatches {
    /// Edits.
    pub edits: Vec<ModuleEdit>,
    /// Notes.
    pub notes: Vec<String>,
    /// Removals.
    pub removals: Vec<String>,
}

enum Decision<'src> {
    Include,
    Merge(&'src Call, Vec<(String, String)>),
    Skip(String),
}

fn refuse(detail: impl Display) -> AdoptError {
    AdoptError::ModulePin {
        detail: detail.to_string(),
        path: MODULE_FILE.to_owned(),
    }
}

/// Plan user patches.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn plan_user_patches(root: &Path) -> Result<UserPatches, AdoptError> {
    plan_with(root, MODULES)
}

/// Without include.
#[inline]
#[must_use]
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

/// Apply.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn apply(root: &Path, plan: &UserPatches) -> Result<Vec<String>, AdoptError> {
    let mut wrote = Vec::new();
    for edit in &plan.edits {
        module_pin::write_edit_or_create(root, edit)?;
        wrote.push(edit.path.clone());
    }
    for path in &plan.removals {
        fs::remove_file(root.join(path)).map_err(|error| AdoptError::WriteFile {
            detail: error.to_string(),
            path: path.clone(),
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

/// Plan with.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn plan_with<'src>(
    root: &Path,
    modules: impl IntoIterator<Item = &'src Module>,
) -> Result<UserPatches, AdoptError> {
    let Ok(text) = fs::read_to_string(root.join(MODULE_FILE)) else {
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
    let included_next: Vec<&Call> = included.iter().flat_map(ModuleFile::calls).collect();

    let mut plan = UserPatches::default();
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut body = String::new();
    let (patched, go) = plan_modules(
        &text,
        modules,
        &user,
        &included_next,
        &mut plan,
        &mut edits,
        &mut body,
    );
    merge_single_version_overrides(&text, &user, &mut edits);
    if let Some(version) = go {
        body.push_str(&go_sdk_text(&user, &included_next, version));
    }
    let present = include_lines(&text, &file);
    if body.is_empty() {
        edits.extend(present.into_iter().map(|range| (range, String::new())));
    } else if present.is_empty() {
        let eol = block::eol(&text);
        let at = rules_dx.span.end;
        edits.push((at..at, format!("{eol}include(\"{INCLUDE_LABEL}\")")));
    }
    let mut out = text.clone();
    edits.sort_by_key(|edit| Reverse(edit.0.start));
    for (range, replacement) in edits {
        out.replace_range(range, &replacement);
    }
    let _output = ModuleFile::parse(&out).map_err(refuse)?;
    let wanted = plan_files(root, &patched, &body, &mut plan);
    plan.removals = stale_files(root, &wanted);
    if out != text {
        plan.edits.push(ModuleEdit {
            new: out,
            old: text,
            path: MODULE_FILE.to_owned(),
        });
    }
    Ok(plan)
}

fn plan_modules<'src>(
    text: &str,
    modules: impl IntoIterator<Item = &'src Module>,
    user: &[&Call],
    included: &[&Call],
    plan: &mut UserPatches,
    edits: &mut Vec<(Range<usize>, String)>,
    body: &mut String,
) -> (Vec<&'src Module>, Option<&'src str>) {
    let mut patched: Vec<&Module> = Vec::new();
    let mut go = None;
    for module in modules {
        let in_graph = !module.opt_in
            || user
                .iter()
                .chain(included)
                .any(|call| call.name == "bazel_dep" && call.str("name") == Some(module.name));
        if !in_graph {
            continue;
        }
        let version = format!("\"{}\"", module.version);
        let ours = labels(module);
        match decide(text, module, user, included) {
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
                let mut args_next = without(args, &["version"]);
                args_next.insert(0, ("version".to_owned(), version));
                let patches = [their_patches(call), ours].concat();
                edits.push((
                    call.span.clone(),
                    override_text(module.name, module.patch_strip, &patches, &args_next),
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
    (patched, go)
}

fn merge_single_version_overrides(
    text: &str,
    user: &[&Call],
    edits: &mut Vec<(Range<usize>, String)>,
) {
    for call in user
        .iter()
        .filter(|call| call.name == "single_version_override")
    {
        let merged = edits.iter().any(|edit| edit.0 == call.span);
        if merged || !call.str_list("patches").iter().any(|label| is_ours(label)) {
            continue;
        }
        if let Some(args) = arguments(text, call) {
            let name = call.str("module_name").unwrap_or_default();
            let strip = args
                .iter()
                .find(|entry| entry.0 == "patch_strip")
                .and_then(|entry| entry.1.parse().ok())
                .unwrap_or(0);
            edits.push((
                call.span.clone(),
                override_text(name, strip, &their_patches(call), &args),
            ));
        }
    }
}

fn plan_files(
    root: &Path,
    patched: &[&Module],
    body: &str,
    plan: &mut UserPatches,
) -> BTreeSet<String> {
    let mut wanted = BTreeSet::new();
    let mut want = |path: String, content: &str, plan_2: &mut UserPatches| {
        plan_2.edits.extend(file_edit(root, path.clone(), content));
        let _inserted = wanted.insert(path);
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
        let names_next: Vec<&str> = names.iter().map(String::as_str).collect();
        let build = format!("{BUILD_HEADER}exports_files({})\n", string_list(&names_next, 0));
        want(format!("{DIR}/.gitattributes"), GITATTRIBUTES, plan);
        want(format!("{DIR}/BUILD.bazel"), &build, plan);
        for module in patched {
            for patch in module.patches {
                want(
                    format!("{DIR}/{}", file_name(module, patch.file)),
                    &consumer_text(patch.text),
                    plan,
                );
            }
        }
    }
    if !body.is_empty() {
        let include = format!("{HEADER}{}\n", body.trim_end());
        want(format!("{DIR}/{INCLUDE_FILE}"), &include, plan);
    }
    wanted
}

/// Consumer text.
#[inline]
#[must_use]
pub fn consumer_text(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|line| {
            if line.starts_with('+') && !line.starts_with("+++") {
                rooted_labels(line)
            } else {
                line.to_owned()
            }
        })
        .collect()
}

fn rooted_labels(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some((before, after)) = rest.split_once(ROOT_REPO) {
        out.push_str(before);
        rest = after;
        out.push_str(if rest.starts_with('"') {
            ROOT_REPO
        } else {
            CONSUMER_REPO
        });
    }
    out.push_str(rest);
    out
}

fn load_modules(root: &Path, text: &str) -> Result<Vec<ModuleFile>, AdoptError> {
    let read_include = |label: &str| -> Result<String, AdoptError> {
        if label == INCLUDE_LABEL {
            return Ok(String::new());
        }
        let rel = dx_module_bazel::include_rel("", label).map_err(refuse)?;
        fs::read_to_string(root.join(rel))
            .map_err(|error| refuse(format!("cannot read included {label}: {error}")))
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
    let old = fs::read_to_string(root.join(&path)).unwrap_or_default();
    (old != want).then(|| ModuleEdit {
        new: want.to_owned(),
        old,
        path,
    })
}

fn stale_files(root: &Path, wanted: &BTreeSet<String>) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root.join(DIR)) else {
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

fn decide<'src>(text: &str, module: &Module, user: &[&'src Call], included: &[&Call]) -> Decision<'src> {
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
        Some(&Value::Str(ref version)) if version.value == module.version => {}
        Some(_) => {
            return Decision::Skip(format!(
                "pins {name} to another version than {}",
                module.version
            ));
        }
    }
    if call.arg("patches").is_some_and(|value| {
        !matches!(value, &Value::List(ref items) if items.iter().all(|item| matches!(item, &Value::Str(_))))
    }) {
        return Decision::Skip(format!("has a computed patches list for {name}"));
    }
    let strip = args
        .iter()
        .find(|entry| entry.0 == "patch_strip")
        .map_or("0", |entry| entry.1.as_str());
    if !their_patches(call).is_empty() && strip != module.patch_strip.to_string() {
        return Decision::Skip(format!(
            "patches {name} with another patch_strip than {}",
            module.patch_strip
        ));
    }
    Decision::Merge(call, args)
}

fn string_list(items: &[&str], indent: usize) -> String {
    match *items {
        [] => "[]".to_owned(),
        [one] => format!("[\"{one}\"]"),
        _ => {
            let pad = " ".repeat(indent + 4);
            let lines: String = items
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
        let patches_next: Vec<&str> = patches.iter().map(String::as_str).collect();
        text += &format!("    patch_strip = {strip},\n");
        text += &format!("    patches = {},\n", string_list(&patches_next, 4));
    }
    for (key, value) in without(args.to_vec(), &["module_name", "patch_strip", "patches"]) {
        text += &format!("    {key} = {value},\n");
    }
    text.push(')');
    text
}

fn without(args: Vec<(String, String)>, keys: &[&str]) -> Vec<(String, String)> {
    args.into_iter()
        .filter(|entry| !keys.contains(&entry.0.as_str()))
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
        text += &format!(
            "bazel_dep(name = \"{GO_MODULE}\", version = \"{version}\", dev_dependency = True)\n"
        );
    }
    if has_sdk && has_shadow {
        return text;
    }
    text += &format!(
        "{GO_BINDING} = use_extension(\"{bzl}\", \"go_sdk\", dev_dependency = True)\n"
    );
    if !has_sdk {
        let sdks: String = GO_SDKS
            .iter()
            .map(|&(platform, archive, sha)| {
                format!(
                    "        \"{platform}\": [\n            \"{archive}\",\n            \"{sha}\",\n        ],\n"
                )
            })
            .collect();
        text += &format!(
            "{GO_BINDING}.download(\n    sdks = {{\n{sdks}    }},\n    version = \"{GO_SDK_VERSION}\",\n)\n"
        );
    }
    if !has_shadow {
        text += &format!("{GO_BINDING}.{GO_SHADOW_TAG}()\n");
    }
    text
}

fn first_str<'src>(call: &'src Call, index: usize, key: &str) -> Option<&'src str> {
    match call.positional.get(index).or_else(|| call.arg(key)) {
        Some(&Value::Str(ref literal)) => Some(&literal.value),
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
        let part_next = part.trim();
        if part_next.is_empty() {
            continue;
        }
        let (key, value) = part_next.split_once('=')?;
        out.push((key.trim().to_owned(), value.trim().to_owned()));
    }
    Some(out)
}

fn split_top_level(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '#' => while chars.next_if(|next| *next != '\n').is_some() {},
            '"' | '\'' => {
                current.push(ch);
                while let Some(next) = chars.next() {
                    current.push(next);
                    if next == '\\' {
                        if let Some(escaped) = chars.next() {
                            current.push(escaped);
                        }
                    } else if next == ch {
                        break;
                    }
                }
            }
            '(' | '[' | '{' => {
                depth += 1;
                current.push(ch);
            }
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                current.push(ch);
            }
            ',' if depth == 0 => parts.push(mem::take(&mut current)),
            _ => current.push(ch),
        }
    }
    parts.push(current);
    parts
}

#[cfg(test)]
#[path = "user_patches_tests.rs"]
mod tests;
