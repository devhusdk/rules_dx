use dx_adopt::dependency_sets::{DependencySet, Ecosystem, discover};
use dx_module_bazel::{Call, ModuleFile, Value};
use std::io::ErrorKind;

const MODULE_BAZEL: &str = include_str!("../../../MODULE.bazel");

const REQUIRED_NAMES: &[&str] = &[
    "dx_crates",
    "dx_npm",
    "go",
    "maven",
    "dx_nuget",
    "dx_quality_pypi-python",
    "dx_perl_cpan",
    "gems",
    "swiftpkg",
];

fn sets() -> Vec<DependencySet> {
    discover(MODULE_BAZEL, &|_: &str| Err(ErrorKind::NotFound.into()))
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
fn a_lock_consumers_also_load_leaves_the_default_hub_names_free() {
    let module = ModuleFile::parse(MODULE_BAZEL).expect("root MODULE.bazel parses");
    let is_dev = |call: &Call| call.arg("dev_dependency").and_then(Value::as_ident) == Some("True");
    let mut names = Vec::new();
    for extension in module.calls_named("use_extension") {
        if is_dev(extension) {
            continue;
        }
        let Some(binding) = extension.binding.as_deref() else {
            continue;
        };
        let tag = format!("{binding}.lock");
        names.extend(
            module
                .calls_named(&tag)
                .filter_map(|call| call.str("name").map(str::to_owned)),
        );
    }
    assert!(names.iter().any(|name| name == "dx_nuget"), "{names:?}");
    let taken: Vec<&String> = names
        .iter()
        .filter(|name| dx_families::hubs().iter().any(|hub| hub.hub == **name))
        .collect();
    assert!(
        taken.is_empty(),
        "a consumer hub of the same name fails to load: {taken:?}"
    );
}

#[test]
fn dx_crates_starts_with_the_manifest_beside_its_cargo_lock() {
    let cargo = set("dx_crates");
    assert_eq!(cargo.ecosystem, Ecosystem::Cargo);
    assert_eq!(cargo.repository.as_deref(), Some("dx_crates"));
    assert_eq!(cargo.manifests, ["Cargo.toml"]);
    assert_eq!(cargo.locks, ["Cargo.lock"]);
}

#[test]
fn every_nuget_set_is_a_directory_with_its_manifest_and_lock() {
    for (name, dir) in [
        ("dx_nuget", "dotnet/private/deps"),
        ("dx_nuget_docs_csharp", "dotnet/private/deps/docs_csharp"),
        ("dx_nuget_docs_fsharp", "dotnet/private/deps/docs_fsharp"),
        ("dx_nuget_fsharplint", "dotnet/private/deps/fsharplint"),
        (
            "dx_nuget_referencetrimmer",
            "dotnet/private/deps/referencetrimmer",
        ),
    ] {
        let nuget = set(name);
        assert_eq!(
            nuget.manifests,
            [[dir, "/Directory.Packages.props"].concat()]
        );
        assert_eq!(nuget.locks, [[dir, "/nuget.lock.json"].concat()]);
    }
}

#[test]
fn go_maven_and_uv_have_their_declared_shape() {
    assert_eq!(set("go").locks, ["go/private/deps/go.sum"]);
    assert_eq!(set("go").manifests, ["go/private/deps/go.mod"]);
    let maven = set("maven");
    assert_eq!(maven.repository.as_deref(), Some("maven"));
    assert_eq!(
        maven.manifests,
        ["java/private/deps/gradle/libs.versions.toml"]
    );
    assert_eq!(maven.locks, ["java/private/deps/maven_install.json"]);
    let tools = set("dx_quality_pypi-python");
    assert_eq!(
        tools.manifests,
        ["core/quality/tools/python/pyproject.toml"]
    );
    assert_eq!(tools.locks, ["core/quality/tools/python/uv.lock"]);
}
