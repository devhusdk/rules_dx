use super::{MODULE, expand, new_text, plan, unlocked};
use crate::lock_hubs::{MODULE_FILE, lock_of, manifest_of, plan_lock_hubs};
use dx_test_scratch::{tempdir, write};

#[test]
fn a_go_mod_without_requirements_gets_no_go_tag() {
    let hubs = plan(&[(
        manifest_of("go").expect("hub"),
        "module example.com/app\n\ngo 1.24\n",
    )]);
    assert_eq!(hubs.edit, None);
}

#[test]
fn a_pub_extension_from_this_repository_is_left_alone() {
    let dir = tempdir("lock_hubs");
    write(
        dir.path(),
        MODULE_FILE,
        &format!(
            "{MODULE}pub = use_extension(\"//dart:extensions.bzl\", \"pub\")\npub.from_lock(\n    name = \"pub_deps\",\n    lock = \"//:{}\",\n)\nuse_repo(pub, \"pub_deps\")\n",
            lock_of("pub").expect("hub")
        ),
    ).unwrap();
    write(dir.path(), lock_of("pub").expect("hub"), "").unwrap();
    write(dir.path(), manifest_of("pub").expect("hub"), "").unwrap();
    assert_eq!(
        plan_lock_hubs(&crate::SourceTree::changing(dir.path()))
            .expect("plan")
            .edit,
        None
    );
}

#[test]
fn a_pubspec_with_no_package_needs_no_lock() {
    for manifest in [
        "name: app\n",
        "name: app\ndependencies:\n",
        "name: app\ndependencies: {}\n",
        "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n",
    ] {
        assert_eq!(
            unlocked(&[(expand("<pub:manifest>"), manifest)]),
            Vec::<&str>::new(),
            "{manifest}"
        );
    }
}

#[test]
fn a_wired_go_mod_is_left_alone() {
    let dir = tempdir("lock_hubs");
    write(
        dir.path(),
        MODULE_FILE,
        &format!(
            "{MODULE}go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//:{}\")\n",
            manifest_of("go").expect("hub")
        ),
    ).unwrap();
    write(
        dir.path(),
        manifest_of("go").expect("hub"),
        "module example.com/app\n",
    )
    .unwrap();
    assert_eq!(
        plan_lock_hubs(&crate::SourceTree::changing(dir.path()))
            .expect("plan")
            .edit,
        None
    );
}

#[test]
fn go_mod_gets_a_go_from_file_tag() {
    let hubs = plan(&[(
        manifest_of("go").expect("hub"),
        "module example.com/app\n\nrequire github.com/a/b v1.0.0\n",
    )]);
    let text = new_text(&hubs);
    assert!(
        text.contains(&format!(
            "go = use_extension(\"@rules_dx//go:extensions.bzl\", \"go\")\ngo.from_file(go_mod = \"//:{}\")\n",
            manifest_of("go").expect("hub")
        )) || text.contains(&format!("go.from_file(\n    go_mod = \"//:{}\",\n)\n", manifest_of("go").expect("hub"))),
        "{text}"
    );
    assert!(!text.contains("use_repo"), "{text}");
}

#[test]
fn maven_manifest_and_lock_get_a_from_toml_hub_with_no_coordinate() {
    let hubs = plan(&[
        (
            manifest_of("maven").expect("hub"),
            "[libraries]\nguava = \"com.google.guava:guava:33.4.0-jre\"\n",
        ),
        (lock_of("maven").expect("hub"), "{}"),
    ]);
    let text = new_text(&hubs);
    assert!(
        text.contains(&format!(
            "maven.from_toml(\n    name = \"maven\",\n    libs_versions_toml = \"//:{}\",\n)\nmaven.install(\n    name = \"maven\",\n    lock_file = \"//:{}\",\n)\nuse_repo(maven, \"maven\")\n",
            manifest_of("maven").expect("hub"),
            lock_of("maven").expect("hub")
        )),
        "{text}"
    );
    assert!(!text.contains("guava"), "{text}");
}

#[test]
fn pubspec_lock_gets_a_pub_deps_hub() {
    let hubs = plan(&[
        (lock_of("pub").expect("hub"), ""),
        (manifest_of("pub").expect("hub"), ""),
    ]);
    let text = new_text(&hubs);
    assert!(!text.contains("bazel_dep(name = \"rules_dart\""), "{text}");
    assert!(
        text.contains(&format!("pub.from_lock(\n    name = \"pub_deps\",\n    lock = \"//:{}\",\n)\nuse_repo(pub, \"pub_deps\")\n", lock_of("pub").expect("hub"))),
        "{text}"
    );
}

#[test]
fn pubspec_lock_without_its_manifest_is_left_alone() {
    assert_eq!(plan(&[(lock_of("pub").expect("hub"), "")]).edit, None);
}
