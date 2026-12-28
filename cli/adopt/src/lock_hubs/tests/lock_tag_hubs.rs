use super::{MODULE, block, expand, hub_block, new_text, plan, planned};
#[cfg(unix)]
use crate::AdoptError;
use crate::lock_hubs::lookup::hub_of;
use crate::lock_hubs::planner::lock_tag_ecosystems;
use crate::lock_hubs::tags::{string, tag};
use crate::lock_hubs::{LockHubs, MODULE_FILE, lock_of, manifest_of, plan_lock_hubs};
use dx_test_scratch::{tempdir, write};

#[test]
fn a_hand_written_npm_stanza_is_left_alone_and_gains_the_pnpm_tool_once() {
    let lock = format!("//:{}", lock_of("npm").expect("hub"));
    let module = format!(
        "{MODULE}\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(\n    name = \"web\",\n    pnpm_lock = \"{lock}\",\n)\nuse_repo(npm, \"web\")\n",
    );
    let dir = tempdir("lock_hubs_manual");
    write(dir.path(), MODULE_FILE, &module).unwrap();
    write(dir.path(), expand("<npm:lock>"), "").unwrap();
    write(
        dir.path(),
        expand("<npm:manifest>"),
        "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
    )
    .unwrap();
    let first = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan");
    let web = tag(
        "npm_translate_lock",
        vec![("name", string("web")), ("pnpm_lock", string(&lock))],
    );
    assert_eq!(
        planned(&first),
        [
            block(
                "npm",
                "@aspect_rules_js//npm:extensions.bzl",
                "npm",
                vec![web],
                &["web"]
            ),
            hub_block("pnpm", vec![], &["pnpm"]),
        ]
    );
    write(dir.path(), MODULE_FILE, new_text(&first)).unwrap();
    assert_eq!(
        plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("again"),
        LockHubs::default()
    );
}

#[test]
fn a_lock_tag_lock_without_its_manifest_is_ignored() {
    let hubs = plan(&[(lock_of("hex").expect("hub"), "")]);
    assert_eq!(hubs.edit, None);
}

#[test]
fn a_lock_without_its_manifest_is_ignored() {
    assert_eq!(
        plan(&[(expand("<cargo:lock>"), ""), (expand("<uv:lock>"), "")]),
        LockHubs::default()
    );
}

#[test]
fn a_second_run_plans_nothing() {
    let dir = tempdir("lock_hubs_twice");
    write(dir.path(), MODULE_FILE, MODULE).unwrap();
    write(dir.path(), expand("<cargo:lock>"), "").unwrap();
    write(dir.path(), expand("<cargo:manifest>"), "").unwrap();
    write(dir.path(), expand("<uv:lock>"), "").unwrap();
    write(dir.path(), expand("<uv:manifest>"), "").unwrap();
    write(dir.path(), expand("<npm:lock>"), "").unwrap();
    write(
        dir.path(),
        expand("<npm:manifest>"),
        "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
    )
    .unwrap();
    let first = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan");
    write(dir.path(), MODULE_FILE, new_text(&first)).unwrap();
    assert_eq!(
        plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan"),
        LockHubs::default()
    );
}

#[test]
fn a_stanza_for_a_gone_lock_is_reported_and_kept() {
    let module = format!(
        "{MODULE}\nuv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(\n    hub_name = \"pypi\",\n    lock = \"//svc:{}\",\n    pyproject = \"//svc:{}\",\n)\n",
        lock_of("uv").expect("hub"),
        manifest_of("uv").expect("hub")
    );
    let dir = tempdir("lock_hubs_gone");
    write(dir.path(), MODULE_FILE, &module).unwrap();
    let hubs = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan");
    assert_eq!(hubs.edit, None);
    assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
    assert!(
        hubs.notes[0].contains(expand("svc/<uv:lock>")),
        "{:?}",
        hubs.notes
    );
}

#[test]
fn a_wired_lock_tag_ecosystem_is_left_alone() {
    let dir = tempdir("lock_hubs");
    let module = format!(
        "{MODULE}hex = use_extension(\"@rules_dx//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"deps\", lock = \"//:{}\")\nuse_repo(hex, \"deps\")\n",
        lock_of("hex").expect("hub")
    );
    write(dir.path(), MODULE_FILE, &module).unwrap();
    write(dir.path(), lock_of("hex").expect("hub"), "").unwrap();
    write(dir.path(), manifest_of("hex").expect("hub"), "").unwrap();
    assert_eq!(
        plan_lock_hubs(&crate::SourceTree::changing(dir.path()))
            .expect("plan")
            .edit,
        None
    );
}

#[test]
fn fixture_and_testdata_locks_are_ignored() {
    let hubs = plan(&[
        (expand("a/testdata/<uv:lock>"), ""),
        (expand("a/testdata/<uv:manifest>"), ""),
        (expand("fixtures/x/<npm:lock>"), ""),
        (
            expand("fixtures/x/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert_eq!(hubs, LockHubs::default());
}

#[test]
fn lock_tag_ecosystems_get_a_hub_each() {
    for ecosystem in lock_tag_ecosystems() {
        let eco = hub_of(ecosystem).expect("hub");
        let lock = eco.lock.as_deref().expect("lock").replace('*', "app");
        let manifest = eco.manifest.replace('*', "app");
        let hubs = plan(&[(lock.as_str(), ""), (manifest.as_str(), "")]);
        assert_eq!(
            planned(&hubs),
            [hub_block(
                ecosystem,
                vec![tag(
                    eco.tag.as_deref().expect("tag"),
                    vec![
                        ("name", string(&eco.hub)),
                        (eco.lock_attr(), string(&format!("//:{lock}"))),
                    ]
                )],
                &[eco.hub.as_str()]
            )],
            "{ecosystem}"
        );
    }
}

#[test]
fn every_hub_with_a_resolver_is_wired_after_its_first_lock() {
    for eco in dx_families::hubs()
        .iter()
        .filter(|hub| hub.resolver.is_some())
    {
        let lock = eco.lock.as_deref().expect("lock").replace('*', "app");
        let manifest = eco.manifest.replace('*', "app");
        let hubs = plan(&[(lock.as_str(), ""), (manifest.as_str(), "")]);
        assert!(hubs.edit.is_some(), "{}: {:?}", eco.ecosystem, hubs.notes);
    }
}

#[cfg(unix)]
#[test]
fn a_lock_tag_manifest_it_cannot_read_stops_the_plan() {
    let dir = tempdir("lock_hubs_loop");
    let manifest = manifest_of("composer").expect("hub");
    write(dir.path(), MODULE_FILE, MODULE).unwrap();
    write(dir.path(), lock_of("composer").expect("hub"), "").unwrap();
    let looped = dir.path().join(manifest);
    std::os::unix::fs::symlink(&looped, &looped).expect("symlink loop");
    let error = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect_err("unreadable");
    assert!(
        matches!(error, AdoptError::ReadFile { ref path, .. } if path == manifest),
        "{error}"
    );
}
