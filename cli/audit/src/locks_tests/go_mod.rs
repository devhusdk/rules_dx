use crate::locks;
use crate::vuln;
use crate::vuln::{Advisory, LockedPackage, PackageSource};
use dx_error::DxError;
use dx_gomod::GoSetting;
use locks::{GoBuild, GoBuilds};

fn go_locked_packages(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    locks::go_locked_packages(text, &[])
}

#[test]
fn go_private_patterns_match_leading_path_elements() {
    for (patterns, module, is_private) in [
        ("corp.example.com", "corp.example.com/own", true),
        ("corp.example.com", "corp.example.com.evil/own", false),
        ("*.example.com", "corp.example.com/own/v2", true),
        ("*.example.com", "example.com/own", false),
        ("*", "example.com/own", true),
        ("example.com/*/tool", "example.com/own/tool/v2", true),
        ("example.com/*/tool", "example.com/own/deep/tool", false),
        ("example.com/own/", "example.com/own", true),
        ("example.com/own/tool", "example.com/own", false),
        ("example.com/[a-m]*", "example.com/own", false),
        ("example.com/[^a-m]*", "example.com/own", true),
        ("example.org, example.com", "example.com/own", true),
        ("", "example.com/own", false),
        ("none", "example.com/own", false),
    ] {
        let text = format!("module example.com/m\n\nrequire {module} v1.0.0\n");
        let setting = GoSetting {
            name: "GOPRIVATE".to_owned(),
            value: Some(patterns.to_owned()),
        };
        let packages = locks::go_locked_packages(&text, &[setting]).expect(patterns);
        let sources: Vec<PackageSource> =
            packages.into_iter().map(|package| package.source).collect();
        let want = if is_private {
            PackageSource::Git(format!("https://{module}"))
        } else {
            PackageSource::Registry
        };
        assert_eq!(sources, [want], "{patterns} {module}");
    }
}

#[test]
fn go_mod_parses_require_block_and_single_line_with_comments() {
    let text = "module rules_dx/third_party/go\n\ngo 1.24.12\n\nrequire (\n\tgithub.com/bazelbuild/buildtools v0.0.0-20250930140053-2eb4fccefb52 // indirect\n\tgithub.com/google/go-cmp v0.6.0\n\tgithub.com/pmezard/go-difflib v1.0.0\n)\n\nrequire example.com/single v1.2.3 // indirect\n";
    let packages = go_locked_packages(text).expect("parses");
    assert_eq!(packages.len(), 4);
    assert!(
        packages
            .iter()
            .any(|package| package.name == "github.com/google/go-cmp"
                && package.version == "v0.6.0"
                && package.set == "go"
                && package.source == PackageSource::Registry)
    );
    assert!(
        packages
            .iter()
            .any(|package| package.name == "github.com/bazelbuild/buildtools"
                && package.version == "v0.0.0-20250930140053-2eb4fccefb52")
    );
    assert!(
        packages
            .iter()
            .any(|package| package.name == "example.com/single" && package.version == "v1.2.3")
    );
    assert!(
        !packages
            .iter()
            .any(|package| package.name == "rules_dx/third_party/go")
    );
}

#[test]
fn go_mod_replace_paths_are_directories_while_versioned_replacements_assess() {
    let text = "module example.com/root\n\ngo 1.24.12\n\nrequire (\n\texample.com/local v1.0.0\n\texample.com/forked v1.0.0\n\texample.com/kept v1.0.0\n)\n\nreplace example.com/local => ../local\n\nreplace example.com/forked => example.com/upstream v1.1.0\n";
    let packages = go_locked_packages(text).expect("parses");
    assert!(
        packages
            .iter()
            .any(|package| package.name == "example.com/local"
                && package.source == PackageSource::Directory("../local".to_owned()))
    );
    let forked = packages
        .iter()
        .find(|package| package.name == "example.com/upstream")
        .expect("versioned replacement assesses");
    assert_eq!(forked.version, "v1.1.0");
    assert!(
        packages
            .iter()
            .any(|package| package.name == "example.com/kept")
    );
}

#[test]
fn go_mod_replace_block_paths_are_directories() {
    let text = "module example.com/root\n\ngo 1.24.12\n\nrequire example.com/local v1.0.0\n\nreplace (\n\texample.com/local => ./local\n)\n";
    let packages = go_locked_packages(text).expect("parses");
    assert_eq!(
        packages,
        [LockedPackage {
            source: PackageSource::Directory("./local".to_owned()),
            ..LockedPackage::new("go", "example.com/local", "v1.0.0")
        }]
    );
}

#[test]
fn go_mod_ignores_non_dependency_directives_and_missing_module_fails() {
    let text = "module example.com/root\n\ngo 1.24.12\n\ntoolchain go1.24.12\n\nexclude example.com/bad v1.0.0\n\nretract v1.0.0-bad\n";
    let packages = go_locked_packages(text).expect("parses");
    assert_eq!(packages, Vec::<LockedPackage>::new());
    let blocked = "module example.com/root\n\ngo 1.24.12\n\nexclude (\n\texample.com/bad v9.9.9\n)\n\nrequire example.com/kept v1.0.0\n";
    let packages_3 = go_locked_packages(blocked).expect("parses");
    assert_eq!(packages_3.len(), 1);
    assert_eq!(packages_3[0].name, "example.com/kept");
    drop(go_locked_packages("go 1.24.12\n").unwrap_err());
    drop(go_locked_packages("").unwrap_err());
    drop(go_locked_packages("module example.com/root\n)").unwrap_err());
}

#[test]
fn go_mod_keeps_comments_and_urls_out_of_the_parse() {
    let text = "module example.com/root\n\ngo 1.24.12\n\nrequire (\n\texample.com/a v1.0.0 // see https://example.com/a v0.9.0\n\texample.com/b v1.0.0\n)\n\nreplace example.com/a => example.com/a v1.1.0 // from https://example.com/a v0.8.0\n";
    let packages = go_locked_packages(text).expect("parses");
    assert_eq!(
        packages
            .iter()
            .map(|package| (package.name.as_str(), package.version.as_str()))
            .collect::<Vec<_>>(),
        vec![("example.com/a", "v1.1.0"), ("example.com/b", "v1.0.0")]
    );
}

#[test]
fn go_mod_incomplete_require_and_replace_lines_fail_closed() {
    let text = "module example.com/root\n\
        require (\n        lone-entry\n    )\n\
        require onlyname\n\
        replace (\n        example.com/a =>\n        example.com/b v1.0.0\n    )\n\
        replace example.com/c =>\n\
        replace example.com/d\n";
    drop(go_locked_packages(text).unwrap_err());
    let keep = "module example.com/root\n\
        require (\n        lone-entry\n    )\n\
        require example.com/kept v1.0.0\n";
    drop(go_locked_packages(keep).unwrap_err());
}

fn go_inventory(replace: &str) -> Vec<(String, String)> {
    let text = format!(
        "module example.com/app\n\ngo 1.24.12\n\nrequire example.com/lib v1.2.0\n\n{replace}"
    );
    go_locked_packages(&text)
        .expect("parses")
        .into_iter()
        .map(|package| (package.name, package.version))
        .collect()
}

fn lib_at(version: &str) -> Vec<(String, String)> {
    vec![("example.com/lib".to_owned(), version.to_owned())]
}

#[test]
fn go_mod_version_qualified_replace_applies_only_to_the_matching_version() {
    assert_eq!(
        go_inventory("replace example.com/lib v1.0.0 => example.com/lib v1.3.0\n"),
        lib_at("v1.2.0")
    );
    assert_eq!(
        go_inventory("replace example.com/lib v1.0.0 => ../local\n"),
        lib_at("v1.2.0")
    );
    assert_eq!(
        go_inventory("replace example.com/lib v1.2.0 => example.com/lib v1.3.0\n"),
        lib_at("v1.3.0")
    );
    let local = "module example.com/app\n\nrequire example.com/lib v1.2.0\n\nreplace example.com/lib v1.2.0 => ../local\n";
    let sources: Vec<PackageSource> = go_locked_packages(local)
        .expect("parses")
        .into_iter()
        .map(|package| package.source)
        .collect();
    assert_eq!(sources, [PackageSource::Directory("../local".to_owned())]);
    assert_eq!(
        go_inventory("replace example.com/lib v1.0.0 => example.com/other v9.0.0\n"),
        lib_at("v1.2.0")
    );
}

#[test]
fn go_mod_specific_replace_beats_wildcard_regardless_of_order() {
    let wildcard = "example.com/lib => example.com/wild v1.0.0";
    let exact = "example.com/lib v1.2.0 => example.com/exact v2.0.0";
    let expected = [("example.com/exact".to_owned(), "v2.0.0".to_owned())];
    assert_eq!(
        go_inventory(&format!("replace (\n\t{wildcard}\n\t{exact} // pin\n)\n")),
        expected
    );
    assert_eq!(
        go_inventory(&format!(
            "replace (\n\t{exact}\n\t// note\n\t{wildcard}\n)\n"
        )),
        expected
    );
    assert_eq!(
        go_inventory(&format!(
            "replace {wildcard}\nreplace example.com/lib v1.0.0 => ../x\n"
        )),
        vec![("example.com/wild".to_owned(), "v1.0.0".to_owned())]
    );
}

#[test]
fn go_mod_contradictory_replacements_fail() {
    drop(
        go_locked_packages(
            "module a\nrequire example.com/lib v1.2.0\nreplace example.com/lib => ../a\nreplace example.com/lib => ../b\n",
        )
        .unwrap_err(),
    );
}

#[test]
fn go_mod_nonselected_replacement_reports_the_original_version() {
    let packages = go_locked_packages(
        "module example.com/app\nrequire example.com/lib v1.2.0\nreplace example.com/lib v1.0.0 => example.com/lib v1.3.0\n",
    )
    .expect("parses");
    let advisory = Advisory {
        aliases: Vec::new(),
        id: "GHSA-go-0000".to_owned(),
        package: "example.com/lib".to_owned(),
        versions: ">=1.2.0, <1.3.0".to_owned(),
        severity: "high".to_owned(),
        fixed: vec!["1.3.0".to_owned()],
        set: "go".to_owned(),
        kind: vuln::AdvisoryKind::default(),
    };
    let (findings, unassessed) = vuln::match_packages(&packages, &[advisory]);
    assert_eq!(unassessed, Vec::<vuln::Unassessed>::new());
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].version, "v1.2.0");
}

#[test]
fn go_built_packages_name_what_the_build_uses() {
    let module = |name: &str, version: &str| GoBuild::Module {
        module: name.to_owned(),
        version: version.to_owned(),
    };
    for (name, build, want) in [
        (
            "raised",
            Some(module("example.com/lib", "v1.1.0")),
            Some(LockedPackage::new("go", "example.com/lib", "v1.1.0")),
        ),
        (
            "replaced",
            Some(module("example.com/fork", "v2.0.0")),
            Some(LockedPackage::new("go", "example.com/fork", "v2.0.0")),
        ),
        (
            "folder",
            Some(GoBuild::Directory("vendored/lib".to_owned())),
            Some(LockedPackage {
                source: PackageSource::Directory("vendored/lib".to_owned()),
                ..LockedPackage::new("go", "example.com/lib", "v1.0.0")
            }),
        ),
        (
            "archive",
            Some(GoBuild::Url("https://example.com/lib.zip".to_owned())),
            Some(LockedPackage {
                source: PackageSource::Url("https://example.com/lib.zip".to_owned()),
                ..LockedPackage::new("go", "example.com/lib", "v1.0.0")
            }),
        ),
        ("not built from the set", None, None),
    ] {
        let builds: GoBuilds = build
            .into_iter()
            .map(|build| ("example.com/lib".to_owned(), build))
            .collect();
        let packages = locks::go_built_packages(
            "module example.com/m\n\nrequire example.com/lib v1.0.0\n",
            &[],
            &builds,
        )
        .expect(name);
        assert_eq!(packages, Vec::from_iter(want), "{name}");
    }
}
