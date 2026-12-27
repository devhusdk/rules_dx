use super::{MODULE, block, expand, hub_block, plan, planned, unlocked};
use crate::lock_hubs::tags::{string, tag};
use crate::lock_hubs::{MODULE_FILE, lock_of, manifest_of, plan_lock_hubs};
use dx_error::Location;
use dx_test_scratch::{tempdir, write};

const FLUTTER_PUBSPEC: &str = "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n";

#[test]
fn a_go_mod_without_requirements_gets_no_go_tag() {
    let hubs = plan(&[(
        manifest_of("go").expect("hub"),
        "module example.com/app\n\ngo 1.24\n",
    )]);
    assert_eq!(hubs.edit, None);
}

#[test]
fn a_go_mod_that_cannot_be_parsed_is_an_error_that_names_it() {
    let dir = tempdir("lock_hubs");
    let manifest = manifest_of("go").expect("hub");
    write(dir.path(), MODULE_FILE, MODULE).unwrap();
    write(dir.path(), manifest, "module example.com/app\nrequire (\n").unwrap();
    let error = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect_err("broken");
    assert_eq!(error.location(), Some(Location::new(manifest)));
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
        "name: app\nenvironment:\n  sdk: ^3.0.0\n",
    ] {
        assert_eq!(
            unlocked(&[(expand("<pub:manifest>"), manifest)]),
            Vec::<&str>::new(),
            "{manifest}"
        );
    }
}

#[test]
fn a_flutter_pubspec_needs_a_lock_for_the_packages_of_the_sdk() {
    assert_eq!(
        unlocked(&[(expand("<pub:manifest>"), FLUTTER_PUBSPEC)]),
        [manifest_of("pub").expect("hub")]
    );
}

#[test]
fn a_flutter_pubspec_lock_is_wired_through_the_flutter_extension() {
    let files = [
        (lock_of("pub").expect("hub"), ""),
        (manifest_of("pub").expect("hub"), FLUTTER_PUBSPEC),
    ];
    let hubs = plan(&files);
    let tags = vec![tag(
        "from_lock",
        vec![
            ("name", string("pub_deps")),
            ("lock", string(expand("//:<pub:lock>"))),
        ],
    )];
    assert_eq!(
        planned(&hubs),
        [block(
            "pub",
            "@rules_dx//flutter:extensions.bzl",
            "pub",
            tags,
            &["pub_deps"]
        )]
    );
    let dir = tempdir("lock_hubs");
    write(dir.path(), MODULE_FILE, &hubs.edit.expect("edit").new).unwrap();
    for (path, text) in files {
        write(dir.path(), path, text).unwrap();
    }
    let again = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan");
    assert_eq!(again.edit, None);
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
    let hubs = plan(&[
        (
            manifest_of("go").expect("hub"),
            "module example.com/app\n\nrequire github.com/a/b v1.0.0\n\nreplace github.com/a/b => ./b // local copy\n",
        ),
        (lock_of("go").expect("hub"), ""),
    ]);
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "go",
            vec![tag(
                "from_file",
                vec![(
                    "go_mod",
                    string(&format!("//:{}", manifest_of("go").expect("hub")))
                )]
            )],
            &[]
        )]
    );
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
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "maven",
            vec![
                tag(
                    "from_toml",
                    vec![
                        ("name", string("maven")),
                        ("libs_versions_toml", string(expand("//:<maven:manifest>"))),
                    ]
                ),
                tag(
                    "install",
                    vec![
                        ("name", string("maven")),
                        ("lock_file", string(expand("//:<maven:lock>"))),
                    ]
                ),
            ],
            &["maven"]
        )]
    );
}

#[test]
fn pubspec_lock_gets_a_pub_deps_hub() {
    let hubs = plan(&[
        (lock_of("pub").expect("hub"), ""),
        (manifest_of("pub").expect("hub"), ""),
    ]);
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "pub",
            vec![tag(
                "from_lock",
                vec![
                    ("name", string("pub_deps")),
                    ("lock", string(expand("//:<pub:lock>"))),
                ]
            )],
            &["pub_deps"]
        )]
    );
}

#[test]
fn pubspec_lock_without_its_manifest_is_left_alone() {
    assert_eq!(plan(&[(lock_of("pub").expect("hub"), "")]).edit, None);
}

#[test]
fn a_catalog_in_a_package_of_its_own_is_named_by_that_package() {
    for (build, label) in [
        (None, "//:gradle/libs.versions.toml"),
        (Some("gradle/BUILD.bazel"), "//gradle:libs.versions.toml"),
        (Some("gradle/BUILD"), "//gradle:libs.versions.toml"),
    ] {
        let mut files = vec![
            ("gradle/libs.versions.toml", "[libraries]\n"),
            (lock_of("maven").expect("hub"), "{}"),
        ];
        files.extend(build.map(|path| (path, "")));
        let hubs = plan(&files);
        let named = planned(&hubs)
            .into_iter()
            .flat_map(|block| block.tags)
            .find(|tag| tag.name == "from_toml")
            .expect("from_toml");
        assert_eq!(
            named,
            tag(
                "from_toml",
                vec![
                    ("name", string("maven")),
                    ("libs_versions_toml", string(label)),
                ]
            )
        );
    }
}
