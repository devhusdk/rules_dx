use super::{MODULE, block, expand, hub_block, plan, planned, unlocked};
use crate::lock_hubs::tags::{string, tag};
use crate::lock_hubs::{
    MODULE_FILE, lock_of, manifest_of, plan_lock_hubs, plan_maven_repositories,
};
use crate::source_tree::SourceTree;
use core::fmt::Write as _;
use dx_error::Location;
use dx_module_bazel::{Arg, NewTag};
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
    let error = plan_lock_hubs(&SourceTree::changing(dir.path())).expect_err("broken");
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
        plan_lock_hubs(&SourceTree::changing(dir.path()))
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
    let again = plan_lock_hubs(&SourceTree::changing(dir.path())).expect("plan");
    assert_eq!(again.edit, None);
}

fn from_lock(name: &str, lock: &str, resolve: &[(&str, &str)]) -> NewTag {
    let mut args = vec![("name", string(name)), ("lock", string(lock))];
    if !resolve.is_empty() {
        args.push((
            "resolve",
            Arg::Dict(
                resolve
                    .iter()
                    .map(|entry| (entry.0.to_owned(), entry.1.to_owned()))
                    .collect(),
            ),
        ));
    }
    tag("from_lock", args)
}

fn locked_paths(packages: &[(&str, &str)]) -> String {
    let mut text = "packages:\n".to_owned();
    for &(name, path) in packages {
        write!(
            text,
            "  {name}:\n    dependency: \"direct main\"\n    description:\n      path: \"{path}\"\n      relative: true\n    source: path\n    version: \"1.0.0\"\n"
        )
        .expect("text");
    }
    text
}

#[test]
fn every_pubspec_lock_gets_a_hub_that_maps_the_path_packages() {
    let example = locked_paths(&[
        ("fade", ".."),
        ("shapes", "../packages/shapes"),
        ("gone", "../packages/gone"),
        ("outside", "../../outside"),
        ("absolute", "/packages/shapes"),
        ("module", "../module"),
    ]);
    let files = [
        ("pubspec.yaml", FLUTTER_PUBSPEC),
        ("pubspec.lock", ""),
        ("example/pubspec.yaml", FLUTTER_PUBSPEC),
        ("example/pubspec.lock", example.as_str()),
        ("packages/shapes/pubspec.yaml", "name: shapes\n"),
        ("module/MODULE.bazel", ""),
        ("module/pubspec.yaml", "name: module\n"),
        ("tool/pubspec.yaml", "name: tool\n"),
        ("tool/pubspec.lock", "packages: {}\n"),
    ];
    let hubs = plan(&files);
    let tool = from_lock("pub_deps_tool", "//tool:pubspec.lock", &[]);
    let root = from_lock("pub_deps", "//:pubspec.lock", &[]);
    let nested = from_lock(
        "pub_deps_example",
        "//example:pubspec.lock",
        &[("fade", "//:fade"), ("shapes", "//packages/shapes:shapes")],
    );
    assert_eq!(hubs.notes, Vec::<String>::new());
    assert_eq!(
        planned(&hubs),
        [
            hub_block("pub", vec![tool], &["pub_deps_tool"]),
            block(
                "dx_pub",
                "@rules_dx//flutter:extensions.bzl",
                "pub",
                vec![root, nested],
                &["pub_deps", "pub_deps_example"]
            )
        ]
    );
    let dir = tempdir("lock_hubs");
    write(dir.path(), MODULE_FILE, &hubs.edit.expect("edit").new).unwrap();
    for (path, text) in files {
        write(dir.path(), path, text).unwrap();
    }
    let again = plan_lock_hubs(&SourceTree::changing(dir.path())).expect("plan");
    assert_eq!(again.edit, None);
}

#[test]
fn the_first_pubspec_lock_takes_the_plain_name_when_the_root_has_no_pubspec() {
    let hubs = plan(&[
        ("app/pubspec.yaml", "name: app\n"),
        ("app/pubspec.lock", ""),
        ("tool/pubspec.yaml", "name: tool\n"),
        ("tool/pubspec.lock", ""),
    ]);
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "pub",
            vec![
                from_lock("pub_deps", "//app:pubspec.lock", &[]),
                from_lock("pub_deps_tool", "//tool:pubspec.lock", &[]),
            ],
            &["pub_deps", "pub_deps_tool"]
        )]
    );
}

#[test]
fn a_taken_root_hub_name_still_wires_the_pubspec_locks_of_other_folders() {
    let module =
        format!("{MODULE}bazel_dep(name = \"other\", version = \"1\", repo_name = \"pub_deps\")\n");
    let hubs = plan(&[
        (MODULE_FILE, module.as_str()),
        ("pubspec.yaml", "name: root\n"),
        ("pubspec.lock", ""),
        ("tool/pubspec.yaml", "name: tool\n"),
        ("tool/pubspec.lock", ""),
    ]);
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "pub",
            vec![from_lock("pub_deps_tool", "//tool:pubspec.lock", &[])],
            &["pub_deps_tool"]
        )]
    );
    assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
}

#[test]
fn a_new_pubspec_lock_joins_the_wired_one() {
    let dir = tempdir("lock_hubs");
    let wired = "pub = use_extension(\"@rules_dx//dart:extensions.bzl\", \"pub\")\npub.from_lock(\n    name = \"pub_deps\",\n    lock = \"//:pubspec.lock\",\n)\nuse_repo(pub, \"pub_deps\")\n";
    write(dir.path(), MODULE_FILE, &format!("{MODULE}{wired}")).unwrap();
    for folder in ["", "example/"] {
        write(dir.path(), &format!("{folder}pubspec.yaml"), "name: app\n").unwrap();
        write(dir.path(), &format!("{folder}pubspec.lock"), "").unwrap();
    }
    let hubs = plan_lock_hubs(&SourceTree::changing(dir.path())).expect("plan");
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "pub",
            vec![
                from_lock("pub_deps", "//:pubspec.lock", &[]),
                from_lock("pub_deps_example", "//example:pubspec.lock", &[]),
            ],
            &["pub_deps", "pub_deps_example"]
        )]
    );
}

#[test]
fn a_pubspec_lock_that_cannot_be_read_is_named_and_the_others_are_wired() {
    let hubs = plan(&[
        ("pubspec.yaml", "name: app\n"),
        ("pubspec.lock", "packages: 3\n"),
        ("example/pubspec.yaml", "name: example\n"),
        ("example/pubspec.lock", "packages: {}\n"),
    ]);
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "pub",
            vec![from_lock("pub_deps_example", "//example:pubspec.lock", &[])],
            &["pub_deps_example"]
        )]
    );
    let [note] = hubs.unread.as_slice() else {
        panic!("{:?}", hubs.unread);
    };
    assert!(
        note.starts_with("pubspec.lock: ") && note.ends_with("; not wired"),
        "{note}"
    );
}

#[test]
fn a_computed_pub_lock_leaves_every_pubspec_lock_alone() {
    let dir = tempdir("lock_hubs");
    let computed = "pub = use_extension(\"@rules_dx//dart:extensions.bzl\", \"pub\")\npub.from_lock(\n    name = \"pub_deps\",\n    lock = LOCK,\n)\nuse_repo(pub, \"pub_deps\")\n";
    write(dir.path(), MODULE_FILE, &format!("{MODULE}{computed}")).unwrap();
    write(dir.path(), "pubspec.yaml", "name: app\n").unwrap();
    write(dir.path(), "pubspec.lock", "").unwrap();
    let hubs = plan_lock_hubs(&SourceTree::changing(dir.path())).expect("plan");
    assert_eq!(hubs.edit, None);
    assert_eq!(
        hubs.notes,
        ["a pub.from_lock has computed arguments; pubspec.lock not wired"]
    );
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
        plan_lock_hubs(&SourceTree::changing(dir.path()))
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
fn maven_repositories_are_wired_before_the_lock_exists_and_named_after() {
    let repositories = ["https://repo.example/maven2/".to_owned()];
    let dir = tempdir("dx-lock-hubs-");
    write(dir.path(), MODULE_FILE, MODULE).expect("module");
    write(
        dir.path(),
        manifest_of("maven").expect("hub"),
        "[libraries]\n",
    )
    .expect("manifest");
    let tree = SourceTree::changing(dir.path());
    let first = plan_maven_repositories(&tree, &repositories).expect("plan");
    assert_eq!(
        planned(&first)
            .into_iter()
            .flat_map(|block| block.tags)
            .find(|tag| tag.name == "install"),
        Some(tag(
            "install",
            vec![
                ("name", string("maven")),
                ("lock_file", string(expand("//:<maven:lock>"))),
                ("repositories", Arg::List(repositories.to_vec())),
            ]
        ))
    );
    assert_eq!(first.notes, Vec::<String>::new());
    assert_eq!(first.unwritten_locks, [lock_of("maven").expect("hub")]);

    write(dir.path(), MODULE_FILE, &first.edit.expect("edit").new).expect("module");
    let again = plan_maven_repositories(&tree, &repositories).expect("plan");
    assert_eq!((again.edit, again.notes), (None, Vec::new()));
    assert_eq!(again.unwritten_locks, Vec::<String>::new());
    let more = ["https://other.example/".to_owned()];
    let wired = plan_maven_repositories(&tree, &more).expect("plan");
    assert_eq!(wired.edit, None);
    assert!(
        wired.notes.join("\n").contains(&more[0]),
        "{:?}",
        wired.notes
    );
}

#[test]
fn a_hosted_package_that_a_folder_builds_is_served_by_that_folder() {
    let lock = |names: &[&str]| {
        let mut text = "packages:\n".to_owned();
        for name in names {
            write!(
                text,
                "  {name}:\n    dependency: \"direct main\"\n    description:\n      name: {name}\n      url: \"https://pub.dev\"\n    source: hosted\n    version: \"1.0.0\"\n"
            )
            .expect("text");
        }
        text
    };
    let server = lock(&["other", "router", "twice"]);
    let router = lock(&["other", "server"]);
    let hubs = plan(&[
        ("server/pubspec.yaml", "name: 'server' # the core\n"),
        ("server/pubspec.lock", server.as_str()),
        ("router/pubspec.yaml", "name: router\n"),
        ("router/pubspec.lock", router.as_str()),
        ("a/pubspec.yaml", "name: twice\n"),
        ("a/pubspec.lock", "packages: {}\n"),
        ("b/pubspec.yaml", "name: twice\n"),
        ("b/pubspec.lock", "packages: {}\n"),
    ]);
    let resolved: Vec<_> = planned(&hubs)
        .into_iter()
        .flat_map(|block| block.tags)
        .filter(|tag| tag.args.iter().any(|arg| arg.0 == "resolve"))
        .collect();
    assert_eq!(
        resolved,
        [
            from_lock(
                "pub_deps_router",
                "//router:pubspec.lock",
                &[("server", "//server:server")]
            ),
            from_lock(
                "pub_deps_server",
                "//server:pubspec.lock",
                &[("router", "//router:router")]
            ),
        ]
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
