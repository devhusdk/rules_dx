use super::{expand, unlocked};

#[test]
fn a_maven_manifest_without_its_lock_is_unlocked() {
    assert_eq!(
        unlocked(&[(expand("<maven:manifest>"), "")]),
        [expand("<maven:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<maven:manifest>"), ""),
            (expand("<maven:lock>"), "")
        ]),
        Vec::<&str>::new()
    );
}

#[test]
fn a_missing_or_empty_cargo_lock_is_unlocked() {
    assert_eq!(
        unlocked(&[(expand("<cargo:manifest>"), "")]),
        [expand("<cargo:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<cargo:manifest>"), ""),
            (expand("<cargo:lock>"), "")
        ]),
        [expand("<cargo:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<cargo:manifest>"), ""),
            (expand("<cargo:lock>"), "version = 4\n")
        ]),
        Vec::<&str>::new()
    );
    assert_eq!(
        unlocked(&[(expand("<cargo:lock>"), "")]),
        Vec::<&str>::new()
    );
}

#[test]
fn a_pubspec_without_its_lock_is_unlocked() {
    let manifest = "name: app\ndependencies:\n  path: ^1.9.0\n";
    assert_eq!(
        unlocked(&[(expand("<pub:manifest>"), manifest)]),
        [expand("<pub:manifest>")]
    );
    assert_eq!(
        unlocked(&[(
            expand("<pub:manifest>"),
            "name: app\ndev_dependencies:\n  test: ^1.25.0\n"
        )]),
        [expand("<pub:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<pub:manifest>"), manifest),
            (expand("<pub:lock>"), "")
        ]),
        Vec::<&str>::new()
    );
}

#[test]
fn a_rockspec_without_its_lock_is_unlocked() {
    assert_eq!(
        unlocked(&[("app-1.0-1.rockspec", "")]),
        [expand("<luarocks:manifest>")]
    );
    assert_eq!(
        unlocked(&[("app-1.0-1.rockspec", ""), (expand("<luarocks:lock>"), "")]),
        Vec::<&str>::new()
    );
    assert_eq!(unlocked(&[(".rockspec", "")]), Vec::<&str>::new());
}

#[test]
fn an_unparsable_pubspec_is_unlocked_so_the_resolver_reports_it() {
    assert_eq!(
        unlocked(&[(expand("<pub:manifest>"), "dependencies: [\n")]),
        [expand("<pub:manifest>")]
    );
}

#[test]
fn composer_and_dub_manifests_without_their_lock_are_unlocked() {
    assert_eq!(
        unlocked(&[
            (expand("<composer:manifest>"), "{}"),
            (expand("<dub:manifest>"), "{}")
        ]),
        [expand("<composer:manifest>"), expand("<dub:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<composer:manifest>"), "{}"),
            (expand("<composer:lock>"), ""),
            (expand("<dub:manifest>"), "{}"),
            (expand("<dub:lock>"), "")
        ]),
        Vec::<&str>::new()
    );
}

#[test]
fn only_pnpm_packages_without_a_lock_are_unlocked() {
    let pnpm = "{\"packageManager\": \"pnpm@9.1.0\", \"dependencies\": {\"left-pad\": \"1.3.0\"}}";
    assert_eq!(
        unlocked(&[(expand("<npm:manifest>"), pnpm)]),
        [expand("<npm:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<npm:manifest>"), "{}"),
            ("pnpm-workspace.yaml", "")
        ]),
        [expand("<npm:manifest>")]
    );
    assert_eq!(
        unlocked(&[(expand("<npm:manifest>"), "{}")]),
        Vec::<&str>::new()
    );
    assert_eq!(
        unlocked(&[(
            expand("<npm:manifest>"),
            "{\"packageManager\": \"pnpm@9.1.0\"}"
        )]),
        Vec::<&str>::new()
    );
    assert_eq!(
        unlocked(&[(expand("<npm:manifest>"), "{\"packageManager\": \"yarn@4\"}")]),
        Vec::<&str>::new()
    );
    for lock in [expand("<npm:lock>"), "package-lock.json", "yarn.lock"] {
        assert!(
            unlocked(&[(expand("<npm:manifest>"), pnpm), (lock, "")]).is_empty(),
            "{lock}"
        );
    }
}

#[test]
fn only_uv_pyprojects_without_a_lock_are_unlocked() {
    let project = "[project]\nname = \"app\"\n";
    assert_eq!(
        unlocked(&[(expand("<uv:manifest>"), project)]),
        [expand("<uv:manifest>")]
    );
    assert_eq!(
        unlocked(&[
            (expand("<uv:manifest>"), project),
            (expand("<uv:lock>"), "")
        ]),
        Vec::<&str>::new()
    );
    assert_eq!(
        unlocked(&[(expand("<uv:manifest>"), "[tool.ruff]\n")]),
        Vec::<&str>::new()
    );
    for tool in ["[tool.poetry]\n", "[tool.pdm]\n"] {
        let text = format!("{project}{tool}");
        assert!(
            unlocked(&[(expand("<uv:manifest>"), &text)]).is_empty(),
            "{tool}"
        );
    }
}
