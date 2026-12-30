use super::{MODULE, block, expand, hub_block, new_text, plan, planned};
use crate::lock_hubs::tags::{string, tag};
use crate::lock_hubs::{LockHubs, MODULE_FILE, plan_lock_hubs, wires_npm_folder};
use dx_test_scratch::{tempdir, write};

#[test]
fn a_nested_lock_beside_an_aspect_npm_binding_gets_its_own_binding() {
    let module = format!(
        "{MODULE}\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\n"
    );
    let dir = tempdir("lock_hubs_aspect_npm");
    write(dir.path(), MODULE_FILE, &module).unwrap();
    write(dir.path(), expand("web/<npm:lock>"), "").unwrap();
    write(
        dir.path(),
        expand("web/<npm:manifest>"),
        "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
    )
    .unwrap();
    let first = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan");
    let web = tag(
        "npm_translate_lock",
        vec![
            ("name", string("npm_web")),
            ("pnpm_lock", string(expand("//web:<npm:lock>"))),
        ],
    );
    assert_eq!(
        planned(&first),
        [
            block(
                "npm",
                "@aspect_rules_js//npm:extensions.bzl",
                "npm",
                vec![],
                &[]
            ),
            block(
                "dx_npm",
                &hub_block("npm", vec![], &[]).extension,
                "npm",
                vec![web],
                &["npm_web"]
            ),
            hub_block("pnpm", vec![], &["pnpm"]),
        ]
    );
    write(dir.path(), MODULE_FILE, &first.edit.expect("an edit").new).unwrap();
    assert_eq!(
        plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan"),
        LockHubs::default()
    );
}

#[test]
fn each_deno_project_with_a_lock_gets_one_hub_once() {
    let dir = tempdir("lock_hubs_deno");
    write(dir.path(), MODULE_FILE, MODULE).unwrap();
    write(dir.path(), "deno.json", "{}").unwrap();
    write(dir.path(), "deno.lock", "{}").unwrap();
    write(dir.path(), "tools/check/deno.jsonc", "{}").unwrap();
    write(dir.path(), "tools/check/deno.lock", "{}").unwrap();
    write(dir.path(), "web/deno.json", "{}").unwrap();
    write(dir.path(), "web/deno.lock", "{}").unwrap();
    write(dir.path(), "web/package.json", "{}").unwrap();
    write(dir.path(), "stray/deno.lock", "{}").unwrap();
    let first = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan");
    let lock = |name: &str, label: &str| {
        tag(
            "lock",
            vec![("name", string(name)), ("lock", string(label))],
        )
    };
    assert_eq!(
        planned(&first),
        [block(
            "deno",
            &hub_block("npm", vec![], &[]).extension,
            "deno",
            vec![
                lock("deno", "//:deno.lock"),
                lock("deno_tools_check", "//tools/check:deno.lock"),
            ],
            &["deno", "deno_tools_check"]
        )]
    );
    write(dir.path(), MODULE_FILE, &first.edit.expect("an edit").new).unwrap();
    assert_eq!(
        plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan"),
        LockHubs::default()
    );
}

#[test]
fn a_nested_module_keeps_its_own_locks() {
    let hubs = plan(&[
        ("sub/MODULE.bazel", ""),
        (
            expand("sub/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
        (expand("sub/<npm:lock>"), ""),
        (expand("sub/<cargo:manifest>"), ""),
        (expand("sub/<cargo:lock>"), ""),
    ]);
    assert!(hubs.edit.is_none());
    assert!(hubs.notes.is_empty(), "{:?}", hubs.notes);
}

#[test]
fn a_pnpm_lock_without_a_dependency_gets_no_hub() {
    let hubs = plan(&[(expand("<npm:lock>"), ""), (expand("<npm:manifest>"), "{}")]);
    assert_eq!(hubs, LockHubs::default());
}

#[test]
fn a_pnpm_lock_in_an_older_format_is_named_instead_of_wired() {
    let hubs = plan(&[
        (expand("<npm:lock>"), "lockfileVersion: '6.0'\n"),
        (
            expand("<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert!(hubs.edit.is_none());
    let [note] = hubs.unread.as_slice() else {
        panic!("{:?}", hubs.unread)
    };
    assert!(note.contains("install --lockfile-only"), "{note}");
}

#[test]
fn an_aliased_pypi_hub_is_left_alone() {
    let module = format!(
        "{MODULE}\nuv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuse_repo(uv, pypi = \"dx_pypi\")\n"
    );
    let dir = tempdir("lock_hubs_alias");
    write(dir.path(), MODULE_FILE, &module).unwrap();
    write(dir.path(), expand("<uv:lock>"), "").unwrap();
    write(dir.path(), expand("<uv:manifest>"), "").unwrap();
    assert_eq!(
        plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan"),
        LockHubs::default()
    );
}

#[test]
fn nested_uv_and_pnpm_locks_get_their_own_projects() {
    let hubs = plan(&[
        (expand("<uv:lock>"), ""),
        (expand("<uv:manifest>"), ""),
        (expand("svc/<uv:lock>"), ""),
        (expand("svc/<uv:manifest>"), ""),
        (expand("examples/app/<npm:lock>"), ""),
        (
            expand("examples/app/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
        (expand("<npm:lock>"), ""),
        (
            expand("<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
        (expand("node_modules/x/<npm:lock>"), ""),
        (
            expand("node_modules/x/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert_eq!(
        planned(&hubs),
        [
            hub_block(
                "uv",
                vec![
                    tag("declare_hub", vec![("hub_name", string("pypi"))]),
                    uv_project("pypi", "//"),
                    tag("declare_hub", vec![("hub_name", string("pypi_svc"))]),
                    uv_project("pypi_svc", "//svc"),
                ],
                &["pypi", "pypi_svc"]
            ),
            hub_block(
                "npm",
                vec![
                    npm_lock("npm", "//"),
                    npm_lock("npm_examples_app", "//examples/app")
                ],
                &["npm", "npm_examples_app"]
            ),
            hub_block("pnpm", vec![], &["pnpm"]),
        ]
    );
}

#[test]
fn an_npmrc_beside_a_pnpm_lock_is_declared_without_its_content() {
    let manifest = "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}";
    let secret = "not-a-real-token";
    let npmrc = format!("//registry.example/:_authToken={secret}\n");
    let hubs = plan(&[
        (expand("<npm:lock>"), ""),
        (expand("<npm:manifest>"), manifest),
        (".npmrc", npmrc.as_str()),
        (expand("docs/<npm:lock>"), ""),
        (expand("docs/<npm:manifest>"), manifest),
        (expand("web/app/<npm:lock>"), ""),
        (expand("web/app/<npm:manifest>"), manifest),
        ("web/app/.npmrc", npmrc.as_str()),
    ]);
    let with_npmrc = |name: &str, package: &str| {
        tag(
            "npm_translate_lock",
            vec![
                ("name", string(name)),
                (
                    "pnpm_lock",
                    string(&format!("{package}:{}", expand("<npm:lock>"))),
                ),
                ("npmrc", string(&format!("{package}:.npmrc"))),
            ],
        )
    };
    assert_eq!(
        planned(&hubs),
        [
            hub_block(
                "npm",
                vec![
                    with_npmrc("npm", "//"),
                    npm_lock("npm_docs", "//docs"),
                    with_npmrc("npm_web_app", "//web/app"),
                ],
                &["npm", "npm_docs", "npm_web_app"]
            ),
            hub_block("pnpm", vec![], &["pnpm"]),
        ]
    );
    assert!(!format!("{hubs:?}").contains(secret));
}

#[test]
fn only_a_git_ignored_npmrc_gets_a_note() {
    let manifest = "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}";
    let secret = "not-a-real-token";
    let npmrc = format!("//registry.example/:_authToken={secret}\n");
    let dir = tempdir("lock_hubs_npmrc_ignored");
    let root = dir.path();
    dx_test_git::init_main(root, root);
    write(root, MODULE_FILE, MODULE).unwrap();
    for folder in ["", "kept/", "web/"] {
        write(root, &format!("{folder}.npmrc"), &npmrc).unwrap();
        write(root, &format!("{folder}{}", expand("<npm:lock>")), "").unwrap();
        let rel = format!("{folder}{}", expand("<npm:manifest>"));
        write(root, &rel, manifest).unwrap();
    }
    let _added = dx_test_git::git_ok(root, root, &["add", "kept/.npmrc"]);
    write(root, ".gitignore", "web/.npmrc\nkept/.npmrc\n").unwrap();
    let hubs = plan_lock_hubs(&crate::SourceTree::changing(root)).expect("plan");
    assert_eq!(
        hubs.notes,
        [format!(
            "web/.npmrc is git-ignored, but {MODULE_FILE} has to name it; npm_web fails in a clone or CI without that file. Commit it without tokens, or create it there before Bazel runs"
        )]
    );
    assert!(hubs.edit.is_some());
    assert!(!format!("{hubs:?}").contains(secret));
}

fn npm_lock(name: &str, package: &str) -> dx_module_bazel::NewTag {
    tag(
        "npm_translate_lock",
        vec![
            ("name", string(name)),
            (
                "pnpm_lock",
                string(&format!("{package}:{}", expand("<npm:lock>"))),
            ),
        ],
    )
}

fn uv_project(hub: &str, package: &str) -> dx_module_bazel::NewTag {
    tag(
        "project",
        vec![
            ("hub_name", string(hub)),
            (
                "pyproject",
                string(&format!("{package}:{}", expand("<uv:manifest>"))),
            ),
            (
                "lock",
                string(&format!("{package}:{}", expand("<uv:lock>"))),
            ),
        ],
    )
}

#[test]
fn every_npm_folder_gets_a_valid_hub_name_of_its_own() {
    let manifest = "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}";
    let lock = expand("<npm:lock>");
    let module = format!(
        "{MODULE}\ntools = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\ntools.npm_translate_lock(name = \"npm\", pnpm_lock = \"//tools:{lock}\")\ntools.npm_translate_lock(name = \"npm_web\", pnpm_lock = \"//docs:{lock}\")\n"
    );
    let dir = tempdir("lock_hubs_npm_names");
    write(dir.path(), MODULE_FILE, &module).unwrap();
    for folder in [
        "",
        "docs/",
        "tools/",
        "packages/@acme/web/",
        "web/",
        "web/app/",
        "web_app/",
    ] {
        write(dir.path(), &format!("{folder}{lock}"), "").unwrap();
        write(
            dir.path(),
            &format!("{folder}{}", expand("<npm:manifest>")),
            manifest,
        )
        .unwrap();
    }
    let hubs = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan");
    assert_eq!(hubs.notes, Vec::<String>::new());
    let text = new_text(&hubs).to_owned();
    let file = dx_module_bazel::ModuleFile::parse(&text).expect("module");
    let locks: Vec<(&str, Option<&str>)> = file
        .npm_translate_locks()
        .expect("locks")
        .iter()
        .map(|hub| (hub.name, hub.pnpm_lock))
        .collect();
    let label = |package: &str| format!("//{package}:{lock}");
    assert_eq!(
        locks,
        [
            ("npm", Some(label("tools").as_str())),
            ("npm_web", Some(label("docs").as_str())),
            ("npm_2", Some(label("").as_str())),
            (
                "npm_packages__acme_web",
                Some(label("packages/@acme/web").as_str())
            ),
            ("npm_web_2", Some(label("web").as_str())),
            ("npm_web_app", Some(label("web/app").as_str())),
            ("npm_web_app_2", Some(label("web_app").as_str())),
        ]
    );
    write(dir.path(), MODULE_FILE, &text).unwrap();
    assert_eq!(
        plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan"),
        LockHubs::default()
    );
}

#[test]
fn an_npm_folder_is_wired_only_when_generate_takes_it() {
    let dir = tempdir("lock_hubs_npm_folder");
    write(dir.path(), MODULE_FILE, MODULE).unwrap();
    write(dir.path(), "BUILD.bazel", "# gazelle:exclude left_out\n").unwrap();
    let manifest = "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}";
    for (folder, text) in [
        ("web", manifest),
        ("left_out", manifest),
        ("fixtures/web", manifest),
        ("bare", "{}"),
    ] {
        write(
            dir.path(),
            &format!("{folder}/{}", expand("<npm:manifest>")),
            text,
        )
        .unwrap();
    }
    let tree = crate::SourceTree::changing(dir.path());
    let wired = |folder: &str| wires_npm_folder(&tree, folder).expect("plan");
    assert!(wired("web"));
    for folder in ["", "bare", "fixtures/web", "left_out"] {
        assert!(!wired(folder), "{folder}");
    }
}

#[test]
fn pnpm_lock_gets_an_npm_hub_and_the_pnpm_tool() {
    let hubs = plan(&[
        (expand("<npm:lock>"), ""),
        (
            expand("<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert_eq!(
        planned(&hubs),
        [
            hub_block("npm", vec![npm_lock("npm", "//")], &["npm"]),
            hub_block("pnpm", vec![], &["pnpm"]),
        ]
    );
}

#[test]
fn uv_lock_gets_a_pypi_hub() {
    let hubs = plan(&[(expand("<uv:lock>"), ""), (expand("<uv:manifest>"), "")]);
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "uv",
            vec![
                tag("declare_hub", vec![("hub_name", string("pypi"))]),
                uv_project("pypi", "//"),
            ],
            &["pypi"]
        )]
    );
}

#[test]
fn a_package_json_it_cannot_parse_is_noted_and_not_wired() {
    let hubs = plan(&[
        (expand("web/<npm:lock>"), ""),
        (
            expand("web/<npm:manifest>"),
            "<<<<<<< ours\n{\"dependencies\": {\"left-pad\": \"1.3.0\"}}\n",
        ),
    ]);
    assert_eq!(hubs.edit, None);
    let [note] = hubs.unread.as_slice() else {
        panic!("one failure: {:?}", hubs.unread);
    };
    assert!(note.contains(expand("web/<npm:manifest>")), "{note}");
    assert!(note.ends_with(expand("web/<npm:lock> not wired")), "{note}");
}

#[test]
fn a_computed_lock_tag_is_noted_and_its_hub_is_left_alone() {
    for (binding, extension, tag_line, lock, manifest) in [
        (
            "npm",
            "@aspect_rules_js//npm:extensions.bzl",
            "npm.npm_translate_lock(name = \"npm\", pnpm_lock = LOCK)",
            "web/<npm:lock>",
            "web/<npm:manifest>",
        ),
        (
            "uv",
            "@rules_py//uv:extensions.bzl",
            "uv.project(hub_name = \"pypi\", lock = LOCK, pyproject = \"//:pyproject.toml\")",
            "<uv:lock>",
            "<uv:manifest>",
        ),
        (
            "crate",
            "@rules_rs//rs:extensions.bzl",
            "crate.from_cargo(name = \"crates\", cargo_lock = LOCK, cargo_toml = \"//:Cargo.toml\")",
            "<cargo:lock>",
            "<cargo:manifest>",
        ),
    ] {
        let module = format!(
            "{MODULE}\nLOCK = \"//:lock\"\n{binding} = use_extension(\"{extension}\", \"{binding}\")\n{tag_line}\n"
        );
        let hubs = plan(&[
            (MODULE_FILE, &module),
            (expand(lock), ""),
            (expand(manifest), "{}"),
        ]);
        assert_eq!(hubs.edit, None, "{binding}");
        for want in ["computed arguments", "cannot check that its lock exists"] {
            assert!(
                hubs.notes.iter().any(|note| note.contains(want)),
                "{binding} {want}: {:?}",
                hubs.notes
            );
        }
    }
}

#[test]
fn a_uv_lock_in_a_folder_gets_its_hub_after_the_root_is_wired() {
    let dir = tempdir("lock_hubs_uv_later");
    let tree = crate::SourceTree::changing(dir.path());
    let mut module = MODULE.to_owned();
    for folder in ["", "svc/", "tools/"] {
        write(dir.path(), MODULE_FILE, &module).unwrap();
        for name in ["<uv:lock>", "<uv:manifest>"] {
            write(dir.path(), &format!("{folder}{}", expand(name)), "").unwrap();
        }
        module = plan_lock_hubs(&tree)
            .expect("plan")
            .edit
            .expect("an edit")
            .new;
    }
    write(dir.path(), MODULE_FILE, &module).unwrap();
    assert_eq!(plan_lock_hubs(&tree).expect("plan"), LockHubs::default());
    let file = dx_module_bazel::ModuleFile::parse(&module).expect("parses");
    let hubs: Vec<(&str, &str)> = file
        .uv_projects()
        .expect("projects")
        .iter()
        .map(|project| (project.hub_name, project.lock))
        .collect();
    assert_eq!(
        hubs,
        [
            ("pypi", expand("//:<uv:lock>")),
            ("pypi_svc", expand("//svc:<uv:lock>")),
            ("pypi_tools", expand("//tools:<uv:lock>")),
        ]
    );
}

#[test]
fn a_pnpm_workspace_whose_members_declare_the_dependencies_gets_a_hub() {
    let lock = "lockfileVersion: '9.0'\nimporters:\n  .: {}\n  web:\n    dependencies:\n      left-pad:\n        specifier: 1.3.0\n        version: 1.3.0\n";
    let hubs = plan(&[
        (expand("<npm:manifest>"), "{\"private\": true}"),
        (expand("<npm:lock>"), lock),
    ]);
    assert!(
        planned(&hubs)
            .iter()
            .any(|found| format!("{found:?}").contains("npm_translate_lock")),
        "{hubs:?}"
    );
}

#[test]
fn a_pnpm_lock_that_lists_no_package_gets_the_hub_its_build_file_loads() {
    let hubs = plan(&[
        (expand("<npm:manifest>"), "{\"private\": true}"),
        (
            expand("<npm:lock>"),
            "lockfileVersion: '9.0'\nimporters:\n  .: {}\n",
        ),
    ]);
    assert!(
        planned(&hubs)
            .iter()
            .any(|found| format!("{found:?}").contains("npm_translate_lock")),
        "{hubs:?}"
    );
}

#[test]
fn a_git_ignored_uv_lock_below_the_root_still_gets_a_hub() {
    let dir = tempdir("lock_hubs_ignored_uv");
    write(dir.path(), MODULE_FILE, MODULE).unwrap();
    write(dir.path(), ".gitignore", "uv.lock\n").unwrap();
    write(
        dir.path(),
        expand("py/<uv:manifest>"),
        "[project]\nname = \"py\"\n",
    )
    .unwrap();
    write(dir.path(), expand("py/<uv:lock>"), "").unwrap();
    dx_test_git::init_main(dir.path(), dir.path());
    let hubs = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan");
    assert!(
        hubs.edit
            .expect("an edit")
            .new
            .contains(expand("//py:<uv:lock>")),
    );
    assert!(
        hubs.notes.iter().any(|note| note.contains("git-ignored")),
        "{:?}",
        hubs.notes
    );
}
