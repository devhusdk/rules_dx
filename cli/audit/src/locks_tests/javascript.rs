use crate::locks::{
    is_npm_git_reference, npm_licenses, parse_package_lock, parse_pnpm_lock, parse_yarn_lock,
    split_pnpm_key,
};
use crate::vuln;
use crate::vuln::LockedPackage;

#[test]
fn pnpm_git_resolution_forms_are_never_assessed_as_registry_packages() {
    for resolution in [
        "{type: git}",
        "{commit: deadbeef}",
        "{repo: 'github:owner/repo'}",
        "{tarball: 'https://codeload.github.com/owner/repo/tar.gz/v1'}",
    ] {
        let text = format!(
            "lockfileVersion: '9.0'\npackages:\n  demo@1.0.0:\n    resolution: {resolution}\n"
        );
        let packages = parse_pnpm_lock(&text).expect("pnpm");
        assert_eq!(packages.len(), 1);
        assert!(packages[0].is_git, "{resolution}");
    }
    let packages = parse_pnpm_lock("lockfileVersion: '9.0'\npackages:\n  'local@file:../local': {}\n  'linked@link:../local': {}\n  'registry@1.0.0': {}\n").expect("pnpm");
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].name, "registry");
    for bad in ["42: {}", "'demo@': {}", "'': {}"] {
        let text = format!("packages:\n  {bad}\n  'registry@1.0.0': {{}}\n");
        drop(parse_pnpm_lock(&text).expect_err(bad));
    }
}

fn pnpm_pairs(text: &str) -> Vec<(String, String)> {
    parse_pnpm_lock(text)
        .expect("parses")
        .into_iter()
        .map(|pkg| (pkg.name, pkg.version))
        .collect()
}

fn pair(name: &str, version: &str) -> (String, String) {
    (name.to_owned(), version.to_owned())
}

#[test]
fn pnpm_unresolvable_keys_fail_closed_and_name_the_key() {
    for (text, key) in [
        ("lockfileVersion: '9.0'\npackages:\n  react: {}\n", "react"),
        (
            "lockfileVersion: '9.0'\npackages:\n  github.com/o/r/sha: {}\n",
            "github.com/o/r/sha",
        ),
    ] {
        let error = parse_pnpm_lock(text).expect_err(key);
        assert!(error.message().contains(key), "{error}");
    }
    drop(parse_pnpm_lock("lockfileVersion: abc\npackages:\n  react@1.0.0: {}\n").unwrap_err());
}

#[test]
fn pnpm_unsupported_lockfile_versions_name_the_supported_one() {
    for header in [
        "lockfileVersion: 5.4",
        "lockfileVersion: '6.0'",
        "lockfileVersion: '9.0'\n---\nlockfileVersion: 6.0",
        "importers: {}",
    ] {
        let text = format!(
            "{header}\npackages:\n  react@18.2.0:\n    resolution: {{integrity: sha512-a}}\n"
        );
        let error = parse_pnpm_lock(&text).expect_err(header);
        assert!(error.message().contains("lockfileVersion 9.0"), "{error}");
    }
}

#[test]
fn pnpm_multi_document_lock_reads_every_document() {
    let text = "---\nlockfileVersion: '9.0'\npackages:\n  pnpm-bin@1.0.0:\n    resolution: {integrity: sha512-a}\n---\nlockfileVersion: '9.0'\npackages:\n  'react@18.2.0':\n    resolution: {integrity: sha512-b}\n";
    assert_eq!(
        pnpm_pairs(text),
        vec![pair("pnpm-bin", "1.0.0"), pair("react", "18.2.0")]
    );
}

#[test]
fn npm_lock_shapes_keep_registry_and_git_entries_but_skip_workspace_links() {
    let packages = parse_package_lock(
        r#"{
        "lockfileVersion": 3,
        "packages": {
            "": {"version":"1.0.0"},
            "node_modules/": {},
            "node_modules/@broken": {},
            "node_modules/link": {"link":true,"version":"1.0.0"},
            "node_modules/missing-version": {},
            "node_modules/local": {"version":"file:../local"},
            "node_modules/linked": {"version":"link:../local"},
            "node_modules/local-resolved": {"version":"1.0.0","resolved":"file:../local"},
            "node_modules/@scope/demo": {"version":"1.0.0"},
            "node_modules/git-demo": {"version":"1.0.0","from":"github:owner/repo"}
        }
    }"#,
    )
    .expect("npm lock");
    assert_eq!(
        packages
            .iter()
            .map(|pkg| (pkg.name.as_str(), pkg.version.as_str(), pkg.is_git))
            .collect::<Vec<_>>(),
        vec![("@scope/demo", "1.0.0", false), ("git-demo", "1.0.0", true)]
    );
    drop(parse_package_lock("[]").unwrap_err());
    drop(parse_package_lock("{").unwrap_err());
}

#[test]
fn yarn_lock_handles_stanza_boundaries_and_workspace_protocols() {
    let packages = parse_yarn_lock("# yarn lock\n  orphan \"ignored\"\n\nempty@1:\n  resolved \"https://example.com\"\n\nlocal@1:\n  version \"file:../local\"\nlinked@1:\n  version link:../linked\nportal@1:\n  version portal:../portal\nresolved-local@1:\n  version 1.0.0\n  resolved file:../local\nresolved-link@1:\n  version 1.0.0\n  resolved link:../local\nresolved-portal@1:\n  version 1.0.0\n  resolved portal:../local\n\"@scope/demo@^1.0.0\", \"@scope/demo@~1.0.0\":\n  version: \"1.2.0\"\n  resolved \"https://registry.npmjs.org/demo.tgz\"\n# flush\nmissing@1:\n  version \"\"\n  resolved\nregistry:\n  version 2.0.0 # pinned\n  resolved https://registry.npmjs.org/registry.tgz\n").expect("yarn");
    assert_eq!(
        packages
            .iter()
            .map(|pkg| (pkg.name.as_str(), pkg.version.as_str()))
            .collect::<Vec<_>>(),
        vec![("@scope/demo", "1.2.0"), ("registry", "2.0.0")]
    );
    assert!(packages.iter().all(|pkg| !pkg.is_git));
}

#[test]
fn pnpm_documents_reject_scalars_and_nonmapping_packages() {
    for invalid in [
        "42\n",
        "[one, two]\n",
        "packages: [one, two]\n",
        "packages: [\n",
    ] {
        drop(parse_pnpm_lock(invalid).expect_err(invalid));
    }
    for empty in [
        "",
        " \n",
        "null\n",
        "---\nnull\n...\n",
        "lockfileVersion: '9.0'\npackages: null\n",
    ] {
        assert!(
            parse_pnpm_lock(empty).expect("empty lock").is_empty(),
            "{empty}"
        );
    }
}

#[test]
fn pnpm_lock_handles_quoted_bare_scoped_peer_and_link_keys() {
    let text = "lockfileVersion: '9.0'\npackages:\n  'react@18.2.0':\n    resolution: {integrity: sha512-abc}\n  \"lodash@4.17.21\":\n    resolution: {integrity: sha512-def}\n  acorn@8.18.0:\n    resolution: {integrity: sha512-ghi}\n  '@babel/core@7.29.7':\n    resolution: {integrity: sha512-jkl}\n  'jest@30.2.0(@types/node@22.20.2)':\n    resolution: {integrity: sha512-mno}\n  'my-workspace@link:.':\n    resolution: {directory: .}\n  some-pkg@link:../some-pkg:\n    resolution: {directory: ../some-pkg}\n";
    let packages = parse_pnpm_lock(text).expect("parses");
    assert!(
        packages
            .iter()
            .any(|package| package.name == "react" && package.version == "18.2.0")
    );
    assert!(
        packages
            .iter()
            .any(|package| package.name == "lodash" && package.version == "4.17.21")
    );
    assert!(
        packages
            .iter()
            .any(|package| package.name == "acorn" && package.version == "8.18.0")
    );
    assert!(
        packages
            .iter()
            .any(|package| package.name == "@babel/core" && package.version == "7.29.7")
    );
    assert!(
        packages
            .iter()
            .any(|package| package.name == "jest" && package.version == "30.2.0")
    );
    assert!(!packages.iter().any(|package| package.name.contains("link")));
    assert!(
        !packages
            .iter()
            .any(|package| package.version.contains("link:"))
    );
    assert_eq!(packages.len(), 5);
}

#[test]
fn pnpm_lock_missing_packages_is_empty_and_invalid_fails() {
    let missing = "lockfileVersion: '9.0'\nimporters:\n  .:\n    specifier: 1.0.0\n";
    let packages = parse_pnpm_lock(missing).expect("missing packages is empty");
    assert_eq!(packages, Vec::<LockedPackage>::new());
    let empty_packages = "lockfileVersion: '9.0'\npackages: {}\n";
    let packages_2 = parse_pnpm_lock(empty_packages).expect("empty packages is empty");
    assert_eq!(packages_2, Vec::<LockedPackage>::new());
    drop(parse_pnpm_lock("lockfileVersion: '9.0'\npackages: [unclosed").unwrap_err());
    drop(parse_pnpm_lock("lockfileVersion: '9.0'\npackages: ['a', 'b']").unwrap_err());
}

#[test]
fn pnpm_lock_git_resolutions_are_incomplete_never_dropped() {
    let text = "lockfileVersion: '9.0'\npackages:\n  'react@18.2.0':\n    resolution: {integrity: sha512-abc}\n  'git-dep@github:user/repo#abc123':\n    resolution: {repo: 'https://github.com/user/repo.git', commit: abc123}\n  'typed-dep@0.0.0':\n    resolution: {type: git, repo: 'https://github.com/user/typed.git', commit: def456}\n  'tarball-git@https://codeload.github.com/user/repo/tar.gz#abc':\n    resolution: {tarball: 'https://codeload.github.com/user/repo/tar.gz#abc'}\n  'local@file:../local':\n    resolution: {directory: ../local}\n";
    let packages = parse_pnpm_lock(text).expect("parses");
    assert!(
        packages
            .iter()
            .any(|package| package.name == "react" && !package.is_git)
    );
    for name in ["git-dep", "typed-dep", "tarball-git"] {
        let git = packages
            .iter()
            .find(|package| package.name == name)
            .unwrap_or_else(|| panic!("git entry {name}"));
        assert!(git.is_git, "{name} must be git incomplete");
    }
    assert!(!packages.iter().any(|package| package.name == "local"));
    let (findings, unassessed) = vuln::match_packages(&packages, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    assert_eq!(unassessed.len(), 3);
    assert!(
        unassessed
            .iter()
            .all(|entry| entry.reason == vuln::REASON_GIT)
    );
}

#[test]
fn npm_git_reference_markers_are_explicit_only() {
    assert!(is_npm_git_reference("git+https://github.com/user/repo.git"));
    assert!(is_npm_git_reference("github:user/repo#abc123"));
    assert!(is_npm_git_reference("git@github.com:user/repo.git"));
    assert!(is_npm_git_reference(
        "https://codeload.github.com/user/repo/tar.gz#abc"
    ));
    assert!(is_npm_git_reference(
        "https://github.com/user/repo.git#abc123"
    ));
    assert!(is_npm_git_reference("ssh://git@github.com/u/r"));
    assert!(is_npm_git_reference("git+ssh://git@github.com/u/r.git"));
    for name in [
        "simple-git@3.16.0",
        "@scope/foo-git@1.0.0",
        "nodegit@npm:0.27.0",
    ] {
        assert!(!is_npm_git_reference(name), "{name}");
    }
    assert!(!is_npm_git_reference("18.2.0"));
    assert!(!is_npm_git_reference(
        "https://registry.npmjs.org/react/-/react-18.2.0.tgz"
    ));
    assert!(!is_npm_git_reference(""));
}

#[test]
fn package_lock_parses_registry_skips_links_and_flags_git() {
    let text = r#"{"name":"root","lockfileVersion":3,"packages":{"":{"name":"root"},"node_modules/react":{"version":"18.2.0","resolved":"https://registry.npmjs.org/react/-/react-18.2.0.tgz"},"node_modules/@scope/pkg":{"version":"1.0.0","resolved":"https://registry.npmjs.org/@scope/pkg/-/pkg-1.0.0.tgz"},"node_modules/linked":{"version":"1.0.0","link":true},"node_modules/local":{"version":"file:../local"},"node_modules/git-dep":{"version":"github:user/repo#abc123"},"node_modules/git-url":{"version":"1.0.0","resolved":"git+https://github.com/user/repo.git#abc123"}}}"#;
    let packages = parse_package_lock(text).expect("parses");
    assert!(
        packages
            .iter()
            .any(|package| package.name == "react" && !package.is_git)
    );
    assert!(
        packages
            .iter()
            .any(|package| package.name == "@scope/pkg" && !package.is_git)
    );
    for name in ["git-dep", "git-url"] {
        let git = packages
            .iter()
            .find(|package| package.name == name)
            .unwrap_or_else(|| panic!("git entry {name}"));
        assert!(git.is_git, "{name} must be git incomplete");
    }
    assert!(!packages.iter().any(|package| package.name == "linked"));
    assert!(!packages.iter().any(|package| package.name == "local"));
    assert!(!packages.iter().any(|package| package.name.is_empty()));
    let (findings, unassessed) = vuln::match_packages(&packages, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    assert_eq!(unassessed.len(), 2);
    assert!(
        unassessed
            .iter()
            .all(|entry| entry.reason == vuln::REASON_GIT)
    );
}

#[test]
fn yarn_lock_parses_registry_skips_file_and_flags_git() {
    let text = "# yarn lockfile v1\n\nreact@^18.0.0:\n  version \"18.2.0\"\n  resolved \"https://registry.yarnpkg.com/react/-/react-18.2.0.tgz#abc\"\n\n\"@scope/pkg@^1.0.0\":\n  version \"1.0.0\"\n  resolved \"https://registry.yarnpkg.com/@scope/pkg/-/pkg-1.0.0.tgz#def\"\n\n\"git-dep@github:user/repo#abc123\":\n  version \"0.0.0\"\n  resolved \"https://github.com/user/repo.git#abc123\"\n\nlocal@file:../local:\n  version \"file:../local\"\n";
    let packages = parse_yarn_lock(text).expect("parses");
    assert!(
        packages.iter().any(|package| package.name == "react"
            && package.version == "18.2.0"
            && !package.is_git)
    );
    assert!(
        packages
            .iter()
            .any(|package| package.name == "@scope/pkg" && !package.is_git)
    );
    let git = packages
        .iter()
        .find(|package| package.name == "git-dep")
        .expect("git entry");
    assert!(git.is_git);
    assert!(!packages.iter().any(|package| package.name == "local"));
    let (findings, unassessed) = vuln::match_packages(&packages, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    assert_eq!(unassessed.len(), 1);
    assert_eq!(unassessed[0].reason, vuln::REASON_GIT);
}

#[test]
fn yarn_lock_dependency_fields_do_not_override_the_entry_version() {
    let text = "x@1:\n  version \"1.0.0\"\n  dependencies:\n    version \"^2.0.0\"\n    resolved \"^3.0.0\"\n";
    let packages = parse_yarn_lock(text).expect("parses");
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].version, "1.0.0");
}

#[test]
fn yarn_berry_workspace_entries_are_skipped() {
    let text = "__metadata:\n  version: 6\n  cacheKey: 8\n\n\"a@workspace:packages/a\":\n  version: 0.0.0-use.local\n  resolution: \"a@workspace:packages/a\"\n  languageName: unknown\n  linkType: soft\n\n\"root@workspace:.\":\n  version: 0.0.0-use.local\n  resolution: \"root@workspace:.\"\n  languageName: unknown\n  linkType: soft\n\n\"react@npm:^18.0.0\":\n  version: 18.2.0\n  resolution: \"react@npm:18.2.0\"\n  checksum: abc\n  languageName: node\n  linkType: hard\n";
    let packages = parse_yarn_lock(text).expect("parses");
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].name, "react");
    assert_eq!(packages[0].version, "18.2.0");
    assert!(!packages[0].is_git);
}

#[test]
fn yarn_v1_npm_alias_is_reported_under_the_real_package() {
    let text = "# yarn lockfile v1\n\n\"alias@npm:real@^1.0.0\":\n  version \"1.2.0\"\n  resolved \"https://registry.yarnpkg.com/real/-/real-1.2.0.tgz#abc\"\n\n\"scoped@npm:@scope/real@^1\":\n  version \"1.3.0\"\n  resolved \"https://registry.yarnpkg.com/@scope/real/-/real-1.3.0.tgz#def\"\n";
    let packages = parse_yarn_lock(text).expect("parses");
    let real = packages
        .iter()
        .find(|pkg| pkg.name == "real")
        .expect("real");
    assert_eq!(real.version, "1.2.0");
    assert_eq!(real.location.as_deref(), Some("alias"));
    assert!(
        packages
            .iter()
            .any(|pkg| pkg.name == "@scope/real" && pkg.version == "1.3.0")
    );
    assert!(
        !packages
            .iter()
            .any(|pkg| pkg.name == "alias" || pkg.name == "scoped")
    );
}

#[test]
fn yarn_berry_npm_alias_is_reported_under_the_real_package() {
    let text = "__metadata:\n  version: 6\n\n\"alias@npm:real@^1.0.0\":\n  version: 1.2.0\n  resolution: \"real@npm:1.2.0\"\n  languageName: node\n  linkType: hard\n";
    let packages = parse_yarn_lock(text).expect("parses");
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].name, "real");
    assert_eq!(packages[0].version, "1.2.0");
    assert_eq!(packages[0].location.as_deref(), Some("alias"));
}

#[test]
fn yarn_stanza_that_fails_to_parse_is_an_error_naming_the_header() {
    let text =
        "# yarn lockfile v1\n\nreact@^18.0.0:\n  version \"18.2.0\"\n\n@:\n  version \"1.0.0\"\n";
    let error = parse_yarn_lock(text).expect_err("rejects");
    assert!(error.message().contains("invalid yarn.lock"), "{error}");
    assert!(error.message().contains("cannot parse entry @:"), "{error}");
}

#[test]
fn npm_private_packages_are_incomplete_never_clean() {
    let pkgs = [
        LockedPackage {
            name: "@internal/pkg".to_owned(),
            version: "1.0.0".to_owned(),
            set: "npm".to_owned(),
            is_git: false,
            is_private: true,
            location: None,
            platform: None,
        },
        LockedPackage {
            name: "react".to_owned(),
            version: "18.2.0".to_owned(),
            set: "npm".to_owned(),
            is_git: false,
            is_private: false,
            location: None,
            platform: None,
        },
    ];
    let (findings, unassessed) = vuln::match_packages(&pkgs, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    assert_eq!(unassessed.len(), 1);
    assert_eq!(unassessed[0].package, "@internal/pkg");
    assert_eq!(unassessed[0].reason, vuln::REASON_PRIVATE);
}

#[test]
fn regex_pnpm_scoped_peer_and_dash_boundaries() {
    assert_eq!(
        split_pnpm_key("@babel/core@7.29.7(@babel/types@7.0.0)"),
        Some(("@babel/core".to_owned(), "7.29.7".to_owned()))
    );
    assert_eq!(
        split_pnpm_key("my-jest@30.2.0"),
        Some(("my-jest".to_owned(), "30.2.0".to_owned()))
    );
    assert_eq!(
        split_pnpm_key("jest@30.2.0"),
        Some(("jest".to_owned(), "30.2.0".to_owned()))
    );
    assert_eq!(
        split_pnpm_key("some-pkg@link:../some-pkg"),
        Some(("some-pkg".to_owned(), "link:../some-pkg".to_owned()))
    );
}

#[test]
fn package_lock_alias_uses_registry_identity_and_keeps_location() {
    let text = r#"{"lockfileVersion":3,"packages":{"node_modules/safe-name":{"name":"lodash","version":"4.17.20","license":"MIT"},"node_modules/lodash":{"version":"4.17.21","license":"MIT"},"node_modules/other":{"name":"lodash","version":"4.17.20"},"node_modules/@a/alias":{"name":"@scope/real","version":"1.0.0","license":"ISC"},"node_modules/x/node_modules/nested":{"name":"left-pad","version":"1.3.0"},"node_modules/plain":{"version":"1.0.0"},"node_modules/loc":{"version":"file:../loc"},"node_modules/gitdep":{"name":"gitreal","version":"1.0.0","resolved":"git+https://github.com/u/r.git#abc"}}}"#;
    let packages = parse_package_lock(text).expect("parses");
    let names: Vec<(&str, &str)> = packages
        .iter()
        .map(|pkg| (pkg.name.as_str(), pkg.version.as_str()))
        .collect();
    assert_eq!(
        names,
        vec![
            ("@scope/real", "1.0.0"),
            ("gitreal", "1.0.0"),
            ("left-pad", "1.3.0"),
            ("lodash", "4.17.20"),
            ("lodash", "4.17.21"),
            ("plain", "1.0.0"),
        ]
    );
    let aliased = packages
        .iter()
        .find(|pkg| pkg.name == "lodash" && pkg.version == "4.17.20")
        .expect("lodash");
    assert!(
        aliased
            .location
            .as_deref()
            .is_some_and(|line| line.starts_with("node_modules/"))
    );
    assert!(!packages.iter().any(|pkg| pkg.name == "safe-name"));
    let licensed = npm_licenses(text, &packages);
    let scoped = licensed
        .iter()
        .find(|entry| entry.name == "@scope/real")
        .expect("scoped");
    assert_eq!(scoped.license, "ISC");
    let lodash = licensed
        .iter()
        .find(|entry| entry.name == "lodash" && entry.version == "4.17.20")
        .expect("lodash license");
    assert_eq!(lodash.license, "MIT");
}

#[test]
fn package_lock_rejects_malformed_identities_and_shapes() {
    for text in [
        r#"{"packages":{"node_modules/a":{"name":"bad name","version":"1.0.0"}}}"#,
        r#"{"packages":{"node_modules/a":{"name":"@scope","version":"1.0.0"}}}"#,
        r#"{"packages":{"node_modules/a":{"name":7,"version":"1.0.0"}}}"#,
        r#"{"packages":{"node_modules/a":{"version":1}}}"#,
        r#"{"packages":{"node_modules/a":"1.0.0"}}"#,
        r#"{"packages":[]}"#,
        r#"{"dependencies":{"a":{"version":"npm:lodash"}}}"#,
        r#"{"dependencies":{"a":{"version":"npm:@scope"}}}"#,
    ] {
        drop(parse_package_lock(text).expect_err(text));
    }
}

#[test]
fn package_lock_skips_workspace_link_sources() {
    let text = r#"{"lockfileVersion":3,"packages":{"":{"name":"root"},"node_modules/a":{"resolved":"packages/a","link":true},"packages/a":{"name":"a","version":"1.0.0"},"node_modules/lodash":{"version":"4.17.21","resolved":"https://registry.npmjs.org/lodash/-/lodash-4.17.21.tgz"}}}"#;
    let packages = parse_package_lock(text).expect("parses");
    let names: Vec<&str> = packages.iter().map(|pkg| pkg.name.as_str()).collect();
    assert_eq!(names, ["lodash"]);
}

#[test]
fn npm_name_ending_in_git_is_assessed() {
    let v9 = "lockfileVersion: '9.0'\npackages:\n  simple-git@3.16.0:\n    resolution: {integrity: sha512-abc}\n";
    let berry = "__metadata:\n  version: 6\n\n\"simple-git@npm:^3.16.0\":\n  version: 3.16.0\n  resolution: \"simple-git@npm:3.16.0\"\n  checksum: abc\n  languageName: node\n  linkType: hard\n";
    for packages in [
        parse_pnpm_lock(v9).expect("v9"),
        parse_yarn_lock(berry).expect("berry"),
    ] {
        assert_eq!(packages.len(), 1);
        assert!(!packages[0].is_git);
        let (_, unassessed) = vuln::match_packages(&packages, &[]);
        assert_eq!(unassessed, Vec::<vuln::Unassessed>::new());
    }
}

#[test]
fn yarn_berry_git_resolution_is_git() {
    let text = "__metadata:\n  version: 6\n\n\"foo@https://github.com/u/r.git#commit=abc\":\n  version: 1.0.0\n  resolution: \"foo@https://github.com/u/r.git#commit=abc\"\n  languageName: node\n  linkType: hard\n";
    let packages = parse_yarn_lock(text).expect("parses");
    assert_eq!(packages.len(), 1);
    assert!(packages[0].is_git);
}

#[test]
fn package_lock_unsupported_lockfile_versions_name_the_supported_one() {
    for text in [
        r#"{"lockfileVersion":1,"dependencies":{"react":{"version":"18.2.0"}}}"#,
        r#"{"lockfileVersion":2,"packages":{}}"#,
        r#"{"packages":{}}"#,
    ] {
        let error = parse_package_lock(text).expect_err(text);
        assert!(error.message().contains("lockfileVersion 3"), "{error}");
    }
}
