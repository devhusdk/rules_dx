use super::{Block, MODULE, blocks, hub_block, plan};
use crate::lock_hubs::tags::{string, tag};
use crate::lock_hubs::{LockHubs, MODULE_FILE};
use dx_module_bazel::RepoImport;

const RC: (&str, &str) = (
    ".bazelrc",
    "common --experimental_isolated_extension_usages\n",
);
const APP: &str = "module example.com/app\n\nrequire github.com/a/b v1.0.0\n";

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
        ("app/go.sum", ""),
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
    let work = "go 1.24\n\nuse ./app\n";
    for (extra, drop, want) in [
        (Some(unset), None, "app/go.mod not wired: no .bazelrc line"),
        (None, Some("app/go.sum"), "app/go.sum is missing"),
        (
            Some(("app/go.mod", "module x\nrequire (\n")),
            None,
            "app/go.mod: ",
        ),
        (Some(("go.work", work)), None, "go.work uses it"),
        (Some(("go.work", "use a b\n")), None, "go.work"),
    ] {
        let mut files = in_app(MODULE, APP);
        files.retain(|file| Some(file.0) != drop && extra.is_none_or(|new| new.0 != file.0));
        files.extend(extra);
        let hubs = plan(&files);
        assert_eq!(hubs.edit, None, "{want}");
        let [note] = hubs.notes.try_into().expect("one note");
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
        [
            "go.mod not wired: go.sum is missing. Run `go mod tidy`, then `dx generate --apply`"
                .to_owned()
        ]
    );
    let with = plan(&[("go.mod", APP), ("go.sum", "")]);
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
