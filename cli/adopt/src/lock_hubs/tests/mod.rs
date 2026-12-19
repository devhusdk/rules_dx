use crate::lock_hubs::{
    LockHubs, MODULE_FILE, lock_of, manifest_of, plan_lock_hubs, plan_pnpm_settings,
    unlocked_manifests,
};
use dx_test_scratch::{tempdir, write};

mod cargo_hubs;
mod excludes;
mod go_pub_maven_hubs;
mod js_and_python_hubs;
mod lock_tag_hubs;
mod lookups;
mod pnpm_tooling;
mod resolver_sets;
mod unlocked_manifests;

pub(super) const MODULE: &str =
    "module(name = \"app\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n";

pub(super) fn expand(template: &str) -> &'static str {
    let mut text = template.to_owned();
    for eco in [
        "cargo", "npm", "uv", "composer", "dub", "luarocks", "maven", "pub",
    ] {
        text = text.replace(&format!("<{eco}:manifest>"), manifest_of(eco).expect("hub"));
        text = text.replace(&format!("<{eco}:lock>"), lock_of(eco).expect("hub"));
    }
    Box::leak(text.into_boxed_str())
}

pub(super) fn lock_stanza(ecosystem: &str, name: &str, dir: &str) -> String {
    let hub = dx_families::hub(ecosystem).expect("hub");
    format!(
        "{e} = use_extension(\"{x}\", \"{e}\")\n{e}.{tag}(name = \"{name}\", lock = \"//{dir}:{lock}\")\n",
        e = hub.ecosystem,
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

pub(super) fn plan(files: &[(&str, &str)]) -> LockHubs {
    let dir = tempdir("lock_hubs");
    write(dir.path(), MODULE_FILE, MODULE).unwrap();
    for entry in files {
        let (rel, text) = (&entry.0, &entry.1);
        write(dir.path(), rel, text).unwrap();
    }
    plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan")
}

pub(super) fn pnpm_settings(files: &[(&str, &str)]) -> Vec<String> {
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
    plan_pnpm_settings(&crate::SourceTree::changing(dir.path())).expect("plan")
}

pub(super) fn unlocked(files: &[(&str, &str)]) -> Vec<&'static str> {
    let dir = tempdir("unlocked");
    for entry in files {
        let (rel, text) = (&entry.0, &entry.1);
        write(dir.path(), rel, text).unwrap();
    }
    unlocked_manifests(dir.path()).expect("hub")
}
