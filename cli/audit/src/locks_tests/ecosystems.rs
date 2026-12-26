use crate::locks::{
    parse_cabal_freeze, parse_cargo_lock, parse_composer_lock, parse_cpanfile_snapshot,
    parse_dub_selections, parse_dx_lock, parse_gemfile_lock, parse_hex_lock, parse_julia_manifest,
    parse_maven_install, parse_package_resolved, parse_paket_lock, parse_pubspec_lock,
    parse_uv_lock,
};
use crate::vuln;
use crate::vuln::{LockedPackage, PackageSource};
use dx_error::DxError;

const UV_LOCK: &str = r#"
version = 1
requires-python = ">=3.9"

[manifest]
members = ["app", "lib-one"]

[[package]]
name = "app"
version = "0.1.0"
source = { virtual = "." }
dependencies = [{ name = "Django" }]

[[package]]
name = "lib-one"
version = "0.2.0"
source = { editable = "libs/one" }

[[package]]
name = "django"
version = "3.2.0"
source = { registry = "https://pypi.org/simple" }

[[package]]
name = "sqlparse"
version = "0.4.1"
source = { registry = "https://pypi.org/simple" }

[[package]]
name = "gitdep"
version = "1.0"
source = { git = "https://example.com/gitdep.git?rev=abc#abc" }

[[package]]
name = "vendored"
version = "1.0"
source = { path = "vendor/vendored-1.0.tar.gz" }

[[package]]
name = "internal"
version = "2.0"
source = { registry = "https://pypi.corp.example/simple" }

[[package]]
name = "localdir"
version = "1.0"
source = { directory = "../localdir" }

[[package]]
name = "direct"
version = "1.0"
source = { url = "https://example.com/direct-1.0.whl" }
"#;

#[test]
fn uv_lock_lists_transitive_packages_and_marks_unassessable_sources() {
    let packages = parse_uv_lock(UV_LOCK).expect("parses");
    let names: Vec<&str> = packages
        .iter()
        .map(|package| package.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "direct", "django", "gitdep", "internal", "localdir", "sqlparse", "vendored"
        ]
    );
    assert!(packages.iter().all(|package| package.set == "uv"));
    let sources: Vec<&PackageSource> = packages.iter().map(|package| &package.source).collect();
    assert_eq!(
        sources,
        [
            &PackageSource::Url("https://example.com/direct-1.0.whl".to_owned()),
            &PackageSource::Registry,
            &PackageSource::Git("https://example.com/gitdep.git?rev=abc#abc".to_owned()),
            &PackageSource::PrivateRegistry("https://pypi.corp.example/simple".to_owned()),
            &PackageSource::Directory("../localdir".to_owned()),
            &PackageSource::Registry,
            &PackageSource::Archive("vendor/vendored-1.0.tar.gz".to_owned()),
        ]
    );
}

#[test]
fn lock_fallback_parsers_match_normal_paths() {
    drop(
        parse_cargo_lock(
            "[[package]]\nname = \"\"\nversion = \"1.0.0\"\nsource = \"registry+test\"\n",
        )
        .unwrap_err(),
    );
}

#[test]
fn cargo_lock_splits_registry_git_and_first_party() {
    let text = r#"
[[package]]
name = "serde"
version = "1.0.100"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "0000000000000000000000000000000000000000000000000000000000000000"

[[package]]
name = "git-dep"
version = "0.1.0"
source = "git+https://github.com/example/git-dep#abc123"

[[package]]
name = "dx_audit"
version = "0.0.0"
"#;
    let packages = parse_cargo_lock(text).expect("parses");
    assert_eq!(packages.len(), 2);
    let serde = packages
        .iter()
        .find(|package| package.name == "serde")
        .expect("serde");
    assert_eq!(serde.source, PackageSource::Registry);
    let git = packages
        .iter()
        .find(|package| package.name == "git-dep")
        .expect("git");
    assert_eq!(
        git.source.to_string(),
        "the Git repository https://github.com/example/git-dep"
    );
    assert!(!packages.iter().any(|package| package.name == "dx_audit"));
}

#[test]
fn cargo_lock_sparse_registry_is_assessable_path_is_skipped() {
    let text = r#"
version = 4

[[package]]
name = "sparse-dep"
version = "1.2.3"
source = "sparse+https://index.crates.io/"
checksum = "1111111111111111111111111111111111111111111111111111111111111111"

[[package]]
name = "path-dep"
version = "0.1.0"
source = "path+file:///tmp/path-dep"

[[package]]
name = "workspace-member"
version = "0.0.0"
"#;
    let packages = parse_cargo_lock(text).expect("parses");
    assert_eq!(packages.len(), 1);
    let sparse = &packages[0];
    assert_eq!(sparse.name, "sparse-dep");
    assert_eq!(sparse.source, PackageSource::Registry);
    assert!(!packages.iter().any(|package| package.name == "path-dep"));
    assert!(
        !packages
            .iter()
            .any(|package| package.name == "workspace-member")
    );
}

#[test]
fn cargo_lock_malformed_fails_closed() {
    drop(parse_cargo_lock("not toml [[[ ").unwrap_err());
    drop(parse_cargo_lock("version = 4\n").unwrap_err());
    let bad_checksum = r#"
[[package]]
name = "serde"
version = "1.0.100"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "abc"
"#;
    drop(parse_cargo_lock(bad_checksum).unwrap_err());
}

#[test]
fn maven_install_parses_artifacts() {
    let text = r#"{"artifacts": {"junit:junit": {"version": "4.13.2"}, "com.google.guava:guava": {"version": "32.0.0"}}}"#;
    let packages = parse_maven_install(text).expect("parses");
    assert_eq!(packages.len(), 2);
    assert!(
        packages
            .iter()
            .any(|package| package.name == "junit:junit" && package.version == "4.13.2")
    );
}

#[test]
fn a_maven_artifact_is_named_by_its_group_and_name() {
    let text = r#"{"artifacts": {"androidx.test:core": {"version": "1.5.0"}, "androidx.test:core:aar": {"version": "1.5.0"}, "androidx.test:core:jar:tests": {"version": "1.4.0"}}, "repositories": {"https://maven.google.com/": ["androidx.test:core", "androidx.test:core:aar", "androidx.test:core:jar:tests"]}}"#;
    let found: Vec<(String, String)> = parse_maven_install(text)
        .expect("parses")
        .into_iter()
        .map(|package| (package.name, package.version))
        .collect();
    let named = |version: &str| ("androidx.test:core".to_owned(), version.to_owned());
    assert_eq!(found, [named("1.4.0"), named("1.5.0")]);
}

#[test]
fn paket_lock_names_the_url_of_an_http_file() {
    let text = "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    FSharp.Core (10.1.201)\n    My.Pkg (1.2.3)\nHTTP\n  remote: https://example.com\n    Other (9.9.9)\n";
    let packages = parse_paket_lock(text).expect("parses");
    let found: Vec<(&str, String)> = packages
        .iter()
        .map(|package| (package.name.as_str(), package.source.to_string()))
        .collect();
    assert_eq!(
        found,
        [
            ("FSharp.Core", "its public registry".to_owned()),
            ("My.Pkg", "its public registry".to_owned()),
            (
                "Other",
                "the URL https://example.com#8de2622bb310571068eab4c59fa405eb".to_owned()
            ),
        ]
    );
}

#[test]
fn paket_http_files_keep_the_address_of_each_file() {
    let source = |remote: &str, place: &str| {
        let text = format!("HTTP\n  remote: {remote}\n    x.zip ({place})\n");
        let packages = parse_paket_lock(&text).expect("parses");
        let sources: Vec<PackageSource> =
            packages.into_iter().map(|package| package.source).collect();
        sources
    };
    for (remote, place, url) in [
        (
            "https://files.example.com",
            "/team-a/x.zip",
            "https://files.example.com/team-a/x.zip",
        ),
        (
            "https://files.example.com/",
            "team-b/x.zip",
            "https://files.example.com/team-b/x.zip",
        ),
        (
            "https://files.example.com",
            "/team_(a)/x.zip?v=(1)",
            "https://files.example.com/team_(a)/x.zip?v=(1)",
        ),
    ] {
        assert_eq!(
            source(remote, place),
            [PackageSource::Url(url.to_owned())],
            "{place}"
        );
    }
}

#[test]
fn a_paket_git_commit_makes_the_query_of_its_remote_irrelevant() {
    let unassessed = |query: &str, commit: &str| {
        let text =
            format!("GIT\n  remote: https://git.example.com/lib.git?{query}\n     ({commit})\n");
        let packages = parse_paket_lock(&text).expect("parses");
        vuln::match_packages(&packages, &[]).1
    };
    let commit = "4f2c1e0b7a9d3c5e8f6a1b2c3d4e5f6a7b8c9d0e";
    let found = unassessed("a=1", commit);
    assert_eq!(found[0].revision.as_deref(), Some(commit));
    assert_eq!(found, unassessed("a=2", commit));
    assert_ne!(unassessed("a=1", "4f2c1e0"), unassessed("a=2", "4f2c1e0"));
}

#[test]
fn paket_lock_ignores_dependency_lines_in_nuget_and_git() {
    let text = "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    Foo (1.0.0)\n      NETStandard.Library (>= 1.6.1) - restriction: >= net45\n      Bar (>= 2.0)\nGIT\n  remote: https://example.com/x.git\n    Baz (abc123)\n      Qux (>= 1.0)\n";
    let packages = parse_paket_lock(text).expect("parses");
    let names: Vec<_> = packages.iter().map(|pkg| pkg.name.as_str()).collect();
    assert_eq!(names, ["Baz", "Foo"]);
}

#[test]
fn paket_lock_git_section_is_incomplete_never_dropped() {
    let text = "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    FSharp.Core (10.1.201)\nGIT\n  remote: https://github.com/example/lib.git\n    Git.Lib (1.0.0)\nHTTP\n  remote: https://example.com\n    Other (9.9.9)\n";
    let packages = parse_paket_lock(text).expect("parses");
    assert_eq!(packages.len(), 3);
    let assessable = packages
        .iter()
        .find(|package| package.name == "FSharp.Core")
        .expect("nuget entry");
    assert_eq!(assessable.source, PackageSource::Registry);
    let (findings, unassessed) = vuln::match_packages(&packages, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    let reasons: Vec<(&str, String)> = unassessed
        .iter()
        .map(|entry| (entry.package.as_str(), entry.reason.to_string()))
        .collect();
    assert_eq!(
        reasons,
        [
            (
                "Git.Lib",
                "comes from the Git repository https://github.com/example/lib.git".to_owned()
            ),
            (
                "Other",
                "comes from the URL https://example.com#8de2622bb310571068eab4c59fa405eb"
                    .to_owned()
            ),
        ]
    );
}

#[test]
fn gemfile_lock_parses_registry_specs_and_skips_dependency_lines() {
    let text = "GEM\n  remote: https://rubygems.org/\n  specs:\n    diff-lcs (1.5.0)\n    rspec (3.13.0)\n      rspec-core (~> 3.13.0)\n      rspec-expectations (~> 3.13.0)\n    rspec-core (3.13.0)\n      rspec-support (~> 3.13.0)\n    rspec-support (3.13.1)\n\nPLATFORMS\n  ruby\n\nDEPENDENCIES\n  rspec (= 3.13.0)\n\nBUNDLED WITH\n   2.5.0\n";
    let packages = parse_gemfile_lock(text).expect("parses");
    assert_eq!(packages.len(), 4);
    let names: Vec<&str> = packages
        .iter()
        .map(|package| package.name.as_str())
        .collect();
    assert_eq!(names, ["diff-lcs", "rspec", "rspec-core", "rspec-support"]);
    assert!(
        packages
            .iter()
            .any(|package| package.name == "rspec" && package.version == "3.13.0")
    );
    assert!(packages.iter().all(|package| package.set == "ruby"));
    assert!(
        packages
            .iter()
            .all(|package| package.source == PackageSource::Registry)
    );
    assert!(
        !packages
            .iter()
            .any(|package| package.name == "rspec-support" && package.version.is_empty())
    );
    assert_eq!(packages[0].version, "1.5.0");
}

#[test]
fn gemfile_lock_keeps_platform_and_prerelease_versions_intact() {
    let text = "GEM\n  remote: https://rubygems.org/\n  specs:\n    nokogiri (1.16.0-x86_64-linux)\n    rspec-support (3.13.1.pre.1)\n";
    let packages = parse_gemfile_lock(text).expect("parses");
    assert_eq!(packages.len(), 2);
    let nokogiri = packages
        .iter()
        .find(|package| package.name == "nokogiri")
        .expect("nokogiri");
    assert_eq!(nokogiri.version, "1.16.0");
    assert_eq!(nokogiri.platform.as_deref(), Some("x86_64-linux"));
    let support = packages
        .iter()
        .find(|package| package.name == "rspec-support")
        .expect("rspec-support");
    assert_eq!(support.version, "3.13.1.pre.1");
}

#[test]
fn gemfile_lock_git_and_path_specs_are_incomplete_never_dropped() {
    let text = "GIT\n  remote: https://github.com/example/lib.git\n  revision: 0123456789abcdef\n  specs:\n    git.lib (1.0.0)\n\nPATH\n  remote: ../local\n  specs:\n    local.gem (0.1.0)\n\nGEM\n  remote: https://rubygems.org/\n  specs:\n    diff-lcs (1.5.0)\n";
    let packages = parse_gemfile_lock(text).expect("parses");
    assert_eq!(packages.len(), 3);
    let (findings, unassessed) = vuln::match_packages(&packages, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    assert_eq!(unassessed.len(), 2);
    assert_eq!(unassessed[0].package, "git.lib");
    assert_eq!(
        unassessed[0].reason.to_string(),
        "comes from the Git repository https://github.com/example/lib.git"
    );
    assert_eq!(unassessed[1].package, "local.gem");
    assert_eq!(
        unassessed[1].reason.to_string(),
        "comes from the directory ../local"
    );
}

#[test]
fn paket_lock_collapses_differently_cased_duplicates_and_keeps_spelling() {
    let text = "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    newtonsoft.json (12.0.1)\nGROUP Test\nNUGET\n  remote: https://api.nuget.org/v3/index.json\n    Newtonsoft.Json (12.0.1)\n    Newtonsoft.Json.Bson (1.0.2)\n";
    let packages = parse_paket_lock(text).expect("parses");
    assert_eq!(packages.len(), 2);
    assert!(
        packages
            .iter()
            .any(|package| package.name == "Newtonsoft.Json.Bson")
    );
}

#[test]
fn uv_lock_rejects_malformed_documents() {
    for text in [
        "not = [toml",
        "[[package]]\nname = \"a\"\nversion = \"1\"\nsource = { registry = \"https://pypi.org/simple\" }\n",
        "version = 1\n",
        "version = 1\n[[package]]\nversion = \"1\"\nsource = { registry = \"https://pypi.org/simple\" }\n",
        "version = 1\n[[package]]\nname = \"a\"\nversion = \"1\"\n",
        "version = 1\n[[package]]\nname = \"a\"\nversion = \"1\"\nsource = { mystery = \"x\" }\n",
    ] {
        drop(parse_uv_lock(text).expect_err(text));
    }
}

#[test]
fn uv_lock_package_without_a_version_is_kept_for_unassessed_reporting() {
    let text = "version = 1\n[[package]]\nname = \"dyn\"\nsource = { registry = \"https://pypi.org/simple\" }\n";
    let packages = parse_uv_lock(text).expect("parses");
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].version, "");
}

#[test]
fn dx_lock_lists_the_versions_of_its_set() {
    let text = r#"{"schema": 1, "packages": [{"name": "zeta", "version": "v1.2.0"}, {"name": "alpha", "version": "v0.1.0"}]}"#;
    for set in ["fpm", "luarocks", "powershell", "zig"] {
        let packages = parse_dx_lock(set, text).expect("parses");
        let pairs: Vec<_> = packages
            .iter()
            .map(|pkg| (pkg.set.as_str(), pkg.name.as_str(), pkg.version.as_str()))
            .collect();
        assert_eq!(pairs, [(set, "alpha", "v0.1.0"), (set, "zeta", "v1.2.0")]);
        for bad in [
            r#"{"packages": [{"name": "a"}]}"#,
            "{}",
            "[dependencies.a]\nversion = \"1\"\n",
        ] {
            let error = parse_dx_lock(set, bad).expect_err(bad);
            assert!(
                error
                    .message()
                    .starts_with(&format!("invalid {set} lock: ")),
                "{error}"
            );
        }
    }
}

#[test]
fn dub_selections_list_versions() {
    let text = r#"{"fileVersion": 1, "versions": {"vibe-d": "0.9.6", "semver": {"version": "0.8.0"}, "near": {"path": "../near"}, "forked": {"version": "0123abc", "repository": "git+https://example.com/forked.git"}}}"#;
    let packages = parse_dub_selections(text).expect("parses");
    let pairs: Vec<_> = packages
        .iter()
        .map(|pkg| {
            (
                pkg.set.as_str(),
                pkg.name.as_str(),
                pkg.version.as_str(),
                pkg.source.clone(),
            )
        })
        .collect();
    assert_eq!(
        pairs,
        [
            (
                "dub",
                "forked",
                "0123abc",
                PackageSource::Git("https://example.com/forked.git".to_owned())
            ),
            (
                "dub",
                "near",
                "",
                PackageSource::Directory("../near".to_owned())
            ),
            ("dub", "semver", "0.8.0", PackageSource::Registry),
            ("dub", "vibe-d", "0.9.6", PackageSource::Registry)
        ]
    );
    for case in ["not json", "{}", r#"{"versions": {"a": 1}}"#] {
        drop(parse_dub_selections(case).expect_err(case));
    }
}

#[test]
fn cpanfile_snapshot_lists_distribution_names_and_versions() {
    let text = "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Text-CSV-2.06\n    pathname: I/IS/ISHIGAKI/Text-CSV-2.06.tar.gz\n    provides:\n      Text::CSV 2.06\n    requirements:\n      perl 5.006001\n  Try-Tiny-v0.31\n    pathname: E/ET/ETHER/Try-Tiny-0.31.tar.gz\n";
    let packages = parse_cpanfile_snapshot(text).expect("parses");
    let found: Vec<(&str, &str)> = packages
        .iter()
        .map(|package| (package.name.as_str(), package.version.as_str()))
        .collect();
    assert_eq!(found, [("Text-CSV", "2.06"), ("Try-Tiny", "v0.31")]);
    assert!(packages.iter().all(|package| package.set == "cpan"));
    for broken in [
        "",
        "# carton snapshot format: version 2.0\nDISTRIBUTIONS\n  A-1\n    pathname: A/A-1.tar.gz\n",
        "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  A-1\n",
    ] {
        drop(parse_cpanfile_snapshot(broken).expect_err(broken));
    }
    let empty = "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n";
    assert_eq!(parse_cpanfile_snapshot(empty), Ok(Vec::new()));
    let unversioned = format!("{empty}  Acme-Thing\n    pathname: A/Acme-Thing.tar.gz\n");
    let error = parse_cpanfile_snapshot(&unversioned).expect_err("no version");
    assert!(error.message().contains("Acme-Thing"), "{error}");
}

#[test]
fn pubspec_lock_lists_every_package_outside_the_sdk() {
    let text = "packages:\n  async:\n    dependency: \"direct main\"\n    description:\n      name: async\n      url: \"https://pub.dev\"\n    source: hosted\n    version: \"2.11.0\"\n  flutter:\n    dependency: \"direct main\"\n    description: flutter\n    source: sdk\n    version: \"0.0.0\"\n  local:\n    dependency: transitive\n    description:\n      path: ../local\n    source: path\n    version: \"1.0.0\"\nsdks:\n  dart: \">=3.0.0 <4.0.0\"\n";
    let packages = parse_pubspec_lock(text).expect("parses");
    assert_eq!(packages.len(), 2);
    assert_eq!(
        packages[1].source,
        PackageSource::Directory("../local".to_owned())
    );
    assert_eq!(packages[0].set, "pub");
    assert_eq!(packages[0].name, "async");
    assert_eq!(packages[0].version, "2.11.0");
    let broken = text.replace("    source: hosted\n", "");
    let error = parse_pubspec_lock(&broken).expect_err("no source");
    assert_eq!(
        error.message(),
        "invalid lock: packages.async: missing field `source` at line 3 column 5"
    );
}

#[test]
fn julia_manifest_lists_packages_and_skips_stdlibs() {
    let text = "manifest_format = \"2.0\"\n[[deps.HTTP]]\nuuid = \"cd3eb016-35fb-5094-929b-558a96fad6f3\"\nversion = \"1.10.4\"\n[[deps.Dates]]\nuuid = \"ade2ca70-3891-5945-98fb-dc099432e06a\"\n[[deps.Foo]]\nuuid = \"00000000-0000-0000-0000-000000000001\"\nversion = \"0.2.0\"\n[[deps.Foo]]\nuuid = \"00000000-0000-0000-0000-000000000002\"\nversion = \"0.1.0\"\n";
    let packages = parse_julia_manifest(text).expect("parses");
    let found: Vec<(&str, &str)> = packages
        .iter()
        .map(|package| (package.name.as_str(), package.version.as_str()))
        .collect();
    assert_eq!(
        found,
        [("Foo", "0.1.0"), ("Foo", "0.2.0"), ("HTTP", "1.10.4")]
    );
    assert!(packages.iter().all(|package| package.set == "julia"));
}

#[test]
fn composer_lock_lists_both_arrays_and_their_branches() {
    let text = r#"{"packages":[{"name":"b/two","version":"v1.2.0"},{"name":"a/one","version":"2.0.0"},{"name":"c/br","version":"dev-main"}],"packages-dev":[{"name":"d/dev","version":"v0.5.1"}]}"#;
    let packages = parse_composer_lock(text).expect("parses");
    let found: Vec<_> = packages
        .iter()
        .map(|package| {
            (
                package.set.as_str(),
                package.name.as_str(),
                package.version.as_str(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("packagist", "a/one", "2.0.0"),
            ("packagist", "b/two", "1.2.0"),
            ("packagist", "c/br", "dev-main"),
            ("packagist", "d/dev", "0.5.1"),
        ]
    );
    for broken in ["[", "[]", "{}"] {
        drop(parse_composer_lock(broken).expect_err(broken));
    }
}

#[test]
fn repeated_entries_collapse_and_same_name_versions_sort() {
    let key = |packages: Vec<LockedPackage>| {
        packages
            .into_iter()
            .map(|package| (package.name, package.version))
            .collect::<Vec<_>>()
    };
    let twice = r#"{"packages":[{"name":"a/one","version":"1.0.0"}],"packages-dev":[{"name":"a/one","version":"v1.0.0"}]}"#;
    assert_eq!(
        key(parse_composer_lock(twice).expect("composer")),
        [("a/one".to_owned(), "1.0.0".to_owned())]
    );
    let rows = r#"{"packages":[{"name":"p","version":"2.0"},{"name":"p","version":"1.0"},{"name":"p","version":"1.0"}]}"#;
    let want = [
        ("p".to_owned(), "1.0".to_owned()),
        ("p".to_owned(), "2.0".to_owned()),
    ];
    assert_eq!(key(parse_dx_lock("fpm", rows).expect("fpm")), want);
}

#[test]
fn text_locks_ignore_a_leading_byte_order_mark() {
    let bom = "\u{feff}";
    let gem = "GEM\n  remote: https://rubygems.org/\n  specs:\n    rspec (3.13.0)\n";
    let paket = "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    My.Pkg (1.2.3)\n";
    let cabal = "constraints: any.base ==4.18.0.0\n";
    let cpan = "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Foo-Bar-1.23\n    pathname: X/Foo-Bar-1.23.tar.gz\n";
    let json = "{\"packages\": [], \"packages-dev\": []}";
    assert_eq!(
        parse_gemfile_lock(&format!("{bom}{gem}")).expect("gem"),
        parse_gemfile_lock(gem).expect("gem")
    );
    assert_eq!(
        parse_paket_lock(&format!("{bom}{paket}")).expect("paket"),
        parse_paket_lock(paket).expect("paket")
    );
    assert_eq!(
        parse_cabal_freeze(&format!("{bom}{cabal}")).expect("cabal"),
        parse_cabal_freeze(cabal).expect("cabal")
    );
    assert_eq!(
        parse_cpanfile_snapshot(&format!("{bom}{cpan}")).expect("cpan"),
        parse_cpanfile_snapshot(cpan).expect("cpan")
    );
    assert_eq!(
        parse_composer_lock(&format!("{bom}{json}")).expect("composer"),
        parse_composer_lock(json).expect("composer")
    );
}

#[test]
fn a_package_is_public_only_when_its_registry_is_the_public_one() {
    let cargo = |url: &str| {
        parse_cargo_lock(&format!(
            "[[package]]\nname = \"a\"\nversion = \"1.0.0\"\nsource = \"{url}\"\n"
        ))
    };
    let pub_dev = |url: &str| {
        parse_pubspec_lock(&format!(
            "packages:\n  a:\n    dependency: transitive\n    description:\n      name: a\n      url: \"{url}\"\n    source: hosted\n    version: \"1.0.0\"\n"
        ))
    };
    let nuget = |url: &str| parse_paket_lock(&format!("NUGET\n  remote: {url}\n    a (1.0.0)\n"));
    let ruby =
        |url: &str| parse_gemfile_lock(&format!("GEM\n  remote: {url}\n  specs:\n    a (1.0.0)\n"));
    let public = PackageSource::Registry;
    for (found, wanted) in [
        (
            cargo("registry+https://github.com/rust-lang/crates.io-index"),
            public.clone(),
        ),
        (cargo("sparse+https://index.crates.io/"), public.clone()),
        (
            cargo("sparse+https://crates.example.com/own/"),
            private("https://crates.example.com/own/"),
        ),
        (
            cargo("registry+https://github.com/example/index"),
            private("https://github.com/example/index"),
        ),
        (pub_dev("https://pub.dev"), public.clone()),
        (pub_dev("https://pub.dartlang.org"), public.clone()),
        (
            pub_dev("https://pub.example.com"),
            private("https://pub.example.com"),
        ),
        (nuget("https://api.nuget.org/v3/index.json"), public.clone()),
        (nuget("https://www.nuget.org/api/v2"), public.clone()),
        (
            nuget("https://nuget.example.com/v3/index.json"),
            private("https://nuget.example.com/v3/index.json"),
        ),
        (nuget("./packages"), private("./packages")),
        (ruby("https://rubygems.org/"), public),
        (
            ruby("https://gems.example.com/"),
            private("https://gems.example.com/"),
        ),
        (
            ruby("https://rubygems.org.example.com/"),
            private("https://rubygems.org.example.com/"),
        ),
    ] {
        assert_eq!(sources_of(found), [wanted]);
    }
}

fn sources_of(found: Result<Vec<LockedPackage>, DxError>) -> Vec<PackageSource> {
    found
        .expect("lock")
        .into_iter()
        .map(|package| package.source)
        .collect()
}

fn private(url: &str) -> PackageSource {
    PackageSource::PrivateRegistry(url.to_owned())
}

#[test]
fn a_gem_names_every_remote_of_its_section() {
    let gem = |remotes: &[&str]| {
        let listed: String = remotes
            .iter()
            .flat_map(|url| ["  remote: ", url, "\n"])
            .collect();
        sources_of(parse_gemfile_lock(&format!(
            "GEM\n{listed}  specs:\n    a (1.0.0)\n"
        )))
    };
    let (one, two) = ("https://a.example.com/", "https://b.example.com/");
    let public = "https://rubygems.org/";
    assert_eq!(gem(&[public]), [PackageSource::Registry]);
    assert_eq!(
        gem(&[one, two, public]),
        [private(one), private(two), PackageSource::Registry]
    );
    assert_eq!(gem(&[]), [PackageSource::UnnamedRegistry]);
}

#[test]
fn a_maven_artifact_comes_from_each_repository_that_lists_it() {
    let own = "https://maven.example.com/own/";
    let central = "https://repo1.maven.org/maven2/";
    let google = "https://maven.google.com/";
    let maven = |repositories: &str| {
        sources_of(parse_maven_install(&format!(
            r#"{{"artifacts": {{"g:a": {{"version": "1.0"}}}}{repositories}}}"#
        )))
    };
    let listed = |entries: &[(&str, &str)]| {
        let entries: Vec<String> = entries
            .iter()
            .map(|&(url, artifact)| format!(r#""{url}": ["{artifact}"]"#))
            .collect();
        maven(&format!(r#", "repositories": {{{}}}"#, entries.join(", ")))
    };
    for (found, want) in [
        (listed(&[(central, "g:a")]), vec![PackageSource::Registry]),
        (listed(&[(google, "g:a")]), vec![PackageSource::Registry]),
        (listed(&[(own, "g:a")]), vec![private(own)]),
        (
            listed(&[(own, "g:a:jar:linux"), (central, "g:a")]),
            vec![private(own), PackageSource::Registry],
        ),
        (
            listed(&[(own, "g:other"), (central, "g:a")]),
            vec![PackageSource::Registry],
        ),
        (
            listed(&[(central, "g:a-other")]),
            vec![PackageSource::UnnamedRegistry],
        ),
        (maven(""), vec![PackageSource::UnnamedRegistry]),
    ] {
        assert_eq!(found, want);
    }
    for broken in ["[]", r#"{"u": "g:a"}"#, r#"{"u": [1]}"#] {
        let text = format!(r#"{{"artifacts": {{}}, "repositories": {broken}}}"#);
        let error = parse_maven_install(&text).expect_err(broken);
        assert!(error.message().contains("repositories"), "{error}");
    }
}

#[test]
fn a_composer_package_comes_from_the_repository_that_it_reports_to() {
    let zip = "https://composer.example.com/dist/a.zip";
    let github = r#""source": {"type": "git", "url": "https://github.com/o/a.git", "reference": "abc"}, "dist": {"type": "zip", "url": "https://api.github.com/repos/o/a/zipball/abc"}"#;
    for (fields, want) in [
        (
            format!(r#""notification-url": "https://packagist.org/downloads/", {github}"#),
            PackageSource::Registry,
        ),
        (
            format!(r#""notification-url": "https://composer.example.com/downloads/", {github}"#),
            private("https://composer.example.com/downloads/"),
        ),
        (
            github.to_owned(),
            PackageSource::Git("https://github.com/o/a.git".to_owned()),
        ),
        (
            format!(
                r#""source": {{"url": "https://git.example.com/a.git"}}, "dist": {{"type": "zip", "url": "{zip}"}}"#
            ),
            private(zip),
        ),
        (
            r#""type": "metapackage""#.to_owned(),
            PackageSource::UnnamedRegistry,
        ),
    ] {
        let text = format!(r#"{{"packages": [{{"name": "o/a", "version": "1.0.0", {fields}}}]}}"#);
        assert_eq!(sources_of(parse_composer_lock(&text)), [want], "{text}");
    }
}

#[test]
fn a_julia_package_comes_from_each_registry_of_its_entry() {
    let own = "https://git.example.com/own.git";
    let julia = |format: &str, fields: &str| {
        sources_of(parse_julia_manifest(&format!(
            "manifest_format = \"{format}\"\n[[deps.A]]\n{fields}uuid = \"u1\"\nversion = \"1.0.0\"\n[registries.General]\nurl = \"https://github.com/JuliaRegistries/General.git\"\n[registries.Own]\nurl = \"{own}\"\n"
        )))
    };
    let tree = "git-tree-sha1 = \"abc\"\n";
    for (format, registries, want) in [
        ("2.1", "\"General\"", vec![PackageSource::Registry]),
        ("2.1", "\"Own\"", vec![private(own)]),
        (
            "2.1",
            "[\"General\", \"Own\"]",
            vec![private(own), PackageSource::Registry],
        ),
        ("2.1", "\"Lost\"", vec![PackageSource::UnnamedRegistry]),
    ] {
        let fields = format!("{tree}registries = {registries}\n");
        assert_eq!(julia(format, &fields), want, "{registries}");
    }
    assert_eq!(julia("2.0", tree), [PackageSource::UnnamedRegistry]);
    assert_eq!(julia("2.1", ""), [PackageSource::Registry]);
}

#[test]
fn a_hex_package_comes_from_the_host_of_each_archive() {
    let own = "https://hex.example.com/tarballs/a-1.0.0.tar";
    let public = "https://repo.hex.pm/tarballs/a-1.0.0.tar";
    let hex = |archives: &str| {
        let text = format!(r#"{{"packages": [{{"name": "a", "version": "1.0.0"{archives}}}]}}"#);
        sources_of(parse_hex_lock(&text))
    };
    let listed = |urls: &[&str]| hex(&format!(r#", "archives": [{{"urls": {urls:?}}}]"#));
    assert_eq!(listed(&[public]), [PackageSource::Registry]);
    assert_eq!(listed(&[own]), [private(own)]);
    assert_eq!(
        listed(&[public, own]),
        [private(own), PackageSource::Registry]
    );
    assert_eq!(hex(""), [PackageSource::UnnamedRegistry]);
}

#[test]
fn a_swift_package_from_a_registry_or_a_private_host_is_not_a_public_release() {
    let swift = |kind: &str, location: &str, state: &str| {
        let text = format!(
            r#"{{"pins": [{{"identity": "own.a", "kind": "{kind}", "location": "{location}", "state": {{{state}"version": "1.0.0"}}}}], "version": 2}}"#
        );
        let packages = parse_package_resolved(&text).expect("lock");
        assert_eq!(packages.len(), 1, "{text}");
        (packages[0].name.clone(), packages[0].source.clone())
    };
    let revision = r#""revision": "abc", "#;
    let remote = "remoteSourceControl";
    let own = "https://git.example.com/made-up/a.git";
    assert_eq!(
        swift(remote, "https://github.com/o/a.git", revision),
        ("github.com/o/a".to_owned(), PackageSource::Registry)
    );
    assert_eq!(
        swift(remote, own, revision),
        ("own.a".to_owned(), PackageSource::Git(own.to_owned()))
    );
    assert_eq!(
        swift("registry", "", ""),
        ("own.a".to_owned(), PackageSource::UnnamedRegistry)
    );
}
