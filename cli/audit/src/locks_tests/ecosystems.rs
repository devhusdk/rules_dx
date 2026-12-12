use crate::locks::{
    cargo_lock_graph, package_lock_name, parse_cabal_freeze, parse_cargo_lock, parse_composer_lock,
    parse_cpanfile_snapshot, parse_dub_selections, parse_fpm_lock, parse_gemfile_lock,
    parse_hex_lock, parse_julia_manifest, parse_luarocks_lock, parse_maven_install,
    parse_paket_lock, parse_psgallery_lock, parse_pubspec_lock, parse_uv_lock, split_paket_line,
    split_pnpm_key, split_pnpm_scoped_fallback, split_pnpm_unscoped_fallback,
};
use crate::vuln;
use crate::vuln::LockedPackage;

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
    let flags: Vec<(&str, bool, bool)> = packages
        .iter()
        .map(|package| (package.name.as_str(), package.is_git, package.is_private))
        .collect();
    assert_eq!(
        flags,
        vec![
            ("direct", false, true),
            ("django", false, false),
            ("gitdep", true, false),
            ("internal", false, true),
            ("localdir", false, true),
            ("sqlparse", false, false),
            ("vendored", false, true),
        ]
    );
}

#[test]
fn lock_fallback_parsers_match_normal_paths() {
    for (path, expected) in [
        ("node_modules/outer/deep", Some("deep")),
        ("node_modules/outer/", None),
        ("node_modules/@scope/deep/name", Some("name")),
        ("node_modules/@scope/deep/", None),
    ] {
        assert_eq!(package_lock_name(path).as_deref(), expected, "{path}");
    }
    for key in [
        "@scope/demo@1.0.0",
        "@scope/demo@",
        "@scope/demo",
        "@scope/demo@1.0.0-beta",
    ] {
        assert_eq!(
            split_pnpm_scoped_fallback(key),
            split_pnpm_key(key),
            "{key}"
        );
    }
    for key in ["demo@1.0.0", "demo@", "demo", "@", "demo@1.0.0-beta"] {
        assert_eq!(
            split_pnpm_unscoped_fallback(key),
            split_pnpm_key(key),
            "{key}"
        );
    }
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
    assert!(!serde.is_git && !serde.is_private);
    let git = packages
        .iter()
        .find(|package| package.name == "git-dep")
        .expect("git");
    assert!(git.is_git);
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
    assert!(!sparse.is_git && !sparse.is_private);
    assert!(!packages.iter().any(|package| package.name == "path-dep"));
    assert!(
        !packages
            .iter()
            .any(|package| package.name == "workspace-member")
    );
}

#[test]
fn cargo_lock_graph_keeps_dependencies_and_members() {
    let text = r#"
version = 3

[[package]]
name = "app"
version = "0.1.0"
dependencies = [
 "tokio",
 "windows-sys 0.52.0",
]

[[package]]
name = "tokio"
version = "1.40.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "e2b070231665d27ad9ec9b8df639893f46727666c6767db40317fbe920a5d998"
dependencies = [
 "windows-sys 0.59.0",
]

[[package]]
name = "windows-sys"
version = "0.52.0"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "windows-sys"
version = "0.59.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#;
    let graph = cargo_lock_graph(text).expect("parses");
    let names: Vec<(&str, &str)> = graph
        .iter()
        .map(|entry| (entry.name.as_str(), entry.version.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("app", "0.1.0"),
            ("tokio", "1.40.0"),
            ("windows-sys", "0.52.0"),
            ("windows-sys", "0.59.0"),
        ]
    );
    assert_eq!(graph[0].source, None);
    assert_eq!(
        graph[0].dependencies,
        [
            ("tokio".to_owned(), "1.40.0".to_owned()),
            ("windows-sys".to_owned(), "0.52.0".to_owned()),
        ]
    );
    assert_eq!(
        graph[1].checksum.as_deref(),
        Some("e2b070231665d27ad9ec9b8df639893f46727666c6767db40317fbe920a5d998")
    );
    assert_eq!(
        graph[1].source.as_deref(),
        Some("registry+https://github.com/rust-lang/crates.io-index")
    );
    assert_eq!(
        graph[1].dependencies,
        [("windows-sys".to_owned(), "0.59.0".to_owned())]
    );
    drop(cargo_lock_graph("version = 4\n").unwrap_err());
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
fn paket_lock_parses_nuget_section_only() {
    let text = "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    FSharp.Core (10.1.201)\n    My.Pkg (1.2.3)\nHTTP\n  remote: https://example.com\n    Other (9.9.9)\n";
    let packages = parse_paket_lock(text).expect("parses");
    assert_eq!(packages.len(), 2);
    assert!(packages.iter().any(|package| package.name == "FSharp.Core"));
    assert!(!packages.iter().any(|package| package.name == "Other"));
    assert!(packages.iter().all(|package| !package.is_git));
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
    assert_eq!(packages.len(), 2);
    let assessable = packages
        .iter()
        .find(|package| package.name == "FSharp.Core")
        .expect("nuget entry");
    assert!(!assessable.is_git);
    let git = packages
        .iter()
        .find(|package| package.name == "Git.Lib")
        .expect("git entry");
    assert!(git.is_git);
    assert!(!packages.iter().any(|package| package.name == "Other"));
    let (findings, unassessed) = vuln::match_packages(&packages, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    assert_eq!(unassessed.len(), 1);
    assert_eq!(unassessed[0].package, "Git.Lib");
    assert_eq!(unassessed[0].reason, vuln::REASON_GIT);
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
            .all(|package| !package.is_git && !package.is_private)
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
    let git = packages
        .iter()
        .find(|package| package.name == "git.lib")
        .expect("git entry");
    assert!(git.is_git);
    let local = packages
        .iter()
        .find(|package| package.name == "local.gem")
        .expect("path entry");
    assert!(local.is_private);
    let (findings, unassessed) = vuln::match_packages(&packages, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    assert_eq!(unassessed.len(), 2);
    assert_eq!(unassessed[0].package, "git.lib");
    assert_eq!(unassessed[0].reason, vuln::REASON_GIT);
    assert_eq!(unassessed[1].package, "local.gem");
    assert_eq!(unassessed[1].reason, vuln::REASON_PRIVATE);
}

#[test]
fn gemfile_lock_missing_gem_section_fails_closed() {
    drop(parse_gemfile_lock("pnpm-lock.yaml:\n  lockfileVersion: 9\n").unwrap_err());
    drop(parse_gemfile_lock("").unwrap_err());
    drop(parse_gemfile_lock("PLATFORMS\n  ruby\n").unwrap_err());
    drop(parse_gemfile_lock("GEM\n  remote: https://rubygems.org/\n").unwrap());
}

#[test]
fn psgallery_lock_parses_every_locked_package_as_a_powershell_package() {
    let text = "{\n  \"schema\": 1,\n  \"packages\": [\n    {\"name\": \"Pester\", \"version\": \"5.7.1\"},\n    {\"name\": \"PSScriptAnalyzer\", \"version\": \"1.25.0\"}\n  ]\n}\n";
    let packages = parse_psgallery_lock(text).expect("parses");
    assert_eq!(
        packages
            .iter()
            .map(|package| (package.name.as_str(), package.version.as_str()))
            .collect::<Vec<_>>(),
        vec![("PSScriptAnalyzer", "1.25.0"), ("Pester", "5.7.1")]
    );
    assert!(
        packages
            .iter()
            .all(|package| package.set == "powershell" && !package.is_git && !package.is_private)
    );
}

#[test]
fn psgallery_lock_missing_packages_or_versions_fails_closed() {
    drop(parse_psgallery_lock("{\"schema\": 1}").unwrap_err());
    drop(parse_psgallery_lock("{\"packages\": {}}").unwrap_err());
    drop(parse_psgallery_lock("lockfileVersion: 9").unwrap_err());
    drop(parse_psgallery_lock("").unwrap_err());
    drop(parse_psgallery_lock("{\"packages\": [{\"name\": \"Pester\"}]}").unwrap_err());
    drop(
        parse_psgallery_lock("{\"packages\": [{\"name\": \"Pester\", \"version\": \"\"}]}")
            .unwrap_err(),
    );
    assert_eq!(
        parse_psgallery_lock("{\"packages\": []}").expect("an empty lock is valid"),
        Vec::<LockedPackage>::new()
    );
}

#[test]
fn regex_paket_line_keeps_greedy_paren_and_remote_guard() {
    assert_eq!(
        split_paket_line("My.Pkg (1.2.3)"),
        Some(("My.Pkg".to_owned(), "1.2.3".to_owned()))
    );
    assert_eq!(
        split_paket_line("My.Pkg (1.2.3) extra"),
        Some(("My.Pkg".to_owned(), "1.2.3".to_owned()))
    );
    assert!(split_paket_line("remote: foo (1.2.3)").is_none());
    assert!(split_paket_line("no-parens-here").is_none());
    for (line, expected) in [
        ("Demo (1.0.0)", Some(("Demo", "1.0.0"))),
        ("Demo (1.0.0) remote", Some(("Demo", "1.0.0"))),
        ("Demo (1.0.0) (2.0.0)", Some(("Demo (1.0.0)", "2.0.0"))),
        ("Demo ()", None),
        ("(1.0.0)", None),
        ("Demo )1.0.0(", None),
        ("Demo", None),
        ("remote: foo (1.0.0)", None),
        ("remote (1.0.0)", None),
        ("remote:foo (1.0.0)", None),
        ("Demo remote (1.0.0)", None),
        ("Demo remote: (1.0.0)", None),
    ] {
        assert_eq!(
            split_paket_line(line),
            expected.map(|(name, version)| (name.to_owned(), version.to_owned())),
            "{line}"
        );
    }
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
fn fpm_lock_lists_dependency_versions() {
    let text = r#"{"schema": 1, "packages": [{"name": "zeta", "version": "v1.2.0"}, {"name": "alpha", "version": "v0.1.0"}]}"#;
    let packages = parse_fpm_lock(text).expect("parses");
    let pairs: Vec<_> = packages
        .iter()
        .map(|pkg| (pkg.set.as_str(), pkg.name.as_str(), pkg.version.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [("fpm", "alpha", "v0.1.0"), ("fpm", "zeta", "v1.2.0")]
    );
    drop(parse_fpm_lock(r#"{"packages": [{"name": "a"}]}"#).unwrap_err());
    drop(parse_fpm_lock("[dependencies.a]\nversion = \"1\"\n").unwrap_err());
}

#[test]
fn dub_selections_list_versions() {
    let text =
        r#"{"fileVersion": 1, "versions": {"vibe-d": "0.9.6", "semver": {"version": "0.8.0"}}}"#;
    let packages = parse_dub_selections(text).expect("parses");
    let pairs: Vec<_> = packages
        .iter()
        .map(|pkg| (pkg.set.as_str(), pkg.name.as_str(), pkg.version.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [("dub", "semver", "0.8.0"), ("dub", "vibe-d", "0.9.6")]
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
    drop(parse_cpanfile_snapshot("").unwrap_err());
}

#[test]
fn cpanfile_snapshot_rejects_a_distribution_without_a_version() {
    for entry in ["Acme-\u{dc}ber", "Acme-\u{dc}", "-1.0"] {
        let error = parse_cpanfile_snapshot(&format!("DISTRIBUTIONS\n  {entry}\n"))
            .expect_err("no version");
        assert_eq!(
            error.message(),
            format!("invalid lock distribution: {entry}")
        );
    }
}

#[test]
fn pubspec_lock_lists_hosted_packages() {
    let text = "packages:\n  async:\n    dependency: \"direct main\"\n    description:\n      name: async\n      url: \"https://pub.dev\"\n    source: hosted\n    version: \"2.11.0\"\n  flutter:\n    dependency: \"direct main\"\n    description: flutter\n    source: sdk\n    version: \"0.0.0\"\n  local:\n    dependency: transitive\n    description:\n      path: ../local\n    source: path\n    version: \"1.0.0\"\nsdks:\n  dart: \">=3.0.0 <4.0.0\"\n";
    let packages = parse_pubspec_lock(text).expect("parses");
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].set, "pub");
    assert_eq!(packages[0].name, "async");
    assert_eq!(packages[0].version, "2.11.0");
    drop(parse_pubspec_lock("sdks: {}\n").unwrap_err());
}

#[test]
fn julia_manifest_lists_packages_and_skips_stdlibs() {
    let text = "manifest_format = \"2.0\"\n[[deps.HTTP]]\nuuid = \"cd3eb016-35fb-5094-929b-558a96fad6f3\"\nversion = \"1.10.4\"\n[[deps.Dates]]\nuuid = \"ade2ca70-3891-5945-98fb-dc099432e06a\"\n[[deps.Foo]]\nversion = \"0.2.0\"\n[[deps.Foo]]\nversion = \"0.1.0\"\n";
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
fn julia_manifest_format_one_is_refused() {
    let error = parse_julia_manifest("[[HTTP]]\nversion = \"1.10.4\"\n").unwrap_err();
    assert!(error.message().contains("format 1.0"), "{error}");
}

#[test]
fn hex_lock_lists_packages() {
    let text = r#"{"ecosystem":"hex","packages":[{"name":"plug","version":"1.15.0"},{"name":"jason","version":"1.4.1"}]}"#;
    let packages = parse_hex_lock(text).expect("parses");
    let found: Vec<_> = packages
        .iter()
        .map(|pkg| (pkg.name.as_str(), pkg.version.as_str()))
        .collect();
    assert_eq!(found, [("jason", "1.4.1"), ("plug", "1.15.0")]);
    assert!(packages.iter().all(|package| package.set == "hex"));
}

#[test]
fn hex_lock_rejects_malformed_text() {
    drop(parse_hex_lock(r#"{"packages": [{"name": "a"}]}"#).unwrap_err());
    drop(parse_hex_lock("%{}").unwrap_err());
    drop(parse_hex_lock("{}").unwrap_err());
}

#[test]
fn composer_lock_lists_both_arrays_and_skips_branches() {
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
            ("packagist", "d/dev", "0.5.1"),
        ]
    );
    drop(parse_composer_lock("[").unwrap_err());
}

#[test]
fn luarocks_lock_reads_the_packages() {
    let text = r#"{"schema":1,"ecosystem":"luarocks","packages":[
        {"name":"lua-cjson","version":"2.1.0.10-1"},
        {"name":"inspect","version":"3.1.3-0"}]}"#;
    let found: Vec<_> = parse_luarocks_lock(text)
        .expect("parses")
        .iter()
        .map(|package| {
            (
                package.set.clone(),
                package.name.clone(),
                package.version.clone(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (
                "luarocks".to_owned(),
                "inspect".to_owned(),
                "3.1.3-0".to_owned()
            ),
            (
                "luarocks".to_owned(),
                "lua-cjson".to_owned(),
                "2.1.0.10-1".to_owned()
            ),
        ]
    );
}

#[test]
fn luarocks_lock_accepts_no_packages_and_rejects_malformed_input() {
    assert_eq!(
        parse_luarocks_lock(r#"{"packages":[]}"#).expect("parses"),
        Vec::<LockedPackage>::new()
    );
    for bad in [
        "",
        "[",
        "{}",
        r#"{"packages":{}}"#,
        r#"{"packages":[{"name":"inspect"}]}"#,
        r#"{"packages":[{"name":"","version":"1-0"}]}"#,
    ] {
        drop(parse_luarocks_lock(bad).expect_err(bad));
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
    assert_eq!(key(parse_fpm_lock(rows).expect("fpm")), want);
    assert_eq!(key(parse_psgallery_lock(rows).expect("psgallery")), want);
    assert_eq!(key(parse_luarocks_lock(rows).expect("luarocks")), want);
}

#[test]
fn text_locks_ignore_a_leading_byte_order_mark() {
    let bom = "\u{feff}";
    let gem = "GEM\n  remote: https://rubygems.org/\n  specs:\n    rspec (3.13.0)\n";
    let paket = "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    My.Pkg (1.2.3)\n";
    let cabal = "constraints: any.base ==4.18.0.0\n";
    let cpan = "DISTRIBUTIONS\n  Foo-Bar-1.23\n    pathname: X/Foo-Bar-1.23.tar.gz\n";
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
