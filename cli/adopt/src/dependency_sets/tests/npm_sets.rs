use super::{NPM_EXT, registry, resolve};
use crate::dependency_sets::validation::hub_set;
use crate::dependency_sets::{
    DependencySetsError, Ecosystem, MODULE_BAZEL, PnpmLayout, Registry, ResolvedSet,
    ResolvedTarget, SUPPORTED_ECOSYSTEMS, Selection, check_backend_settings, load,
    npm_ignore_workspace, pnpm_layout,
};
use dx_testing::cli::strings;
use std::fs;

fn two_npm() -> Registry {
    registry(&[
        (
            "frontend",
            Ecosystem::Npm,
            &["apps/web/package.json"],
            &["apps/web/pnpm-lock.yaml"],
        ),
        (
            "worker",
            Ecosystem::Npm,
            &["services/worker/package.json"],
            &["services/worker/pnpm-lock.yaml"],
        ),
    ])
}

#[test]
fn a_folder_belongs_to_the_nearest_pnpm_workspace_that_lists_it() {
    let member = |root: &str| PnpmLayout::Member(root.to_owned());
    for (config, text, folder, expected) in [
        ("other", "packages: [\".\"]\n", "web", PnpmLayout::Own),
        ("web", "packages: [\".\"]\n", "web", PnpmLayout::Own),
        (".", "packages: [\".\"]\n", "", PnpmLayout::Own),
        (".", "packages: [\".\"]\n", "web", PnpmLayout::Outside),
        (".", "allowBuilds: {}\n", "web", PnpmLayout::Outside),
        (".", "packages:\n  - ./apps/*/\n", "apps/web", member("")),
        (
            ".",
            "packages: [\"apps/*\"]\n",
            "apps/a/b",
            PnpmLayout::Outside,
        ),
        (
            ".",
            "\"packages\": [\n  'apps/*',\n]\n",
            "apps/web",
            member(""),
        ),
        ("js", "packages: [\"**\"]\n", "js/apps/web", member("js")),
        (
            ".",
            "packages: [\"apps/*\", \"!apps/old\"]\n",
            "apps/old",
            PnpmLayout::Outside,
        ),
        (
            ".",
            "packages: [\"apps/**\", \"!**/test/**\"]\n",
            "apps/web/test",
            PnpmLayout::Outside,
        ),
    ] {
        let workspace = dx_test_scratch::tempdir("pnpm-layout");
        dx_test_scratch::write(
            workspace.path(),
            &crate::dependency_sets::file_checks::in_dir(config, "pnpm-workspace.yaml"),
            text,
        )
        .unwrap();
        assert_eq!(
            pnpm_layout(workspace.path(), folder),
            Ok(expected),
            "{config}: {text}: {folder}"
        );
    }
}

#[test]
fn npm_sets_load_under_their_own_names() {
    let registry = two_npm();
    assert_eq!(registry.names(), vec!["frontend", "worker"]);
    let frontend = registry.find("frontend").expect("frontend");
    assert_eq!(frontend.ecosystem, Ecosystem::Npm);
    assert_eq!(frontend.manifests, vec!["apps/web/package.json"]);
    assert_eq!(frontend.locks, vec!["apps/web/pnpm-lock.yaml"]);
    assert_eq!(ResolvedSet::of(frontend).dir, "apps/web");
    assert_eq!(Ecosystem::parse("npm"), Some(Ecosystem::Npm));
    assert_eq!(Ecosystem::Npm.name(), "npm");
    assert_eq!(Ecosystem::Npm.supported_check(), "check");
    assert_eq!(Ecosystem::Npm.supported_update(), "update");
    assert_eq!(Ecosystem::Npm.supported_audit(), "audit");
    for name in SUPPORTED_ECOSYSTEMS.split(", ") {
        assert!(Ecosystem::parse(name).is_some(), "{name}");
    }
    assert!(SUPPORTED_ECOSYSTEMS.split(", ").any(|name| name == "npm"));
}

#[test]
fn advisory_families_follow_the_ecosystem_never_the_set_name() {
    assert_eq!(Ecosystem::Uv.advisory_family(), Some("pypi"));
    assert_eq!(Ecosystem::Npm.advisory_family(), Some("npm"));
    assert_eq!(Ecosystem::Bazel.advisory_family(), None);
    assert_eq!(Ecosystem::Ruby.advisory_family(), Some("rubygems"));
    assert_eq!(Ecosystem::PowerShell.advisory_family(), None);
    let registry = two_npm();
    for set in &registry.sets {
        assert_eq!(set.ecosystem.advisory_family(), Some("npm"), "{}", set.name);
    }
}

#[test]
fn manifests_must_carry_the_ecosystem_file_name() {
    for (ecosystem, manifest, want) in [
        ("uv", "a/package.json", "pyproject.toml"),
        ("uv", "a/pyproject.toml.bak", "pyproject.toml"),
        ("npm", "a/pyproject.toml", "package.json"),
        ("npm", "a/package.json5", "package.json"),
        ("npm", "package.yaml", "package.json"),
        ("bazel", "a/package.json", "MODULE.bazel"),
        ("ruby", "a/gems.rb", "Gemfile"),
        ("ruby", "a/Gemfile.lock", "Gemfile"),
        ("cargo", "a/cargo.toml", "Cargo.toml"),
        ("cargo", "a/Cargo.lock", "Cargo.toml"),
        (
            "powershell",
            "a/requirements.psd1",
            "PSGallery.requirements.psd1",
        ),
    ] {
        let kind = Ecosystem::parse(ecosystem).expect("known");
        let error = hub_set("a", kind, strings(&[manifest]), strings(&["a/lock"]))
            .expect_err("wrong manifest name");
        assert_eq!(
            error,
            DependencySetsError::InvalidManifest {
                ecosystem: Ecosystem::parse(ecosystem).expect("known").name(),
                name: "a".to_owned(),
                path: manifest.to_owned(),
                want,
            },
            "{ecosystem} {manifest}"
        );
        assert!(error.to_string().contains(want), "{error}");
    }
    let _ok_a = hub_set(
        "root",
        Ecosystem::Npm,
        strings(&["package.json"]),
        strings(&["pnpm-lock.yaml"]),
    )
    .unwrap();
}

#[test]
fn npm_packages_allow_one_scope_and_lowercase_names() {
    let registry = two_npm();
    for package in [
        "react",
        "@types/node",
        "lodash.merge",
        "a-b_c",
        "@scope/x.y",
    ] {
        let resolved = resolve(&registry, &[format!("frontend:{package}")])
            .unwrap_or_else(|error| panic!("{package}: {error}"));
        assert_eq!(
            resolved,
            vec![ResolvedTarget {
                request: Selection::Packages(vec![package.to_owned()]),
                set: ResolvedSet::of(registry.find("frontend").expect("frontend")),
            }]
        );
    }
    for package in [
        "React",
        "@types",
        "@/node",
        "@types/",
        "@a/b/c",
        ".hidden",
        "_private",
        "a b",
        "a;rm",
        "--registry=x",
        "pkg@1.0.0",
    ] {
        assert!(
            matches!(
                resolve(&registry, &[format!("frontend:{package}")]),
                Err(DependencySetsError::InvalidPackage {
                    package: _package,
                    reason: _reason,
                    set: _set
                })
            ),
            "{package} must be rejected"
        );
    }
}

fn npm_workspace(name: &str) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir(&format!("dx-dependency-sets-npm-{name}-"));
    let workspace = scratch.path().to_path_buf();
    fs::create_dir_all(workspace.join("apps/web")).expect("set dir");
    fs::write(workspace.join("apps/web/package.json"), "{}\n").expect("manifest");
    scratch
}

#[test]
fn npm_sets_need_no_parent_pnpm_workspace() {
    let registry = two_npm();
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    let scratch = npm_workspace("plain");
    let workspace = scratch.path().to_path_buf();
    assert_eq!(check_backend_settings(&workspace, &frontend), Ok(()));
    fs::write(
        workspace.join("apps/web/pnpm-workspace.yaml"),
        "packages: []\n",
    )
    .expect("own workspace");
    assert_eq!(check_backend_settings(&workspace, &frontend), Ok(()));
    for parent in ["apps/pnpm-workspace.yaml", "pnpm-workspace.yaml"] {
        let scratch_3 = npm_workspace(&parent.replace('/', "-"));
        let workspace_3 = scratch_3.path().to_path_buf();
        fs::write(workspace_3.join(parent), "packages: [\"apps/*\"]\n").expect("parent workspace");
        assert_eq!(
            check_backend_settings(&workspace_3, &frontend),
            Err(DependencySetsError::UnsupportedNpmLayout {
                detail: format!("{parent} makes pnpm write the parent workspace lock"),
                dir: "apps/web".to_owned(),
                name: "frontend".to_owned(),
            }),
            "{parent}"
        );
    }
    let scratch_4 = npm_workspace("root-only");
    let workspace_4 = scratch_4.path().to_path_buf();
    fs::write(
        workspace_4.join("pnpm-workspace.yaml"),
        "packages:\n  - \".\" # root\nallowBuilds: {}\n",
    )
    .expect("root-only workspace");
    assert_eq!(check_backend_settings(&workspace_4, &frontend), Ok(()));
    assert!(npm_ignore_workspace(&workspace_4, &frontend).expect("hub"));
    fs::write(
        workspace_4.join("apps/web/pnpm-workspace.yaml"),
        "packages: []\n",
    )
    .expect("own workspace");
    assert!(!npm_ignore_workspace(&workspace_4, &frontend).expect("hub"));
    let scratch_5 = npm_workspace("members");
    let workspace_5 = scratch_5.path().to_path_buf();
    fs::write(
        workspace_5.join("pnpm-workspace.yaml"),
        "packages: [\"apps/*\"]\n",
    )
    .expect("members workspace");
    assert!(!npm_ignore_workspace(&workspace_5, &frontend).expect("hub"));
}

#[test]
fn a_parent_pnpm_workspace_that_is_not_utf8_still_counts() {
    let registry = two_npm();
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    let scratch = npm_workspace("latin1");
    let config = scratch.path().join("pnpm-workspace.yaml");
    fs::write(&config, b"# caf\xe9\npackages: [\"apps/*\"]\n").expect("members");
    let refused = check_backend_settings(scratch.path(), &frontend);
    assert!(
        matches!(
            refused,
            Err(DependencySetsError::UnsupportedNpmLayout { .. })
        ),
        "{refused:?}"
    );
    fs::write(&config, b"# caf\xe9\npackages: [\".\"]\n").expect("root only");
    assert_eq!(check_backend_settings(scratch.path(), &frontend), Ok(()));
    assert!(npm_ignore_workspace(scratch.path(), &frontend).expect("readable"));
}

#[test]
fn an_npm_set_owns_the_members_its_pnpm_workspace_lists() {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-npm-members-");
    let root = scratch.path();
    let lock = |name: &str, folder: &str| {
        format!(
            "npm.npm_translate_lock(name = \"{name}\", pnpm_lock = \"//{folder}:pnpm-lock.yaml\")\n"
        )
    };
    let module = format!(
        "{NPM_EXT}{}{}",
        lock("web", "web"),
        lock("own", "web/apps/own")
    );
    drop(dx_testing::write_at(root, MODULE_BAZEL, &module));
    drop(dx_testing::write_at(
        root,
        "web/pnpm-workspace.yaml",
        "packages:\n  - .\n  - ./apps/*\n  - libs/**\n  - ../shared\n  - ../../outside\n  - gone\n  - '!**/test/**'\n",
    ));
    for folder in [
        "shared",
        "web",
        "web/apps/api",
        "web/apps/api/deep",
        "web/apps/own",
        "web/libs",
        "web/libs/.cache/a",
        "web/libs/node_modules/a",
        "web/libs/ui/icons",
        "web/libs/ui/test",
        "web/other",
    ] {
        drop(dx_testing::write_at(
            root,
            &format!("{folder}/package.json"),
            "{}",
        ));
    }
    let registry = load(root).expect("loads").expect("hubs");
    let manifests = |name: &str| registry.find(name).expect("set").manifests.clone();
    assert_eq!(
        manifests("web"),
        [
            "web/package.json",
            "shared/package.json",
            "web/apps/api/package.json",
            "web/libs/package.json",
            "web/libs/ui/icons/package.json",
        ]
    );
    assert_eq!(manifests("own"), ["web/apps/own/package.json"]);
}
