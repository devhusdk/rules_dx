use super::two_uv;
use crate::dependency_sets::{
    DependencySetsError, Ecosystem, ResolvedSet, Selection, select, split_selectors,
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
    assert_eq!(ResolvedSet::of(frontend).dir, "apps/frontend");
}

#[test]
fn a_whole_set_wins_over_its_packages() {
    let registry = two_uv();
    let packages = |names: &[&str]| Some(Selection::Packages(strings(names)));
    for (selectors, frontend, worker) in [
        (&["frontend"][..], Some(Selection::Full), None),
        (
            &["frontend:httpx", "frontend:anyio", "frontend:httpx"],
            packages(&["anyio", "httpx"]),
            None,
        ),
        (
            &["frontend", "frontend:httpx", "worker:httpx"],
            Some(Selection::Full),
            packages(&["httpx"]),
        ),
        (
            &["worker:httpx", "MODULE.bazel"],
            Some(Selection::Full),
            Some(Selection::Full),
        ),
    ] {
        let split = split_selectors(&registry, &strings(selectors)).expect("selectors");
        let chosen: Vec<(String, Selection)> = select(&registry, &split.sets, split.packages)
            .into_iter()
            .map(|target| (target.set.name, target.request))
            .collect();
        let expected: Vec<(String, Selection)> = [("frontend", frontend), ("worker", worker)]
            .into_iter()
            .filter_map(|(name, request)| Some((name.to_owned(), request?)))
            .collect();
        assert_eq!(chosen, expected, "{selectors:?}");
    }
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
