use dx_adopt::dependency_sets::{DependencySet, Ecosystem, discover};

const MODULE_BAZEL: &str = include_str!("../../../MODULE.bazel");

const REQUIRED_NAMES: &[&str] = &[
    "dx_crates",
    "dx_npm",
    "go",
    "maven",
    "nuget",
    "dx_quality_pypi-python",
    "dx_perl_cpan",
    "swiftpkg",
];

fn sets() -> Vec<DependencySet> {
    let read = |rel: &str| Err(format!("{rel} is not a test input"));
    discover(MODULE_BAZEL, &read)
        .expect("root MODULE.bazel hubs load")
        .expect("root MODULE.bazel declares hubs")
        .sets
}

fn set(name: &str) -> DependencySet {
    sets()
        .into_iter()
        .find(|set| set.name == name)
        .unwrap_or_else(|| panic!("set {name} is missing"))
}

#[test]
fn root_module_declares_the_required_sets() {
    let names: Vec<String> = sets().into_iter().map(|set| set.name).collect();
    let missing: Vec<&&str> = REQUIRED_NAMES
        .iter()
        .filter(|name| !names.iter().any(|got| got == **name))
        .collect();
    assert!(missing.is_empty(), "missing {missing:?} in {names:?}");
}

#[test]
fn dx_crates_starts_with_the_manifest_beside_its_cargo_lock() {
    let cargo = set("dx_crates");
    assert_eq!(cargo.ecosystem, Ecosystem::Cargo);
    assert_eq!(cargo.repository.as_deref(), Some("dx_crates"));
    assert_eq!(cargo.manifests[0], "cc/private/tools/context/Cargo.toml");
    assert_eq!(
        cargo.locks,
        [
            "cc/private/tools/context/Cargo.lock",
            "cargo-bazel-lock.json"
        ]
    );
}

#[test]
fn nuget_set_pairs_the_manifest_with_both_locks() {
    let nuget = set("nuget");
    assert_eq!(nuget.manifests, ["third_party/dotnet/paket.dependencies"]);
    let mut got = nuget.locks;
    got.sort();
    assert_eq!(
        got,
        [
            "third_party/dotnet/nuget.lock.json",
            "third_party/dotnet/paket.lock"
        ]
    );
}

#[test]
fn go_maven_and_uv_have_their_declared_shape() {
    assert_eq!(set("go").locks, ["third_party/go/go.sum"]);
    assert_eq!(set("go").manifests, ["third_party/go/go.mod"]);
    let maven = set("maven");
    assert_eq!(maven.repository.as_deref(), Some("maven"));
    assert_eq!(maven.manifests, ["third_party/jvm/libs.versions.toml"]);
    assert_eq!(maven.locks, ["third_party/jvm/maven_install.json"]);
    let tools = set("dx_quality_pypi-python");
    assert_eq!(
        tools.manifests,
        ["core/quality/tools/python/pyproject.toml"]
    );
    assert_eq!(tools.locks, ["core/quality/tools/python/uv.lock"]);
}
