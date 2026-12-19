use super::{expand, lock_stanza, maven_stanza};
use crate::lock_hubs::{MODULE_FILE, ResolverSet, resolver_sets};
use dx_test_scratch::{tempdir, write};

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
