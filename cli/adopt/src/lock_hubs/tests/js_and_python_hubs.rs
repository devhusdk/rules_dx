use super::{MODULE, block, expand, hub_block, plan, planned};
use crate::lock_hubs::tags::{string, tag};
use crate::lock_hubs::{LockHubs, MODULE_FILE, plan_lock_hubs};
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
        ]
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
        (expand("web/app/<npm:lock>"), ""),
        (
            expand("web/app/<npm:manifest>"),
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
                    uv_project("//"),
                    uv_project("//svc"),
                ],
                &["pypi"]
            ),
            hub_block(
                "npm",
                vec![npm_lock("npm", "//"), npm_lock("npm_web_app", "//web/app")],
                &["npm", "npm_web_app"]
            ),
        ]
    );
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

fn uv_project(package: &str) -> dx_module_bazel::NewTag {
    tag(
        "project",
        vec![
            ("hub_name", string("pypi")),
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
fn npm_folders_that_share_a_hub_name_plan_one_hub_and_note_the_other() {
    let manifest = "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}";
    let hubs = plan(&[
        (expand("web/app/<npm:lock>"), ""),
        (expand("web/app/<npm:manifest>"), manifest),
        (expand("web_app/<npm:lock>"), ""),
        (expand("web_app/<npm:manifest>"), manifest),
    ]);
    assert_eq!(
        planned(&hubs),
        [hub_block(
            "npm",
            vec![npm_lock("npm_web_app", "//web/app")],
            &["npm_web_app"]
        )]
    );
    assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
    assert!(
        hubs.notes[0].contains("\"npm_web_app\"") && hubs.notes[0].contains("web_app"),
        "{:?}",
        hubs.notes
    );
}

#[test]
fn pnpm_lock_gets_an_npm_hub() {
    let hubs = plan(&[
        (expand("<npm:lock>"), ""),
        (
            expand("<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert_eq!(
        planned(&hubs),
        [hub_block("npm", vec![npm_lock("npm", "//")], &["npm"])]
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
                uv_project("//"),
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
    let [note] = hubs.notes.as_slice() else {
        panic!("one note: {:?}", hubs.notes);
    };
    assert!(note.contains(expand("web/<npm:manifest>")), "{note}");
    assert!(note.ends_with(expand("web/<npm:lock> not wired")), "{note}");
}
