extern crate alloc;
#[cfg(test)]
#[path = "user_patches_tests.rs"]
mod tests;
use crate::AdoptError;
use crate::includes::module_include;
use crate::module_pin;
use crate::module_pin::{ModuleEdit, read_error, read_if_exists};
use alloc::collections::BTreeSet;
use core::cmp::Reverse;
use core::fmt::Display;
use core::fmt::Write as _;
use core::mem;
use core::ops::Range;
use dx_atomic_fs::path_io::if_exists;
use dx_error::DxError;
use dx_generate::{GITLAB_CI, generated_attributes};
use dx_merge::block;
use dx_module_bazel::{Call, ModuleFile, Value, compare_module_versions};
use dx_user_patches::{GO_SDK_VERSION, GO_SDKS};
pub use dx_user_patches::{MODULES, Module, Patch};
use std::fs;

use std::path::Path;

const MODULE_FILE: &str = "MODULE.bazel";

pub(crate) const DIR: &str = "third_party/rules_dx";

const PACKAGE: &str = "//third_party/rules_dx:";

const INCLUDE_FILE: &str = "rules_dx.MODULE.bazel";

const INCLUDE_LABEL: &str = "//third_party/rules_dx:rules_dx.MODULE.bazel";

const HEADER: &str = "# Managed by dx generate: the patches rules_dx gives its users, pinned to the versions it tests.\n\n";

const BUILD_HEADER: &str = "# Managed by dx generate; it rewrites this directory.\n\n";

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

const LLVM_MODULE: &str = "llvm";

const LLVM_RUNTIMES_PATCH: &str = "prebuilt_runtimes.patch";

const LLVM_PATCHES: &str = "_DX_LLVM_PATCHES";

const LLVM_BINDING: &str = "dx_llvm";

const LLVM_RUNTIMES_TAG: &str = "prebuilt_runtimes";

const LLVM_RUNTIMES_INDEX: &str = "//cli/prebuilt:prebuilt.json";

const LLVM_PROJECT_REPO: &str = "llvm-project";

#[derive(Debug, Default, Eq, PartialEq)]
pub struct UserPatches {
    pub edits: Vec<ModuleEdit>,
    pub notes: Vec<String>,
    pub removals: Vec<String>,
}

enum Decision<'src> {
    Include,
    Merge(&'src Call, Vec<(String, String)>),
    Skip(String),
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

#[inline]
pub fn plan_user_patches(root: &Path) -> Result<UserPatches, AdoptError> {
    plan_with(root, MODULES)
}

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

#[inline]
pub fn apply(root: &Path, plan: &UserPatches, wrote: &mut Vec<String>) -> Result<(), AdoptError> {
    let outcome = module_pin::write_edits_or_create(root, &plan.edits);
    wrote.extend(
        plan.edits
            .iter()
            .filter(|edit| {
                outcome.is_ok() || dx_atomic_fs::holds(&root.join(&edit.path), edit.new.as_bytes())
            })
            .map(|edit| edit.path.clone()),
    );
    outcome?;
    for path in &plan.removals {
        fs::remove_file(root.join(path)).map_err(|error| AdoptError::WriteFile {
            path: path.clone(),
            detail: error.to_string(),
        })?;
        wrote.push(format!("removed:{path}"));
    }
    Ok(())
}

fn is_dev(call: &Call) -> bool {
    matches!(call.arg("dev_dependency"), Some(Value::Ident(ident)) if ident == "True")
}

fn include_text(dev: bool) -> String {
    let flag = if dev { ", dev_dependency = True" } else { "" };
    format!("include(\"{INCLUDE_LABEL}\"{flag})")
}

fn our_includes(file: &ModuleFile) -> impl Iterator<Item = &Call> {
    file.calls_named("include")
        .filter(|call| first_str(call, 0, "label") == Some(INCLUDE_LABEL))
}

fn include_lines(text: &str, file: &ModuleFile) -> Vec<Range<usize>> {
    our_includes(file)
        .map(|call| {
            let start = text
                .get(..call.span.start)
                .map_or(0, |before| before.trim_end().len());
            start..call.span.end
        })
        .collect()
}

#[inline]
pub fn plan_with<'src>(
    root: &Path,
    modules: impl IntoIterator<Item = &'src Module>,
) -> Result<UserPatches, AdoptError> {
    match read_if_exists(root, MODULE_FILE)? {
        Some(text) => plan_over(root, text, modules, root.join(GITLAB_CI).exists()),
        None => Ok(UserPatches::default()),
    }
}

#[inline]
pub fn plan_over<'src>(
    root: &Path,
    text: String,
    modules: impl IntoIterator<Item = &'src Module>,
    gitlab: bool,
) -> Result<UserPatches, AdoptError> {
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
    let mut patched: Vec<&Module> = Vec::new();
    let mut go = None;
    let mut llvm = None;
    for module in modules {
        let in_graph = !module.opt_in
            || user
                .iter()
                .chain(&included_next)
                .any(|call| call.name == "bazel_dep" && call.str("name") == Some(module.name));
        if !in_graph {
            continue;
        }
        let version = format!("\"{}\"", module.version);
        let ours = labels(module);
        match decide(&text, module, &user, &included_next) {
            Decision::Skip(reason) => {
                plan.notes.push(format!(
                    "warning: {MODULE_FILE} {reason}, so the rules_dx patches for {} do not apply",
                    module.name
                ));
                continue;
            }
            Decision::Include => {
                let args = [("version".to_owned(), version)];
                let listed = if module.name == LLVM_MODULE
                    && module
                        .patches
                        .iter()
                        .any(|patch| patch.file == LLVM_RUNTIMES_PATCH)
                {
                    llvm = Some(module.version);
                    writeln!(body, "{LLVM_PATCHES} = {}\n", string_list(&refs(&ours), 0))
                        .unwrap_or_default();
                    Some(LLVM_PATCHES.to_owned())
                } else {
                    patch_list(&ours)
                };
                body.push_str(&override_text(
                    module.name,
                    module.patch_strip,
                    listed.as_deref(),
                    &args,
                ));
                body.push_str("\n\n");
            }
            Decision::Merge(call, args) => {
                let mut args_next = without(args, &["version"]);
                args_next.insert(0, ("version".to_owned(), version));
                let merged_patches = [their_patches(call), ours].concat();
                edits.push((
                    call.span.clone(),
                    override_text(
                        module.name,
                        module.patch_strip,
                        patch_list(&merged_patches).as_deref(),
                        &args_next,
                    ),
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
        let merged = edits.iter().any(|entry| {
            let range = &entry.0;
            *range == call.span
        });
        if merged || !call.str_list("patches").iter().any(|label| is_ours(label)) {
            continue;
        }
        if let Some(args) = arguments(&text, call) {
            let name = call.str("module_name").unwrap_or_default();
            let strip = args
                .iter()
                .find(|entry| entry.0 == "patch_strip")
                .and_then(|entry| entry.1.parse().ok())
                .unwrap_or(0);
            edits.push((
                call.span.clone(),
                override_text(
                    name,
                    strip,
                    patch_list(&their_patches(call)).as_deref(),
                    &args,
                ),
            ));
        }
    }
    if let Some(version) = go {
        body.push_str(&go_sdk_text(&user, &included_next, version));
    }
    if let Some(version) = llvm {
        let runtimes = llvm_runtimes_text(&user, &included_next, rules_dx, version);
        if !runtimes.is_empty() && !body.ends_with("\n\n") {
            body.push('\n');
        }
        body.push_str(&runtimes);
    }
    let present = include_lines(&text, &file);
    if body.is_empty() {
        edits.extend(present.into_iter().map(|range| (range, String::new())));
    } else if present.is_empty() {
        let eol = block::eol(&text);
        let mut below = text.get(rules_dx.span.end..).unwrap_or_default().lines();
        let at = rules_dx.span.end + below.next().map_or(0, str::len);
        let gap = if below.next().is_none_or(|line| line.trim().is_empty()) {
            ""
        } else {
            eol
        };
        edits.push((
            at..at,
            format!("{eol}{eol}{}{gap}", include_text(is_dev(rules_dx))),
        ));
    } else {
        edits.extend(
            our_includes(&file)
                .filter(|call| is_dev(call) != is_dev(rules_dx))
                .map(|call| (call.span.clone(), include_text(is_dev(rules_dx)))),
        );
    }
    let mut out = text.clone();
    edits.sort_by_key(|entry| {
        let range = &entry.0;
        Reverse(range.start)
    });
    for (range, replacement) in edits {
        out.replace_range(range, &replacement);
    }
    let _output = ModuleFile::parse(&out).map_err(refuse)?;
    let mut wanted = BTreeSet::new();
    let mut want = |path: String, content: &str, plan_2: &mut UserPatches| {
        plan_2.edits.extend(file_edit(root, path.clone(), content)?);
        let _inserted = wanted.insert(path);
        Ok::<_, AdoptError>(())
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
        let build = format!(
            "{BUILD_HEADER}exports_files({})\n",
            string_list(&names_next, 0)
        );
        let attributes = format!("* -text {}\n", generated_attributes(gitlab));
        want(format!("{DIR}/.gitattributes"), &attributes, &mut plan)?;
        want(format!("{DIR}/BUILD.bazel"), &build, &mut plan)?;
        for module in &patched {
            for patch in module.patches {
                want(
                    format!("{DIR}/{}", file_name(module, patch.file)),
                    &consumer_text(patch.text),
                    &mut plan,
                )?;
            }
        }
    }
    if !body.is_empty() {
        let include = format!("{HEADER}{}\n", body.trim_end());
        want(format!("{DIR}/{INCLUDE_FILE}"), &include, &mut plan)?;
    }
    plan.removals = stale_files(root, &wanted)?;
    if out != text {
        plan.edits.push(ModuleEdit {
            path: MODULE_FILE.to_owned(),
            old: text,
            new: out,
        });
    }
    Ok(plan)
}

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
    let read_include = |label: &str| {
        if label == INCLUDE_LABEL {
            Ok(String::new())
        } else {
            module_include(root, label)
        }
    };
    dx_module_bazel::load_with_includes(text, &read_include)
        .map_err(|error| error.into_error(refuse_at))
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

fn file_edit(root: &Path, path: String, want: &str) -> Result<Option<ModuleEdit>, AdoptError> {
    let old = read_if_exists(root, &path)?.unwrap_or_default();
    Ok((old != want).then(|| ModuleEdit {
        path,
        old,
        new: want.to_owned(),
    }))
}

fn stale_files(root: &Path, wanted: &BTreeSet<String>) -> Result<Vec<String>, AdoptError> {
    let Some(listed) = if_exists(fs::read_dir(root.join(DIR))).map_err(read_error(DIR))? else {
        return Ok(Vec::new());
    };
    let entries: Vec<fs::DirEntry> = listed.collect::<Result<_, _>>().map_err(read_error(DIR))?;
    let mut stale: Vec<String> = entries
        .into_iter()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| format!("{DIR}/{}", entry.file_name().to_string_lossy()))
        .filter(|path| !wanted.contains(path))
        .collect();
    stale.sort();
    Ok(stale)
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

fn decide<'src>(
    text: &str,
    module: &Module,
    user: &[&'src Call],
    included: &[&Call],
) -> Decision<'src> {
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

pub(crate) fn string_list(items: &[&str], indent: usize) -> String {
    match items {
        [] => "[]".to_owned(),
        [one] => format!("[\"{one}\"]"),
        many => {
            let pad = " ".repeat(indent + 4);
            let lines = many.iter().fold(String::new(), |mut out, item| {
                writeln!(out, "{pad}\"{item}\",").unwrap_or_default();
                out
            });
            format!("[\n{lines}{}]", " ".repeat(indent))
        }
    }
}

fn refs(items: &[String]) -> Vec<&str> {
    items.iter().map(String::as_str).collect()
}

fn patch_list(patches: &[String]) -> Option<String> {
    (!patches.is_empty()).then(|| string_list(&refs(patches), 4))
}

fn override_text(
    name: &str,
    strip: u32,
    patches: Option<&str>,
    args: &[(String, String)],
) -> String {
    let mut text = format!("single_version_override(\n    module_name = \"{name}\",\n");
    if let Some(patches_next) = patches {
        writeln!(text, "    patch_strip = {strip},").unwrap_or_default();
        writeln!(text, "    patches = {patches_next},").unwrap_or_default();
    }
    for (key, value) in without(args.to_vec(), &["module_name", "patch_strip", "patches"]) {
        writeln!(text, "    {key} = {value},").unwrap_or_default();
    }
    text.push(')');
    text
}

fn without(args: Vec<(String, String)>, keys: &[&str]) -> Vec<(String, String)> {
    args.into_iter()
        .filter(|entry| {
            let key = &entry.0;
            !keys.contains(&key.as_str())
        })
        .collect()
}

fn dependency<'src>(all: &[&'src Call], module: &'src str) -> (Option<&'src Call>, &'src str) {
    let dep = all
        .iter()
        .copied()
        .find(|call| call.name == "bazel_dep" && call.str("name") == Some(module));
    let repo = dep
        .and_then(|call| call.str("repo_name").or_else(|| call.str("name")))
        .unwrap_or(module);
    (dep, repo)
}

fn other_bindings<'src>(
    all: &[&'src Call],
    bzl: &str,
    extension: &str,
    ours: &str,
) -> Vec<&'src str> {
    all.iter()
        .filter(|call| call.name == "use_extension")
        .filter(|call| {
            first_str(call, 0, "extension_bzl_file") == Some(bzl)
                && first_str(call, 1, "extension_name") == Some(extension)
        })
        .filter_map(|call| call.binding.as_deref())
        .filter(|binding| *binding != ours)
        .collect()
}

fn tagged(all: &[&Call], bzl: &str, extension: &str, ours: &str, tag: &str) -> bool {
    let bindings = other_bindings(all, bzl, extension, ours);
    all.iter().any(|call| {
        bindings
            .iter()
            .any(|binding| call.name == format!("{binding}.{tag}"))
    })
}

fn llvm_runtimes_text(
    user: &[&Call],
    included: &[&Call],
    rules_dx: &Call,
    version: &str,
) -> String {
    let all: Vec<&Call> = user.iter().chain(included).copied().collect();
    let (dep, repo) = dependency(&all, LLVM_MODULE);
    let bzl = format!("@{repo}//extensions:llvm.bzl");
    if tagged(&all, &bzl, LLVM_MODULE, LLVM_BINDING, LLVM_RUNTIMES_TAG) {
        return String::new();
    }
    let mut text = String::new();
    if dep.is_none() {
        writeln!(
            text,
            "bazel_dep(name = \"{LLVM_MODULE}\", version = \"{version}\", dev_dependency = True)\n"
        )
        .unwrap_or_default();
    }
    let index_repo = rules_dx
        .str("repo_name")
        .or_else(|| rules_dx.str("name"))
        .unwrap_or_default();
    writeln!(
        text,
        "{LLVM_BINDING} = use_extension(\"{bzl}\", \"{LLVM_MODULE}\", dev_dependency = True)\n{LLVM_BINDING}.{LLVM_RUNTIMES_TAG}(\n    index = \"@{index_repo}{LLVM_RUNTIMES_INDEX}\",\n    patches = {LLVM_PATCHES},\n)"
    )
    .unwrap_or_default();
    // Why: the extension asks the root module for this repository, so `bazel mod tidy` would add
    // the import to this file and the next `dx check` would report the file as changed.
    if other_bindings(&all, &bzl, LLVM_MODULE, LLVM_BINDING).is_empty() {
        writeln!(text, "use_repo({LLVM_BINDING}, \"{LLVM_PROJECT_REPO}\")").unwrap_or_default();
    }
    text
}

fn go_sdk_text(user: &[&Call], included: &[&Call], version: &str) -> String {
    let all: Vec<&Call> = user.iter().chain(included).copied().collect();
    let (dep, repo) = dependency(&all, GO_MODULE);
    let bzl = format!("@{repo}//go:extensions.bzl");
    let tagged = |tag: &str| tagged(&all, &bzl, "go_sdk", GO_BINDING, tag);
    let has_sdk = GO_SDK_TAGS.iter().any(|tag| tagged(tag));
    let has_shadow = tagged(GO_SHADOW_TAG);
    let mut text = String::new();
    if dep.is_none() {
        writeln!(
            text,
            "bazel_dep(name = \"{GO_MODULE}\", version = \"{version}\", dev_dependency = True)"
        )
        .unwrap_or_default();
    }
    if has_sdk && has_shadow {
        return text;
    }
    if dep.is_none() {
        text.push('\n');
    }
    writeln!(
        text,
        "{GO_BINDING} = use_extension(\"{bzl}\", \"go_sdk\", dev_dependency = True)"
    )
    .unwrap_or_default();
    if !has_sdk {
        let sdks = GO_SDKS.iter().fold(String::new(), |mut out, entry| {
            let (platform, archive, sha) = (&entry.0, &entry.1, &entry.2);
            writeln!(
                out,
                "        \"{platform}\": [\n            \"{archive}\",\n            \"{sha}\",\n        ],"
            )
            .unwrap_or_default();
            out
        });
        writeln!(
            text,
            "{GO_BINDING}.download(\n    sdks = {{\n{sdks}    }},\n    version = \"{GO_SDK_VERSION}\",\n)"
        )
        .unwrap_or_default();
    }
    if !has_shadow {
        writeln!(text, "{GO_BINDING}.{GO_SHADOW_TAG}()").unwrap_or_default();
    }
    text
}

fn first_str<'src>(call: &'src Call, index: usize, key: &str) -> Option<&'src str> {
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
