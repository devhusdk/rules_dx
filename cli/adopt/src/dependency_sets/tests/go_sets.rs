use crate::dependency_sets::validation::hub_set;
use crate::dependency_sets::{
    DependencySet, DependencySetsError, Ecosystem, Registry, ResolvedSet, check_backend_settings,
    resolve,
};
use dx_testing::cli::strings;
use std::fs;

const GO_SUM: [&str; 1] = ["third_party/go/go.sum"];

const GO_MODULE: &str = "bazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";

const GO_MOD_TEXT: &str =
    "module example.com/m\n\ngo 1.22\n\nrequire github.com/google/go-cmp v0.7.0\n";

fn go_set(manifest: &str, locks: &[&str]) -> Result<DependencySet, DependencySetsError> {
    hub_set("go", Ecosystem::Go, strings(&[manifest]), strings(locks))
}

fn go_workspace(
    locks: &[&str],
    module: &str,
    go_mod: &str,
) -> (dx_test_scratch::TempDir, ResolvedSet) {
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-go-");
    let root = scratch.path();
    fs::write(root.join("MODULE.bazel"), module).expect("module");
    fs::create_dir_all(root.join("third_party/go")).expect("dir");
    fs::write(root.join("third_party/go/go.mod"), go_mod).expect("go.mod");
    let set = go_set("third_party/go/go.mod", locks).expect("valid");
    (scratch, ResolvedSet::of(&set))
}

fn go_detail(result: Result<(), DependencySetsError>) -> String {
    match result {
        Err(DependencySetsError::UnsupportedGoLayout {
            detail,
            name: _name,
        }) => detail,
        other => panic!("expected UnsupportedGoLayout, got {other:?}"),
    }
}

#[test]
fn go_sets_load_with_go_mod_manifests() {
    let registry = Registry {
        sets: vec![go_set("third_party/go/go.mod", &GO_SUM).expect("valid")],
    };
    let set = registry.find("go").expect("go");
    assert_eq!(set.ecosystem, Ecosystem::Go);
    assert_eq!(Ecosystem::parse("go"), Some(Ecosystem::Go));
    assert_eq!(Ecosystem::Go.manifest_name(), "go.mod");
    assert_eq!(Ecosystem::Go.supported_operations(), "check, update, audit");
    assert_eq!(Ecosystem::Go.advisory_family(), Some("go"));
    assert!(!Ecosystem::Go.uses_repository());
    assert!(matches!(
        go_set("third_party/go/go.work", &GO_SUM),
        Err(DependencySetsError::InvalidManifest {
            ecosystem: _ecosystem,
            name: _name,
            path: _path,
            want: _want
        })
    ));
    let _ok_9 = resolve(&registry, &["go:github.com/google/go-cmp".to_owned()]).unwrap();
    assert!(matches!(
        resolve(&registry, &["go:a b".to_owned()]),
        Err(DependencySetsError::InvalidPackage {
            package: _package,
            reason: _reason,
            set: _set
        })
    ));
}

#[test]
fn go_layout_accepts_one_go_mod_with_go_sum() {
    let (scratch, set) = go_workspace(&GO_SUM, GO_MODULE, GO_MOD_TEXT);
    assert_eq!(check_backend_settings(scratch.path(), &set), Ok(()));
}

#[test]
fn go_layout_refuses_what_staging_cannot_reproduce() {
    let (scratch, set) = go_workspace(&["third_party/go/go.work.sum"], GO_MODULE, GO_MOD_TEXT);
    assert!(matches!(
        check_backend_settings(scratch.path(), &set),
        Err(DependencySetsError::MissingPinnedLock {
            ecosystem: _ecosystem,
            name: _name,
            path: _path
        })
    ));
    let extra: &[&str] = &["third_party/go/go.sum", "third_party/go/go.work.sum"];
    let replaced = format!("{GO_MOD_TEXT}\nreplace example.com/x => ../x\n");
    let with_env =
        format!("{GO_MODULE}\ngo_deps.config(go_env = {{\"GOPRIVATE\": \"corp.example.com\"}})\n");
    let cases: [(&[&str], &str, &str, &str); 4] = [
        (&GO_SUM, with_env.as_str(), GO_MOD_TEXT, "go_env"),
        (extra, GO_MODULE, GO_MOD_TEXT, "exactly"),
        (&GO_SUM, GO_MODULE, replaced.as_str(), "local path"),
        (&GO_SUM, GO_MODULE, "not a go.mod {", "cannot parse"),
    ];
    for (locks, module, go_mod, want) in cases {
        let (scratch_7, set_2) = go_workspace(locks, module, go_mod);
        let detail = go_detail(check_backend_settings(scratch_7.path(), &set_2));
        assert!(detail.contains(want), "{want}: {detail}");
    }
}
