use super::{expand, lock_stanza, maven_stanza};
use crate::lock_hubs::{MODULE_FILE, ResolverSet, resolver_sets};
use dx_test_scratch::{tempdir, write};
use std::fs;

#[test]
fn resolver_sets_need_a_resolver_and_the_manifest() {
    let dir = tempdir("resolver_sets");
    let module = [
        lock_stanza("composer", "web", "php"),
        lock_stanza("composer", "gone", "old"),
        lock_stanza("pub", "dart", "dart"),
        lock_stanza("pub", "app", "app"),
        "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n".to_owned(),
        maven_stanza("jvm"),
        maven_stanza("rje"),
    ]
    .concat();
    write(dir.path(), MODULE_FILE, &module).unwrap();
    write(
        dir.path(),
        &format!("dart/{}", expand("<pub:manifest>")),
        "",
    )
    .unwrap();
    write(
        dir.path(),
        &format!("app/{}", expand("<pub:manifest>")),
        "dependencies:\n  flutter:\n    sdk: flutter\n",
    )
    .unwrap();
    write(
        dir.path(),
        &format!("php/{}", expand("<composer:manifest>")),
        "{}",
    )
    .unwrap();
    for jvm in ["jvm", "rje"] {
        write(
            dir.path(),
            &format!("{jvm}/{}", expand("<maven:manifest>")),
            "",
        )
        .unwrap();
    }
    write(
        dir.path(),
        &format!("jvm/{}", expand("<maven:lock>")),
        "{\n  \"__DX_INPUTS_SHA256\": \"00\"\n}\n",
    )
    .unwrap();
    write(
        dir.path(),
        &format!("rje/{}", expand("<maven:lock>")),
        "{\n  \"__INPUT_ARTIFACTS_HASH\": 1\n}\n",
    )
    .unwrap();
    let sets = resolver_sets(&crate::SourceTree::changing(dir.path())).expect("sets");
    let set = |name: &str, directory: &str, ecosystem: &str| {
        let hub = dx_families::hub(ecosystem).expect("hub");
        ResolverSet {
            name: name.to_owned(),
            dir: directory.to_owned(),
            ecosystem: &hub.ecosystem,
            manifest: &hub.manifest,
            members: Vec::new(),
            resolver: hub.resolver.clone().expect("resolver"),
            unread: None,
        }
    };
    assert_eq!(
        sets,
        [
            set("dart", "dart", "pub"),
            set("jvm", "jvm", "maven"),
            set("web", "php", "composer"),
        ]
    );
    let none = tempdir("resolver_sets_none");
    assert_eq!(
        resolver_sets(&crate::SourceTree::changing(none.path())).expect("sets"),
        []
    );
}

#[test]
fn a_pubspec_it_cannot_read_marks_only_its_own_set() {
    let dir = tempdir("resolver_sets_unread");
    let module = ["broken", "dart"].map(|name| lock_stanza("pub", name, name));
    write(dir.path(), MODULE_FILE, &module.concat()).unwrap();
    let pubspec = |name: &str| format!("{name}/{}", expand("<pub:manifest>"));
    write(dir.path(), &pubspec("dart"), "name: dart\n").unwrap();
    write(dir.path(), &pubspec("broken"), "").unwrap();
    fs::write(dir.path().join(pubspec("broken")), b"\xff").expect("bytes");
    let sets = resolver_sets(&crate::SourceTree::changing(dir.path())).expect("sets");
    assert_eq!(
        blamed(&sets),
        [("broken", true), ("dart", false)],
        "{sets:?}"
    );
    assert_eq!(sets[1].unread, None);
}

fn blamed(sets: &[ResolverSet]) -> Vec<(&str, bool)> {
    sets.iter()
        .map(|set| {
            let manifest = format!("{}/{}", set.dir, set.manifest);
            let names_file = set
                .unread
                .as_ref()
                .is_some_and(|error| error.to_string().contains(&manifest));
            (set.name.as_str(), names_file)
        })
        .collect()
}

#[cfg(unix)]
#[test]
fn a_manifest_link_it_cannot_follow_keeps_its_set() {
    let dir = tempdir("resolver_sets_loop");
    let module = [("pub", "app"), ("pub", "gone"), ("composer", "web")]
        .map(|(ecosystem, name)| lock_stanza(ecosystem, name, name));
    write(dir.path(), MODULE_FILE, &module.concat()).unwrap();
    for (ecosystem, name) in [("pub", "app"), ("composer", "web")] {
        let set_dir = dir.path().join(name);
        fs::create_dir_all(&set_dir).expect("dir");
        let manifest = set_dir.join(&dx_families::hub(ecosystem).expect("hub").manifest);
        std::os::unix::fs::symlink(&manifest, &manifest).expect("symlink loop");
    }
    let sets = resolver_sets(&crate::SourceTree::changing(dir.path())).expect("sets");
    assert_eq!(blamed(&sets), [("app", true), ("web", true)], "{sets:?}");
}

#[test]
fn a_terraform_hub_resolves_beside_either_kind_of_file() {
    let hub = dx_families::hub("terraform").expect("hub");
    let dir = tempdir("resolver_sets_terraform");
    let module = ["infra", "json", "gone"].map(|name| lock_stanza("terraform", name, name));
    write(dir.path(), MODULE_FILE, &module.concat()).unwrap();
    write(dir.path(), "infra/main.tf", "").unwrap();
    write(dir.path(), "json/main.tf.json", "{}").unwrap();
    write(dir.path(), "gone/README.md", "").unwrap();
    let sets = resolver_sets(&crate::SourceTree::changing(dir.path())).expect("sets");
    assert_eq!(
        sets,
        ["infra", "json"].map(|name| ResolverSet {
            name: name.to_owned(),
            dir: name.to_owned(),
            ecosystem: &hub.ecosystem,
            manifest: &hub.manifest,
            members: Vec::new(),
            resolver: hub.resolver.clone().expect("resolver"),
            unread: None,
        })
    );
}

#[test]
fn a_renamed_rules_dx_names_the_resolver() {
    let dir = tempdir("resolver_sets_renamed");
    let module = format!(
        "bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n{}",
        lock_stanza("terraform", "infra", "infra").replace("@rules_dx//", "@dx//")
    );
    write(dir.path(), MODULE_FILE, &module).unwrap();
    write(dir.path(), "infra/main.tf", "").unwrap();
    let sets = resolver_sets(&crate::SourceTree::changing(dir.path())).expect("sets");
    let resolvers: Vec<&str> = sets.iter().map(|set| set.resolver.as_str()).collect();
    assert_eq!(resolvers, ["@dx//terraform/private/tools/lock"]);
}
