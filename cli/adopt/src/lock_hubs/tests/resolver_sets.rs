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
            resolver: hub.resolver.as_deref().expect("resolver"),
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
    let blamed: Vec<(&str, bool)> = sets
        .iter()
        .map(|set| {
            let names_file = set
                .unread
                .as_ref()
                .is_some_and(|error| error.to_string().contains(&pubspec(&set.name)));
            (set.name.as_str(), names_file)
        })
        .collect();
    assert_eq!(blamed, [("broken", true), ("dart", false)], "{sets:?}");
    assert_eq!(sets[1].unread, None);
}
