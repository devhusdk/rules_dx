use super::{MODULE, expand, new_text, plan};
use crate::lock_hubs::{LockHubs, MODULE_FILE, plan_lock_hubs};
use dx_module_bazel::ModuleFile;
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
    let text = new_text(&first);
    assert!(text.contains("dx_npm = use_extension("), "{text}");
    let _file = ModuleFile::parse(text).expect("re-parses");
    write(dir.path(), MODULE_FILE, text).unwrap();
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
    let text = new_text(&hubs);
    assert!(
        text.contains(expand("lock = \"//svc:<uv:lock>\"")),
        "{text}"
    );
    assert!(text.contains(expand("lock = \"//:<uv:lock>\"")), "{text}");
    assert_eq!(text.matches("declare_hub").count(), 1, "{text}");
    assert!(text.contains("name = \"npm_web_app\""), "{text}");
    assert!(
        text.contains(expand("pnpm_lock = \"//web/app:<npm:lock>\"")),
        "{text}"
    );
    assert!(
        text.contains("use_repo(npm, \"npm\", \"npm_web_app\")"),
        "{text}"
    );
    assert!(!text.contains("node_modules"), "{text}");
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
    let text = new_text(&hubs);
    assert_eq!(text.matches("name = \"npm_web_app\"").count(), 1, "{text}");
    assert!(
        text.contains(expand("pnpm_lock = \"//web/app:<npm:lock>\"")),
        "{text}"
    );
    assert!(text.contains("use_repo(npm, \"npm_web_app\")"), "{text}");
    let _file = ModuleFile::parse(text).expect("re-parses");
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
    let text = new_text(&hubs);
    assert!(
        !text.contains("bazel_dep(name = \"aspect_rules_js\""),
        "{text}"
    );
    assert!(
        text.contains(expand("npm.npm_translate_lock(\n    name = \"npm\",\n    pnpm_lock = \"//:<npm:lock>\",\n)\nuse_repo(npm, \"npm\")\n")),
        "{text}"
    );
}

#[test]
fn uv_lock_gets_a_pypi_hub() {
    let hubs = plan(&[(expand("<uv:lock>"), ""), (expand("<uv:manifest>"), "")]);
    let text = new_text(&hubs);
    assert!(!text.contains("bazel_dep(name = \"rules_py\""), "{text}");
    assert!(
        text.contains("uv.declare_hub(\n    hub_name = \"pypi\",\n)"),
        "{text}"
    );
    assert!(text.contains(expand("lock = \"//:<uv:lock>\"")), "{text}");
    assert!(
        text.contains(expand("pyproject = \"//:<uv:manifest>\"")),
        "{text}"
    );
    assert!(text.ends_with("use_repo(uv, \"pypi\")\n"), "{text}");
}
