use super::{Block, MODULE, blocks, hub_block, plan, plan_for_init};
use crate::lock_hubs::tags::{string, tag};
use crate::lock_hubs::{LockHubs, MODULE_FILE, StaleSum};
use dx_module_bazel::{Arg, RepoImport};

const RC: (&str, &str) = (
    ".bazelrc",
    "common --experimental_isolated_extension_usages\n",
);
const APP: &str = "module example.com/app\n\nrequire github.com/a/b v1.0.0\n";
const SUMS: &str = "github.com/a/b v1.0.0 h1:x\nexample.com/lib v0.0.0 h1:x\n";

fn folder(binding: &str, manifest: &str, repos: &[(&str, &str)]) -> Block {
    let from_file = tag("from_file", vec![("go_mod", string(manifest))]);
    Block {
        binding: binding.to_owned(),
        isolated: true,
        repos: repos
            .iter()
            .map(|entry| RepoImport {
                alias: entry.0.to_owned(),
                repo: entry.1.to_owned(),
            })
            .collect(),
        ..hub_block("go", vec![from_file], &[])
    }
}

fn in_app<'text>(module: &'text str, app: &'text str) -> Vec<(&'text str, &'text str)> {
    vec![
        (MODULE_FILE, module),
        RC,
        ("app/go.mod", app),
        ("app/go.sum", SUMS),
        ("app/main.go", ""),
    ]
}

fn wired(hubs: &LockHubs) -> Vec<Block> {
    hubs.edit
        .as_ref()
        .map_or_else(Vec::new, |edit| blocks(&edit.new))
}

#[test]
fn each_folder_gets_its_own_use_beside_the_root() {
    let root = "module example.com/root\n\nrequire github.com/a/b v1.0.0\n";
    let svc = "module example.com/svc\n\nrequire (\n\tgithub.com/a/b v1.2.0\n\tgithub.com/c/d v1.0.0 // indirect\n\texample.com/t v1.0.0 // indirect\n)\n\ntool example.com/t/cmd\n";
    let mut files = in_app(MODULE, APP);
    files.extend([
        ("go.mod", root),
        ("go.sum", ""),
        ("deploy/my-svc/go.mod", svc),
        ("deploy/my-svc/go.sum", ""),
        ("deploy/my-svc/internal/x/x.go", ""),
        ("nocode/go.mod", APP),
        ("nocode/go.sum", ""),
    ]);
    let hubs = plan(&files);
    assert_eq!(hubs.notes, Vec::<String>::new());
    assert_eq!(
        wired(&hubs),
        [
            hub_block(
                "go",
                vec![tag("from_file", vec![("go_mod", string("//:go.mod"))])],
                &[]
            ),
            folder(
                "go_deps_app",
                "//app:go.mod",
                &[("com_github_a_b_app", "com_github_a_b")]
            ),
            folder(
                "go_deps_deploy_my_svc",
                "//deploy/my-svc:go.mod",
                &[
                    ("com_example_t_deploy_my_svc", "com_example_t"),
                    ("com_github_a_b_deploy_my_svc", "com_github_a_b"),
                ]
            ),
        ]
    );
    let text = hubs.edit.expect("edit").new;
    let again: Vec<(&str, &str)> = files
        .into_iter()
        .map(|file| {
            if file.0 == MODULE_FILE {
                (file.0, text.as_str())
            } else {
                file
            }
        })
        .collect();
    assert_eq!(plan(&again).edit, None);
}

#[test]
fn folders_whose_names_collide_get_a_number() {
    let mut files = in_app(MODULE, APP);
    files.extend([
        ("a-b/go.mod", APP),
        ("a-b/go.sum", ""),
        ("a-b/x.go", ""),
        ("a_b/go.mod", APP),
        ("a_b/go.sum", ""),
        ("a_b/x.go", ""),
    ]);
    let names: Vec<(String, String)> = wired(&plan(&files))
        .into_iter()
        .map(|block| (block.binding, block.repos[0].alias.clone()))
        .collect();
    assert_eq!(
        names,
        [
            ("go_deps_a_b", "com_github_a_b_a_b"),
            ("go_deps_a_b_2", "com_github_a_b_a_b_2"),
            ("go_deps_app", "com_github_a_b_app"),
        ]
        .map(|(binding, alias)| (binding.to_owned(), alias.to_owned()))
    );
}

#[test]
fn a_wired_folder_gets_the_imports_it_lacks() {
    let app = "module example.com/app\n\nrequire (\n\tgithub.com/a/b v1.0.0\n\tgithub.com/c/d v1.0.0\n\tgithub.com/e/f v1.0.0\n)\n";
    let own = format!(
        "{MODULE}mine = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\", isolate = True)\nmine.from_file(go_mod = \"//app:go.mod\")\nmine.module_override(path = \"github.com/e/f\", repo_name = \"ef\")\nuse_repo(mine, ab = \"com_github_a_b\")\n"
    );
    let [block] = wired(&plan(&in_app(&own, app)))
        .try_into()
        .expect("one use");
    assert_eq!(block.binding, "mine");
    assert_eq!(
        block
            .repos
            .iter()
            .map(|import| (import.alias.as_str(), import.repo.as_str()))
            .collect::<Vec<_>>(),
        [
            ("ab", "com_github_a_b"),
            ("com_github_c_d_app", "com_github_c_d"),
            ("ef_app", "ef"),
        ]
    );
}

#[test]
fn a_folder_in_a_shared_use_is_left_alone() {
    let shared = format!(
        "{MODULE}go_deps = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//app:go.mod\")\n"
    );
    let hubs = plan(&in_app(&shared, APP));
    assert_eq!((hubs.edit, hubs.notes), (None, Vec::new()));
}

#[test]
fn the_root_go_mod_does_not_join_an_isolated_use() {
    let own = format!(
        "{MODULE}go_deps = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\", isolate = True)\ngo_deps.from_file(go_mod = \"//app:go.mod\")\nuse_repo(go_deps, com_github_a_b_app = \"com_github_a_b\")\n"
    );
    let mut files = in_app(&own, APP);
    files.extend([("go.mod", APP), ("go.sum", "")]);
    let hubs = plan(&files);
    assert!(
        !wired(&hubs)
            .iter()
            .any(|block| block.isolated && block.tags.len() > 1),
        "{hubs:?}"
    );
}

#[test]
fn a_folder_that_cannot_be_wired_is_named() {
    let unset = (".bazelrc", "");
    for (extra, drop, want, unreadable) in [
        (
            Some(unset),
            None,
            "app/go.mod not wired: no .bazelrc line",
            false,
        ),
        (None, Some("app/go.sum"), "app/go.sum is missing", false),
        (
            Some(("app/go.mod", "module x\nrequire (\n")),
            None,
            "app/go.mod: ",
            true,
        ),
    ] {
        let mut files = in_app(MODULE, APP);
        files.retain(|file| Some(file.0) != drop && extra.is_none_or(|new| new.0 != file.0));
        files.extend(extra);
        let hubs = plan(&files);
        assert_eq!(hubs.edit, None, "{want}");
        let (named, other) = if unreadable {
            (hubs.unread, hubs.notes)
        } else {
            (hubs.notes, hubs.unread)
        };
        assert_eq!(other, Vec::<String>::new(), "{want}");
        let [note] = named.try_into().expect("one note");
        let note: String = note;
        assert!(note.contains(want), "{note}");
    }
}

#[test]
fn a_root_go_mod_without_go_sum_is_named_until_the_file_is_there() {
    let without = plan(&[("go.mod", APP)]);
    assert_eq!(without.edit, None);
    assert_eq!(
        without.notes,
        ["go.mod not wired: go.sum is missing. `dx generate --apply` writes it".to_owned()]
    );
    assert_eq!(without.unsummed, [""]);
    let with = plan(&[("go.mod", APP), ("go.sum", "")]);
    assert_eq!(with.unsummed, Vec::<String>::new());
    assert_eq!(with.notes, Vec::<String>::new());
    assert_eq!(wired(&with).len(), 1);
}

#[test]
fn a_go_work_that_leaves_the_folder_out_changes_nothing() {
    let mut files = in_app(MODULE, APP);
    files.push(("go.work", "go 1.24\n\nuse ./other\n"));
    assert_eq!(wired(&plan(&files)).len(), 1);
}

#[test]
fn a_go_work_that_module_bazel_names_is_not_noted() {
    let named = format!(
        "{MODULE}go_deps = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_work = \"//:go.work\")\n"
    );
    let mut files = in_app(&named, APP);
    files.push(("go.work", "go 1.24\n\nuse ./app\n"));
    let hubs = plan(&files);
    assert_eq!((hubs.edit, hubs.notes), (None, Vec::new()));
}

const LIB: &str = "module example.com/lib\n";
const USES_LIB: &str =
    "module example.com/app\n\nrequire (\n\texample.com/lib v0.0.0\n\tgithub.com/a/b v1.0.0\n)\n";

#[test]
fn a_go_work_is_wired_once_for_all_its_folders() {
    let svc = "module example.com/svc\n\nrequire github.com/a/b v1.2.0\n";
    let root_work = ("go.work", "go 1.24\n\nuse (\n\t./app\n\t./lib\n)\n");
    let mut files = in_app(MODULE, USES_LIB);
    files.extend([
        root_work,
        ("lib/go.mod", LIB),
        ("lib/lib.go", ""),
        ("tools/go.work", "go 1.24\n\nuse ./x\nuse ./y\n"),
        ("tools/x/go.mod", USES_LIB),
        ("tools/x/go.sum", SUMS),
        ("tools/x/x.go", ""),
        ("tools/y/go.mod", svc),
        ("tools/y/go.sum", ""),
    ]);
    let hubs = plan(&files);
    assert_eq!(hubs.notes, Vec::<String>::new());
    let work = |args| vec![tag("from_file", args)];
    assert_eq!(
        wired(&hubs),
        [
            hub_block("go", work(vec![("go_work", string("//:go.work"))]), &[]),
            Block {
                tags: work(vec![
                    ("go_work", string("//tools:go.work")),
                    ("fail_on_version_conflict", Arg::Bool(false)),
                ]),
                ..folder(
                    "go_deps_tools",
                    "",
                    &[
                        ("com_example_lib_tools", "com_example_lib"),
                        ("com_github_a_b_tools", "com_github_a_b"),
                    ]
                )
            },
        ]
    );
    let text = hubs.edit.expect("edit").new;
    files.retain(|file| file.0 != MODULE_FILE);
    files.push((MODULE_FILE, &text));
    assert_eq!(plan(&files), LockHubs::default());
}

#[test]
fn a_go_work_beside_another_shared_use_is_isolated() {
    let shared = format!(
        "{MODULE}go_deps = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//other:go.mod\")\n"
    );
    let mut files = in_app(&shared, APP);
    files.push(("go.work", "use ./app\n"));
    let blocks = wired(&plan(&files));
    assert!(
        blocks
            .iter()
            .any(|block| block.isolated && block.binding == "go_deps_2"),
        "{blocks:?}"
    );
}

#[test]
fn a_go_work_that_bazel_cannot_read_is_named_once() {
    let named = format!(
        "{MODULE}go_deps = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_mod = \"//lib:go.mod\")\n"
    );
    let both = "use ./app\nuse ./lib\n";
    for (module, work, lib, want) in [
        (MODULE, "use ./app\nuse ../up\n", LIB, "`use ../up`"),
        (MODULE, "use ./app\nuse /abs\n", LIB, "`use /abs`"),
        (
            MODULE,
            "use ./app\nuse ./gone\n",
            LIB,
            "gone/go.mod, which does not exist",
        ),
        (MODULE, both, "module x\nrequire (\n", "lib/go.mod: "),
        (MODULE, both, APP, "lib/go.sum is missing"),
        (
            MODULE,
            both,
            "module example.com/lib\n\nrequire example.com/app v0.0.0\n",
            "Create an empty lib/go.sum",
        ),
        (
            named.as_str(),
            both,
            LIB,
            "MODULE.bazel reads lib/go.mod on its own",
        ),
        (MODULE, "use a b\n", LIB, "go.work"),
    ] {
        let mut files = in_app(module, APP);
        files.extend([("go.work", work), ("lib/go.mod", lib)]);
        let hubs = plan(&files);
        assert_eq!(hubs.edit, None, "{want}");
        let [note] = hubs.notes.try_into().expect("one note");
        let note: String = note;
        assert!(note.contains(want), "{note}");
    }
}

#[test]
fn a_go_work_without_packages_needs_no_wiring() {
    let mut files = in_app(MODULE, "module example.com/app\n");
    files.push(("go.work", "use ./app\n"));
    assert_eq!(plan(&files), LockHubs::default());
}

#[test]
fn folders_that_replace_each_other_share_one_use() {
    let svc = "module example.com/svc\n\nrequire (\n\texample.com/lib v0.0.0\n\tgithub.com/a/b v1.2.0\n)\n\nreplace example.com/lib => ../lib\n";
    let lib = "module example.com/lib\n\nrequire github.com/a/b v1.0.0\n";
    let files = |module, root: Option<(&'static str, &'static str)>| {
        let mut files = vec![
            (MODULE_FILE, module),
            RC,
            ("lib/go.mod", lib),
            ("lib/go.sum", ""),
            ("lib/lib.go", ""),
            ("svc/go.mod", svc),
            ("svc/go.sum", ""),
            ("svc/main.go", ""),
        ];
        files.extend(root);
        files.extend(root.map(|_| ("go.sum", "")));
        files
    };
    let read = |label: &str| tag("from_file", vec![("go_mod", string(label))]);
    let own_use = |binding: &str, folder: &str| {
        format!(
            "{binding} = use_extension(\"@rules_dx//go:extensions.bzl\", \"go_deps\", isolate = True)\n{binding}.from_file(go_mod = \"//{folder}:go.mod\")\nuse_repo({binding}, com_github_a_b_{folder} = \"com_github_a_b\")\n"
        )
    };
    let both = |alias| Block {
        tags: vec![read("//lib:go.mod"), read("//svc:go.mod")],
        ..folder("go_deps_svc", "", &[(alias, "com_github_a_b")])
    };
    let found = plan(&files(MODULE, None));
    assert_eq!(found.notes, Vec::<String>::new());
    assert_eq!(wired(&found), [both("com_github_a_b_svc")]);

    let svc_only = format!("{MODULE}{}", own_use("go_deps_svc", "svc"));
    let mut late = both("com_github_a_b_svc");
    late.tags.reverse();
    assert_eq!(wired(&plan(&files(&svc_only, None))), [late]);

    let root = "module example.com/root\n\nrequire example.com/lib v0.0.0\n\nreplace example.com/lib => ./lib\n";
    assert_eq!(
        wired(&plan(&files(MODULE, Some(("go.mod", root))))),
        [hub_block(
            "go",
            vec![
                read("//:go.mod"),
                read("//lib:go.mod"),
                read("//svc:go.mod")
            ],
            &[]
        )]
    );

    let apart = format!(
        "{MODULE}{}{}",
        own_use("go_deps_lib", "lib"),
        own_use("go_deps_svc", "svc")
    );
    let [note] = plan(&files(&apart, None))
        .notes
        .try_into()
        .expect("one note");
    let note: String = note;
    assert!(
        note.contains("lib/go.mod and svc/go.mod") && note.contains("Remove one of the two uses"),
        "{note}"
    );
}

#[test]
fn init_wires_a_folder_when_it_adds_the_preset() {
    let app = [("app/go.mod", APP), ("app/go.sum", ""), ("app/main.go", "")];
    for (rc, blocked) in [
        (None, false),
        (Some("build --jobs=4\n"), false),
        (Some("# try-import %workspace%/.dx/bazelrc\n"), true),
    ] {
        let mut files = app.to_vec();
        files.extend(rc.map(|text| (".bazelrc", text)));
        let hubs = plan_for_init(&files);
        assert_eq!(hubs.edit.is_none(), blocked, "{rc:?}");
        assert_eq!(!hubs.notes.is_empty(), blocked, "{rc:?} {:?}", hubs.notes);
        assert!(!plan(&files).notes.is_empty(), "{rc:?}");
    }
}

#[test]
fn a_require_that_go_sum_has_no_line_for_is_named() {
    let module = "module example.com/app\n\nrequire (\n\texample.com/a v1.0.0\n\texample.com/b v1.1.0\n\texample.com/c v1.0.0\n\texample.com/d v1.0.0\n)\n\nreplace example.com/c => ./c\n\nreplace example.com/d => example.com/fork v1.2.0\n";
    let sum = "example.com/a v1.0.0 h1:x\nexample.com/b v1.1.0/go.mod h1:x\nexample.com/fork v1.2.0 h1:x\n";
    let current = plan(&[("go.mod", module), ("go.sum", sum)]);
    assert_eq!(current.stale_sums, []);
    let bumped = module.replace("example.com/b v1.1.0", "example.com/b v1.2.0");
    assert_eq!(
        plan(&[("go.mod", &bumped), ("go.sum", sum)]).stale_sums,
        [StaleSum {
            dir: String::new(),
            module: "example.com/b".to_owned(),
            version: "v1.2.0".to_owned(),
        }]
    );
}
