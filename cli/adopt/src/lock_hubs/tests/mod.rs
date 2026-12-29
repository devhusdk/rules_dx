use crate::AdoptError;
use crate::lock_hubs::lookup::hub_of;
use crate::lock_hubs::{
    LockHubs, MODULE_FILE, PnpmSettings, Unlocked, UnlockedManifest, lock_of, manifest_of,
    plan_lock_hubs, plan_lock_hubs_for_init, plan_pnpm_settings, unlocked_manifests,
};
use crate::source_tree::SourceTree;
use dx_module_bazel::{Arg, ModuleFile, NewTag, RepoImport, Value};
use dx_test_scratch::{tempdir, write};

mod cargo_hubs;
mod excludes;
mod go_folders;
mod go_pub_maven_hubs;
mod js_and_python_hubs;
mod lock_tag_hubs;
mod lookups;
mod pnpm_tooling;
mod python_version;
mod repo_names;
mod resolver_sets;
mod unlocked_manifests;
mod uv_members;

pub(super) const MODULE: &str =
    "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Block {
    pub(super) binding: String,
    pub(super) extension: String,
    pub(super) isolated: bool,
    pub(super) name: String,
    pub(super) repos: Vec<RepoImport>,
    pub(super) tags: Vec<NewTag>,
}

pub(super) fn block(
    binding: &str,
    extension: &str,
    name: &str,
    tags: Vec<NewTag>,
    repos: &[&str],
) -> Block {
    Block {
        binding: binding.to_owned(),
        extension: extension.to_owned(),
        isolated: false,
        name: name.to_owned(),
        repos: repos.iter().copied().map(RepoImport::unrenamed).collect(),
        tags,
    }
}

pub(super) fn hub_block(ecosystem: &str, tags: Vec<NewTag>, repos: &[&str]) -> Block {
    let hub = hub_of(ecosystem).expect("hub");
    block(
        hub.extension_name(),
        &hub.extension,
        hub.extension_name(),
        tags,
        repos,
    )
}

pub(super) fn blocks(text: &str) -> Vec<Block> {
    let file = ModuleFile::parse(text).expect("MODULE.bazel parses");
    file.calls_named("use_extension")
        .map(|call| {
            let binding = call.binding.as_deref().expect("use_extension is bound");
            let positional = |index: usize| {
                call.positional
                    .get(index)
                    .and_then(Value::as_str_literal)
                    .map(|literal| literal.value.as_str())
                    .expect("use_extension names its file and extension")
            };
            let tags = file
                .calls()
                .iter()
                .filter_map(|tag| {
                    let (owner, name) = tag.name.split_once('.')?;
                    (owner == binding).then(|| NewTag {
                        args: tag
                            .named
                            .iter()
                            .map(|entry| (entry.0.clone(), arg(&entry.1)))
                            .collect(),
                        name: name.to_owned(),
                    })
                })
                .collect();
            Block {
                binding: binding.to_owned(),
                extension: positional(0).to_owned(),
                isolated: file.is_isolated(binding, call.line),
                name: positional(1).to_owned(),
                repos: file.repo_imports(binding),
                tags,
            }
        })
        .collect()
}

fn arg(value: &Value) -> Arg {
    let text = |item: &Value| {
        let literal = item
            .as_str_literal()
            .unwrap_or_else(|| panic!("{item:?} is not a string literal"));
        literal.value.clone()
    };
    match *value {
        Value::Str(ref literal) => Arg::Str(literal.value.clone()),
        Value::Ident(ref word) if word == "True" => Arg::Bool(true),
        Value::Ident(ref word) if word == "False" => Arg::Bool(false),
        Value::List(ref items) => Arg::List(items.iter().map(text).collect()),
        Value::Dict(ref entries) => Arg::Dict(
            entries
                .iter()
                .map(|entry| (text(&entry.0), text(&entry.1)))
                .collect(),
        ),
        Value::Computed { .. } | Value::Ident(_) | Value::Int(_) => {
            panic!("{value:?} is not a literal")
        }
    }
}

pub(super) fn expand(template: &str) -> &'static str {
    let mut text = template.to_owned();
    for eco in [
        "cargo", "npm", "uv", "composer", "dub", "hex", "luarocks", "maven", "pub",
    ] {
        let manifest = manifest_of(eco).expect("hub").replace('*', "app-1.0-1");
        text = text.replace(&format!("<{eco}:manifest>"), &manifest);
        text = text.replace(&format!("<{eco}:lock>"), lock_of(eco).expect("hub"));
    }
    Box::leak(text.into_boxed_str())
}

pub(super) fn lock_stanza(ecosystem: &str, name: &str, dir: &str) -> String {
    let hub = dx_families::hub(ecosystem).expect("hub");
    format!(
        "{e} = use_extension(\"{x}\", \"{e}\")\n{e}.{tag}(name = \"{name}\", lock = \"//{dir}:{lock}\")\n",
        e = hub.extension_name(),
        x = hub.extension,
        tag = hub.tag.as_deref().expect("tag"),
        lock = hub.lock.as_deref().expect("lock"),
    )
}

pub(super) fn maven_stanza(name: &str) -> String {
    format!(
        "maven.from_toml(name = \"{name}\", libs_versions_toml = \"//{name}:{}\")\nmaven.install(name = \"{name}\", lock_file = \"//{name}:{}\")\n",
        expand("<maven:manifest>"),
        expand("<maven:lock>"),
    )
}

pub(super) fn new_text(hubs: &LockHubs) -> &str {
    &hubs.edit.as_ref().expect("an edit").new
}

pub(super) fn planned(hubs: &LockHubs) -> Vec<Block> {
    let edit = hubs.edit.as_ref().expect("an edit");
    let deps = |text: &str| {
        ModuleFile::parse(text)
            .expect("MODULE.bazel parses")
            .calls_named("bazel_dep")
            .map(|call| call.str("name").expect("bazel_dep name").to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(deps(&edit.new), deps(&edit.old), "{}", edit.new);
    blocks(&edit.new)
}

pub(super) fn plan(files: &[(&str, &str)]) -> LockHubs {
    plan_with(files, plan_lock_hubs)
}

pub(super) fn plan_for_init(files: &[(&str, &str)]) -> LockHubs {
    plan_with(files, |tree| {
        plan_lock_hubs_for_init(tree, MODULE.to_owned())
    })
}

fn plan_with(
    files: &[(&str, &str)],
    run: impl FnOnce(&SourceTree) -> Result<LockHubs, AdoptError>,
) -> LockHubs {
    let dir = tempdir("lock_hubs");
    write(dir.path(), MODULE_FILE, MODULE).unwrap();
    for entry in files {
        let (rel, text) = (&entry.0, &entry.1);
        write(dir.path(), rel, text).unwrap();
    }
    run(&SourceTree::changing(dir.path())).expect("plan")
}

pub(super) fn pnpm_settings(files: &[(&str, &str)]) -> Vec<PnpmSettings> {
    let module = format!(
        "{MODULE}\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"npm\", pnpm_lock = \"//:{}\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//apps/web:{}\")\nnpm.npm_translate_lock(name = \"ext\", pnpm_lock = \"@other//:{}\")\nuse_repo(npm, \"npm\", \"web\", \"ext\")\n",
        lock_of("npm").expect("hub"),
        lock_of("npm").expect("hub"),
        lock_of("npm").expect("hub"),
    );
    let dir = tempdir("pnpm_settings");
    write(dir.path(), MODULE_FILE, &module).unwrap();
    for entry in files {
        let (rel, text) = (&entry.0, &entry.1);
        write(dir.path(), rel, text).unwrap();
    }
    plan_pnpm_settings(&SourceTree::changing(dir.path())).expect("plan")
}

pub(super) fn unlocked(files: &[(&str, &str)]) -> Vec<String> {
    let dir = tempdir("unlocked");
    for entry in files {
        let (rel, text) = (&entry.0, &entry.1);
        write(dir.path(), rel, text).unwrap();
    }
    paths(&unlocked_manifests(&SourceTree::changing(dir.path())).expect("hub"))
}

pub(super) fn paths(unlocked: &Unlocked) -> Vec<String> {
    assert_eq!(unlocked.notes, Vec::<String>::new());
    unlocked
        .manifests
        .iter()
        .map(UnlockedManifest::path)
        .collect()
}
