use crate::locks;
use crate::locks::{is_npm_git_reference, pnpm_packages, pnpm_purl_source};
use crate::vuln;
use crate::vuln::{LockedPackage, PackageSource, UnassessedReason};
use dx_error::DxError;
use dx_lockfiles::npm_registries::npmrc;

fn parse_pnpm_lock(text: &str) -> Result<Vec<LockedPackage>, DxError> {
    locks::parse_pnpm_lock(text, &[])
}

#[test]
fn a_pnpm_package_comes_from_its_tarball_host_or_its_configured_registry() {
    let own = "https://npm.example.com/own/";
    let private = |url: &str| PackageSource::PrivateRegistry(url.to_owned());
    let tarball = |url: &str| format!("{{integrity: sha512-a, tarball: {url}}}");
    let plain = "{integrity: sha512-a}".to_owned();
    let own_tarball = "https://npm.example.com/own/a/-/a-1.0.0.tgz";
    let public_tarball = "https://registry.npmjs.org/a/-/a-1.0.0.tgz";
    let public = "registry=https://registry.npmjs.org/\n";
    let default_own = format!("registry={own}\n");
    let scope_own = format!("@s:registry={own}\n");
    for (name, resolution, config, want) in [
        (
            "a",
            plain.clone(),
            String::new(),
            vec![PackageSource::Registry],
        ),
        (
            "a",
            plain.clone(),
            public.to_owned(),
            vec![PackageSource::Registry],
        ),
        ("a", plain.clone(), default_own.clone(), vec![private(own)]),
        (
            "a",
            plain.clone(),
            scope_own.clone(),
            vec![PackageSource::Registry],
        ),
        ("@s/a", plain.clone(), scope_own.clone(), vec![private(own)]),
        (
            "@t/a",
            plain.clone(),
            scope_own,
            vec![PackageSource::Registry],
        ),
        (
            "@t/a",
            plain.clone(),
            default_own.clone(),
            vec![private(own)],
        ),
        (
            "a",
            plain,
            format!("{public}{default_own}"),
            vec![private(own), PackageSource::Registry],
        ),
        (
            "a",
            tarball(own_tarball),
            String::new(),
            vec![private(own_tarball)],
        ),
        (
            "a",
            tarball(public_tarball),
            default_own,
            vec![PackageSource::Registry],
        ),
        (
            "a",
            tarball("https://registry.npmjs.org.example.com/a.tgz"),
            String::new(),
            vec![private("https://registry.npmjs.org.example.com/a.tgz")],
        ),
    ] {
        let text = format!(
            "lockfileVersion: '9.0'\npackages:\n  '{name}@1.0.0':\n    resolution: {resolution}\n"
        );
        let packages = locks::parse_pnpm_lock(&text, &npmrc(&config)).expect(&text);
        let sources: Vec<PackageSource> =
            packages.into_iter().map(|package| package.source).collect();
        assert_eq!(sources, want, "{text}{config}");
    }
}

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
        assert!(
            matches!(packages[0].source, PackageSource::Git(_)),
            "{resolution}"
        );
    }
    let packages = parse_pnpm_lock("lockfileVersion: '9.0'\npackages:\n  'local@file:../local': {resolution: {directory: ../local, type: directory}}\n  'linked@link:../local': {}\n  'registry@1.0.0': {}\n").expect("pnpm");
    let sources: Vec<(&str, &PackageSource)> = packages
        .iter()
        .map(|package| (package.name.as_str(), &package.source))
        .collect();
    let directory = PackageSource::Directory("../local".to_owned());
    assert_eq!(
        sources,
        [
            ("linked", &directory),
            ("local", &directory),
            ("registry", &PackageSource::Registry)
        ]
    );
    for bad in ["42: {}", "'demo@': {}", "'': {}"] {
        let text =
            format!("lockfileVersion: '9.0'\npackages:\n  {bad}\n  'registry@1.0.0': {{}}\n");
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
fn pnpm_git_dependency_over_ssh_keeps_its_name() {
    let text = "lockfileVersion: '9.0'\npackages:\n  dep@git+ssh://git@github.com/o/r.git#abc:\n    resolution: {type: git, repo: 'ssh://git@github.com/o/r.git', commit: abc}\n    version: 1.0.0\n";
    assert_eq!(pnpm_pairs(text), [pair("dep", "1.0.0")]);
}

#[test]
fn pnpm_tarballs_keep_their_version_and_are_never_assessed_as_registry_packages() {
    let text = "lockfileVersion: '9.0'\npackages:\n  foo@1.2.0: {}\n  foo@https://host/foo.tgz:\n    resolution: {tarball: https://host/foo.tgz}\n    version: 1.2.0\n  bar@file:bar.tgz:\n    resolution: {integrity: sha512-a, tarball: file:bar.tgz}\n    version: 2.0.0\n";
    let packages = parse_pnpm_lock(text).expect("parses");
    let listed: Vec<(&str, &str, String)> = packages
        .iter()
        .map(|package| {
            (
                package.name.as_str(),
                package.version.as_str(),
                package.source.to_string(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("bar", "2.0.0", "the archive bar.tgz".to_owned()),
            ("foo", "1.2.0", "its public registry".to_owned()),
            (
                "foo",
                "1.2.0",
                "the URL https://host#b8b11aa200992e486c705d6d8755bcdd".to_owned()
            ),
        ]
    );
}

#[test]
fn pnpm_sources_become_package_url_qualifiers() {
    for (entry, expected) in [
        (
            "foo@1.0.0: {resolution: {tarball: https://host/foo.tgz}}",
            None,
        ),
        (
            "foo@file:foo.tgz: {resolution: {tarball: file:foo.tgz}}",
            None,
        ),
        (
            "foo@https://host/foo.tgz: {resolution: {tarball: https://user:pass@host/foo.tgz}}",
            Some(("download_url", "https://host/foo.tgz")),
        ),
        (
            "foo@git+https://host/o/r.git#abc: {resolution: {type: git, repo: https://host/o/r.git, commit: abc}}",
            Some(("vcs_url", "git+https://host/o/r.git@abc")),
        ),
        (
            "foo@git+ssh://git@host/o/r.git#abc: {resolution: {type: git, repo: 'git@host:o/r.git', commit: abc}}",
            Some(("vcs_url", "git+ssh://git@host/o/r.git@abc")),
        ),
    ] {
        let text = format!("lockfileVersion: '9.0'\npackages:\n  {entry}\n");
        let packages = pnpm_packages(&text).expect(entry);
        assert_eq!(packages.len(), 1, "{entry}");
        assert_eq!(
            pnpm_purl_source(&packages[0]),
            expected.map(|(key, value)| (key, value.to_owned())),
            "{entry}"
        );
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
fn pnpm_documents_reject_scalars_and_nonmapping_packages() {
    for invalid in [
        "42\n",
        "[one, two]\n",
        "lockfileVersion: '9.0'\npackages: [one, two]\n",
        "lockfileVersion: '9.0'\npackages: [\n",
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
    let directories: Vec<_> = packages
        .iter()
        .filter(|package| package.source != PackageSource::Registry)
        .map(|package| (package.name.as_str(), package.source.clone()))
        .collect();
    assert_eq!(
        directories,
        [
            ("my-workspace", PackageSource::Directory(".".to_owned())),
            (
                "some-pkg",
                PackageSource::Directory("../some-pkg".to_owned())
            ),
        ]
    );
    assert_eq!(packages.len(), 7);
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
            .any(|package| package.name == "react" && package.source == PackageSource::Registry)
    );
    for name in ["git-dep", "typed-dep", "tarball-git"] {
        let git = packages
            .iter()
            .find(|package| package.name == name)
            .unwrap_or_else(|| panic!("git entry {name}"));
        assert!(
            matches!(git.source, PackageSource::Git(_)),
            "{name} must be git incomplete"
        );
    }
    let (findings, unassessed) = vuln::match_packages(&packages, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    let names: Vec<&str> = unassessed
        .iter()
        .map(|entry| entry.package.as_str())
        .collect();
    assert_eq!(names, ["git-dep", "local", "tarball-git", "typed-dep"]);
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
fn npm_private_packages_are_incomplete_never_clean() {
    let pkgs = [
        LockedPackage {
            source: PackageSource::PrivateRegistry("https://npm.example.com".to_owned()),
            ..LockedPackage::new("npm", "@internal/pkg", "1.0.0")
        },
        LockedPackage::new("npm", "react", "18.2.0"),
    ];
    let (findings, unassessed) = vuln::match_packages(&pkgs, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    assert_eq!(unassessed.len(), 1);
    assert_eq!(unassessed[0].package, "@internal/pkg");
    assert_eq!(
        unassessed[0].reason,
        UnassessedReason::Source(pkgs[0].source.clone())
    );
}

#[test]
fn npm_name_ending_in_git_is_assessed() {
    let text = "lockfileVersion: '9.0'\npackages:\n  simple-git@3.16.0:\n    resolution: {integrity: sha512-abc}\n";
    let packages = parse_pnpm_lock(text).expect("parses");
    assert_eq!(packages.len(), 1);
    assert_eq!(packages[0].source, PackageSource::Registry);
    let (_, unassessed) = vuln::match_packages(&packages, &[]);
    assert_eq!(unassessed, Vec::<vuln::Unassessed>::new());
}

#[test]
fn a_deno_lock_gives_its_npm_packages_and_their_sources() {
    let text = r#"{"version":"5","jsr":{"@std/assert@1.0.19":{"integrity":"aa"}},
        "npm":{"a@1.0.0":{"integrity":"sha512-a"},
               "@own/b@2.0.0":{"integrity":"sha512-b"},
               "c@3.0.0":{"tarball":"https://files.example.com/c.tgz"}}}"#;
    let registries = npmrc("@own:registry=https://own.example.com/npm/");
    let found: Vec<(String, String, PackageSource)> = locks::parse_deno_lock(text, &registries)
        .expect("lock")
        .into_iter()
        .map(|package| (package.name, package.version, package.source))
        .collect();
    let row = |name: &str, version: &str, source| (name.to_owned(), version.to_owned(), source);
    let private = |url: &str| PackageSource::PrivateRegistry(url.to_owned());
    assert_eq!(
        found,
        [
            row("@own/b", "2.0.0", private("https://own.example.com/npm/")),
            row("a", "1.0.0", PackageSource::Registry),
            row("c", "3.0.0", private("https://files.example.com/c.tgz")),
        ]
    );
}
