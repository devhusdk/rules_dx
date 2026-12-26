use super::{registry, two_uv};
use crate::dependency_sets::{
    DependencySetsError, Ecosystem, ResolvedSet, Selection, owning_sets, resolve, split_selectors,
};
use dx_testing::cli::strings;

#[test]
fn two_same_ecosystem_sets_sort_by_name() {
    let registry = two_uv();
    assert_eq!(registry.names(), vec!["frontend", "worker"]);
    let frontend = registry.find("frontend").expect("frontend");
    assert_eq!(frontend.ecosystem, Ecosystem::Uv);
    assert_eq!(frontend.manifests, vec!["apps/frontend/pyproject.toml"]);
    assert_eq!(frontend.locks, vec!["apps/frontend/uv.lock"]);
    assert_eq!(frontend.scopes, vec!["apps/frontend"]);
    assert_eq!(ResolvedSet::of(frontend).dir, "apps/frontend");
}

#[test]
fn bare_selection_resolves_every_configured_set_full() {
    let registry = two_uv();
    let resolved = resolve(&registry, &[]).expect("bare");
    assert_eq!(resolved.len(), 2);
    assert_eq!(resolved[0].set.name, "frontend");
    assert_eq!(resolved[0].request, Selection::Full);
    assert_eq!(resolved[1].set.name, "worker");
    assert_eq!(resolved[1].request, Selection::Full);
}

#[test]
fn names_scopes_and_packages_resolve() {
    let registry = two_uv();
    let resolved = resolve(&registry, &strings(&["frontend"])).expect("name");
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].set.name, "frontend");
    let resolved_2 = resolve(&registry, &strings(&["apps/frontend/app"])).expect("nested scope");
    assert_eq!(resolved_2.len(), 1);
    assert_eq!(resolved_2[0].set.name, "frontend");
    let resolved_3 =
        resolve(&registry, &strings(&["//services/worker:target"])).expect("label scope");
    assert_eq!(resolved_3.len(), 1);
    assert_eq!(resolved_3[0].set.name, "worker");
    let resolved_4 = resolve(&registry, &strings(&["//..."])).expect("repo scope");
    assert_eq!(resolved_4.len(), 2);
    let resolved_5 =
        resolve(&registry, &strings(&["frontend:anyio", "frontend:httpx"])).expect("packages");
    assert_eq!(resolved_5.len(), 1);
    assert_eq!(
        resolved_5[0].request,
        Selection::Packages(vec!["anyio".to_owned(), "httpx".to_owned()])
    );
    let resolved_6 =
        resolve(&registry, &strings(&["frontend", "frontend:httpx"])).expect("full wins");
    assert_eq!(resolved_6[0].request, Selection::Full);
}

#[test]
fn unknown_selectors_and_scopes_fail_closed() {
    let registry = two_uv();
    assert!(matches!(
        resolve(&registry, &strings(&["cargo"])),
        Err(DependencySetsError::UnknownSelector {
            names: _names,
            selector: _selector
        })
    ));
    assert!(matches!(
        resolve(&registry, &strings(&["docs/cli/README.md"])),
        Err(DependencySetsError::NoOwningSet {
            names: _names,
            scope: _scope
        })
    ));
    assert!(matches!(
        resolve(&registry, &strings(&["frontend:"])),
        Err(DependencySetsError::InvalidPackage {
            package: _package,
            reason: _reason,
            set: _set
        })
    ));
    assert!(matches!(
        resolve(&registry, &strings(&["frontend:bad name"])),
        Err(DependencySetsError::InvalidPackage {
            package: _package,
            reason: _reason,
            set: _set
        })
    ));
}

#[test]
fn root_scope_owns_only_root_package_labels() {
    let specs = |root: &'static [&'static str], lock: &'static [&'static str]| {
        registry(&[
            ("root", Ecosystem::Npm, root, lock),
            (
                "leaf",
                Ecosystem::Uv,
                &["apps/leaf/pyproject.toml"],
                &["apps/leaf/uv.lock"],
            ),
        ])
    };
    let registry = specs(&["package.json"], &["pnpm-lock.yaml"]);
    for target in ["//:node_modules", "//:", "."] {
        assert_eq!(owning_sets(&registry, target), vec!["root"], "{target}");
    }
    assert_eq!(owning_sets(&registry, "//foo:bar"), Vec::<&str>::new());
    assert_eq!(owning_sets(&registry, "//apps/leaf:t"), vec!["leaf"]);
    assert_eq!(owning_sets(&registry, "//foo/..."), Vec::<&str>::new());
    assert_eq!(owning_sets(&registry, "//...").len(), 2);
    assert_eq!(owning_sets(&registry, "//:MODULE.bazel").len(), 2);
    let bare = specs(&["apps/root/package.json"], &["apps/root/pnpm-lock.yaml"]);
    assert_eq!(owning_sets(&bare, "//:x"), Vec::<&str>::new());
}

#[test]
fn declared_manifests_and_locks_select_their_own_set() {
    let registry = registry(&[
        (
            "cargo",
            Ecosystem::Cargo,
            &["rust/Cargo.toml"],
            &["rust/Cargo.lock"],
        ),
        (
            "maven",
            Ecosystem::Maven,
            &["third_party/jvm/libs.versions.toml"],
            &["third_party/jvm/maven_install.json"],
        ),
        (
            "npm",
            Ecosystem::Npm,
            &["web/package.json"],
            &["web/pnpm-lock.yaml"],
        ),
        ("root", Ecosystem::Uv, &["pyproject.toml"], &["uv.lock"]),
    ]);
    assert_eq!(owning_sets(&registry, "//rust:Cargo.lock"), vec!["cargo"]);
    assert_eq!(
        owning_sets(&registry, "third_party/jvm/maven_install.json"),
        vec!["maven"]
    );
    assert_eq!(
        owning_sets(&registry, "//third_party/jvm:maven_install.json"),
        vec!["maven"]
    );
    assert_eq!(owning_sets(&registry, "//web:pnpm-lock.yaml"), vec!["npm"]);
    assert_eq!(owning_sets(&registry, "//:other"), vec!["root"]);
}

#[test]
fn overlapping_scopes_resolve_to_every_owner() {
    let registry = registry(&[
        (
            "mono",
            Ecosystem::Uv,
            &["apps/pyproject.toml"],
            &["apps/uv.lock"],
        ),
        (
            "leaf",
            Ecosystem::Uv,
            &["apps/leaf/pyproject.toml"],
            &["apps/leaf/uv.lock"],
        ),
    ]);
    let resolved = resolve(&registry, &strings(&["apps/leaf/app"])).expect("overlap");
    assert_eq!(resolved.len(), 2);
    let resolved_7 = resolve(&registry, &strings(&["//apps/..."])).expect("recursive");
    assert_eq!(resolved_7.len(), 2);
}

#[test]
fn selectors_split_into_packages_sets_and_bazel_scopes() {
    let registry = two_uv();
    let everything: &[&str] = &["frontend", "worker"];
    let cases: [(&str, &[&str], &[&str]); 22] = [
        ("frontend", &["frontend"], &[]),
        ("MODULE.bazel", everything, &[]),
        ("//:MODULE.bazel", everything, &[]),
        ("apps/frontend/uv.lock", &["frontend"], &[]),
        ("//apps/frontend:pyproject.toml", &["frontend"], &[]),
        (r"apps\frontend\uv.lock", &["frontend"], &[]),
        (r".\apps\frontend\uv.lock", &["frontend"], &[]),
        ("apps//frontend/uv.lock", &["frontend"], &[]),
        ("./apps/./frontend//uv.lock", &["frontend"], &[]),
        (r".\MODULE.bazel", everything, &[]),
        ("apps/frontend", &[], &["apps/frontend"]),
        (r"apps\frontend\...", &[], &["apps/frontend"]),
        ("apps//frontend/", &[], &["apps/frontend"]),
        (r".\...", &[], &["//..."]),
        (".", &[], &["."]),
        ("/apps/frontend/uv.lock", &[], &["/apps/frontend/uv.lock"]),
        ("apps/frontend/...", &[], &["apps/frontend"]),
        ("//apps/frontend/...", &[], &["//apps/frontend/..."]),
        ("//apps/frontend:app", &[], &["//apps/frontend:app"]),
        ("...", &[], &["//..."]),
        ("//...", &[], &["//..."]),
        ("typo", &[], &["typo"]),
    ];
    for (raw, sets, scopes) in cases {
        let split = split_selectors(&registry, &strings(&[raw])).expect(raw);
        let found: Vec<&str> = split.sets.into_iter().collect();
        assert_eq!(found, sets, "{raw}");
        assert_eq!(split.scopes, scopes, "{raw}");
        assert!(split.packages.is_empty(), "{raw}");
    }
    let split =
        split_selectors(&registry, &strings(&["worker:anyio", "worker:httpx"])).expect("packages");
    assert_eq!(
        split.packages.into_iter().collect::<Vec<_>>(),
        [("worker", strings(&["anyio", "httpx"]))]
    );
    for raw in ["worker:", "worker:not a name"] {
        assert!(
            matches!(
                split_selectors(&registry, &strings(&[raw])),
                Err(DependencySetsError::InvalidPackage { .. })
            ),
            "{raw}"
        );
    }
}
