use super::resolve;
use crate::dependency_sets::validation::{NUGET_PACKAGE_CHARSET, hub_set};
use crate::dependency_sets::{DependencySet, DependencySetsError, Ecosystem, Registry};
use dx_testing::cli::strings;

const NUGET_LOCKS: [&str; 2] = [
    "third_party/dotnet/nuget.lock.json",
    "third_party/dotnet/paket.lock",
];

fn nuget_set(locks: &[&str]) -> DependencySet {
    hub_set(
        "dotnet",
        Ecosystem::Nuget,
        strings(&["third_party/dotnet/paket.dependencies"]),
        strings(locks),
    )
    .expect("valid")
}

#[test]
fn nuget_sets_load_with_paket_manifests() {
    let set = nuget_set(&NUGET_LOCKS);
    let registry = Registry {
        sets: vec![set.clone()],
    };
    let dotnet = &set;
    assert_eq!(dotnet.ecosystem, Ecosystem::Nuget);
    assert_eq!(Ecosystem::parse("nuget"), Some(Ecosystem::Nuget));
    assert_eq!(Ecosystem::Nuget.manifest_name(), "paket.dependencies");
    assert_eq!(
        Ecosystem::Nuget.supported_operations(),
        "check, update, audit"
    );
    assert_eq!(Ecosystem::Nuget.advisory_family(), Some("nuget"));
    assert!(!Ecosystem::Nuget.uses_repository());
    assert!(matches!(
        hub_set(
            "dotnet",
            Ecosystem::Nuget,
            strings(&["third_party/dotnet/packages.config"]),
            strings(&NUGET_LOCKS),
        ),
        Err(DependencySetsError::InvalidManifest {
            ecosystem: _ecosystem,
            name: _name,
            path: _path,
            want: _want
        })
    ));
    let _ok_8 = resolve(&registry, &["dotnet:Newtonsoft.Json".to_owned()]).unwrap();
    for package in ["a b", "a;b", "a/b"] {
        assert_eq!(
            resolve(&registry, &[format!("dotnet:{package}")]),
            Err(DependencySetsError::InvalidPackage {
                package: package.to_owned(),
                reason: NUGET_PACKAGE_CHARSET,
                set: "dotnet".to_owned(),
            }),
            "{package}"
        );
    }
}
