use super::{
    MANIFEST, MANIFEST_DIGEST, clean_runner, consumer_harness, error_event, findings, hub_lock,
    package_licenses, results_complete, run_with,
};
use crate::test_support::{Harness, UV_LOCK, event_codes, json_events};
use dx_adopt::dependency_sets::Ecosystem;
use std::fs;
use std::path::Path;

struct LicensedSet {
    ecosystem: Ecosystem,
    files: &'static [(&'static str, &'static str)],
    lock: &'static str,
    module: &'static str,
    package: &'static str,
    version: &'static str,
    versions: &'static str,
}

const LICENSED_SETS: &[LicensedSet] = &[
    LicensedSet {
        ecosystem: Ecosystem::Ansible,
        files: &[(
            "play/ansible.lock.json",
            r#"{"schema": 1, "packages": [{"name": "ansible.posix", "version": "2.2.2"}]}"#,
        )],
        lock: "play/ansible.lock.json",
        module: r#"ansible = use_extension("@rules_dx//ansible:extensions.bzl", "ansible")
ansible.lock(name = "cols", lock = "//play:ansible.lock.json")"#,
        package: "ansible.posix",
        version: "2.2.2",
        versions: "=2.2.2",
    },
    LicensedSet {
        ecosystem: Ecosystem::Bicep,
        files: &[(
            "infra/bicep.lock.json",
            r#"{"schema": 1, "packages": [{"name": "avm/res/storage", "version": "0.9.1"}]}"#,
        )],
        lock: "infra/bicep.lock.json",
        module: r#"bicep = use_extension("@rules_dx//bicep:extensions.bzl", "bicep")
bicep.lock(name = "bicep", lock = "//infra:bicep.lock.json")"#,
        package: "avm/res/storage",
        version: "0.9.1",
        versions: "0.9.1",
    },
    LicensedSet {
        ecosystem: Ecosystem::Cabal,
        files: &[
            ("hs/cabal.project", "packages: .\n"),
            (
                "hs/cabal.project.freeze",
                "constraints: any.safe ==0.3.21\n",
            ),
            ("hs/cabal.lock.json", "{}"),
        ],
        lock: "hs/cabal.project.freeze",
        module: r#"cabal = use_extension("@rules_dx//haskell:extensions.bzl", "cabal")
cabal.lock(name = "hackage", lock = "//hs:cabal.lock.json")"#,
        package: "safe",
        version: "0.3.21",
        versions: ">=0.3, <0.4",
    },
    LicensedSet {
        ecosystem: Ecosystem::Composer,
        files: &[
            (
                "php/composer.lock",
                r#"{"packages": [{"name": "psr/log", "version": "v2.0.0"}], "packages-dev": []}"#,
            ),
            ("php/composer.lock.json", "{}"),
        ],
        lock: "php/composer.lock",
        module: r#"composer = use_extension("@rules_dx//php:extensions.bzl", "composer")
composer.lock(name = "vendor", lock = "//php:composer.lock.json")"#,
        package: "psr/log",
        version: "2.0.0",
        versions: ">=2.0, <3.0",
    },
    LicensedSet {
        ecosystem: Ecosystem::Cpan,
        files: &[
            (
                "perl/cpanfile.snapshot",
                "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Mojolicious-7.58\n    pathname: S/SR/SRI/Mojolicious-7.58.tar.gz\n",
            ),
            ("perl/cpan.lock.json", "{}"),
        ],
        lock: "perl/cpanfile.snapshot",
        module: r#"cpan = use_extension("@rules_dx//perl:extensions.bzl", "cpan")
cpan.lock(name = "cpan_deps", lock = "//perl:cpan.lock.json")"#,
        package: "Mojolicious",
        version: "7.58",
        versions: ">=7.0, <8.0",
    },
    LicensedSet {
        ecosystem: Ecosystem::Dub,
        files: &[
            ("d/dub.sdl", ""),
            (
                "d/dub.selections.json",
                r#"{"fileVersion": 1, "versions": {"vibe-d": "0.9.6"}}"#,
            ),
            ("d/dub.lock.json", "{}"),
        ],
        lock: "d/dub.selections.json",
        module: r#"dub = use_extension("@rules_dx//d:extensions.bzl", "dub")
dub.lock(name = "dub_deps", lock = "//d:dub.lock.json")"#,
        package: "vibe-d",
        version: "0.9.6",
        versions: "0.9.6",
    },
    LicensedSet {
        ecosystem: Ecosystem::Fpm,
        files: &[(
            "f/fpm.lock.json",
            r#"{"schema": 1, "packages": [{"name": "test-drive", "version": "v0.5.0"}]}"#,
        )],
        lock: "f/fpm.lock.json",
        module: r#"fpm = use_extension("@rules_dx//fortran:extensions.bzl", "fpm")
fpm.lock(name = "fpm_deps", lock = "//f:fpm.lock.json")"#,
        package: "test-drive",
        version: "v0.5.0",
        versions: "v0.5.0",
    },
    LicensedSet {
        ecosystem: Ecosystem::Hex,
        files: &[(
            "ex/hex.lock.json",
            r#"{"ecosystem": "hex", "packages": [{"name": "plug", "version": "1.15.0"}]}"#,
        )],
        lock: "ex/hex.lock.json",
        module: r#"hex = use_extension("@rules_dx//elixir:extensions.bzl", "hex")
hex.lock(name = "deps", lock = "//ex:hex.lock.json")"#,
        package: "plug",
        version: "1.15.0",
        versions: ">=1.15.0, <2.0.0",
    },
    LicensedSet {
        ecosystem: Ecosystem::Julia,
        files: &[
            (
                "jl/Manifest.toml",
                "manifest_format = \"2.0\"\n[[deps.HTTP]]\nuuid = \"cd3eb016-35fb-5094-929b-558a96fad6f3\"\nversion = \"1.10.4\"\n",
            ),
            ("jl/Manifest.bazel.json", "{}"),
        ],
        lock: "jl/Manifest.toml",
        module: r#"pkg = use_extension("@rules_julia//julia/pkg:extensions.bzl", "pkg")
pkg.from_manifest(name = "jl_deps", lockfile = "//jl:Manifest.bazel.json")"#,
        package: "HTTP",
        version: "1.10.4",
        versions: ">=1.10.0, <2.0.0",
    },
    LicensedSet {
        ecosystem: Ecosystem::Opam,
        files: &[
            ("ml/app.opam", "opam-version: \"2.0\"\n"),
            (
                "ml/app.opam.locked",
                "opam-version: \"2.0\"\ndepends: [\n  \"astring\" {= \"0.8.5\"}\n]\n",
            ),
            (
                "ml/opam.lock.json",
                r#"{"ecosystem": "opam", "inputs": {"app.opam": "00", "app.opam.locked": "11"}, "packages": []}"#,
            ),
        ],
        lock: "ml/app.opam.locked",
        module: r#"opam = use_extension("@rules_dx//ocaml:extensions.bzl", "opam")
opam.lock(name = "ocaml_app", lock = "//ml:opam.lock.json")"#,
        package: "astring",
        version: "0.8.5",
        versions: ">=0.8, <0.9",
    },
    LicensedSet {
        ecosystem: Ecosystem::Pub,
        files: &[(
            "dart/pubspec.lock",
            "packages:\n  http:\n    dependency: \"direct main\"\n    description:\n      name: http\n      url: \"https://pub.dev\"\n    source: hosted\n    version: \"0.13.3\"\n",
        )],
        lock: "dart/pubspec.lock",
        module: r#"pub = use_extension("@rules_dart//dart/pub:extensions.bzl", "pub")
pub.from_lock(name = "dart_deps", lock = "//dart:pubspec.lock")"#,
        package: "http",
        version: "0.13.3",
        versions: "=0.13.3",
    },
    LicensedSet {
        ecosystem: Ecosystem::SwiftPm,
        files: &[
            (
                "swift/Package.resolved",
                r#"{"pins": [{"identity": "swift-argument-parser", "kind": "remoteSourceControl", "location": "https://github.com/apple/swift-argument-parser", "state": {"revision": "abc", "version": "1.8.2"}}], "version": 3}"#,
            ),
            ("swift/swiftpm.lock.json", "{}"),
        ],
        lock: "swift/Package.resolved",
        module: r#"swiftpm = use_extension("@rules_dx//swift:extensions.bzl", "swiftpm")
swiftpm.lock(name = "swiftpm", lock = "//swift:swiftpm.lock.json")"#,
        package: "github.com/apple/swift-argument-parser",
        version: "1.8.2",
        versions: ">=1.8.0, <2.0.0",
    },
    LicensedSet {
        ecosystem: Ecosystem::Terraform,
        files: &[(
            "tf/terraform.lock.json",
            r#"{"schema": 1, "packages": [{"name": "registry.terraform.io/hashicorp/null", "version": "3.2.4"}]}"#,
        )],
        lock: "tf/terraform.lock.json",
        module: r#"terraform = use_extension("@rules_dx//terraform:extensions.bzl", "terraform")
terraform.lock(name = "providers", lock = "//tf:terraform.lock.json")"#,
        package: "registry.terraform.io/hashicorp/null",
        version: "3.2.4",
        versions: ">=3.0.0, <4.0.0",
    },
    LicensedSet {
        ecosystem: Ecosystem::Uv,
        files: &[("py/uv.lock", UV_LOCK)],
        lock: "py/uv.lock",
        module: r#"uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "pypi", pyproject = "//py:pyproject.toml", lock = "//py:uv.lock")"#,
        package: "anyio",
        version: "4.0.0",
        versions: ">=4.0, <5.0",
    },
    LicensedSet {
        ecosystem: Ecosystem::Zig,
        files: &[(
            "zig/zig.lock.json",
            r#"{"schema": 1, "packages": [{"name": "clap", "version": "clap-05faf39"}]}"#,
        )],
        lock: "zig/zig.lock.json",
        module: r#"zig = use_extension("@rules_dx//zig:extensions.bzl", "zig")
zig.lock(name = "zig_pkgs", lock = "//zig:zig.lock.json")"#,
        package: "clap",
        version: "clap-05faf39",
        versions: "clap-05faf39",
    },
];

#[test]
fn consumer_license_evaluates_the_packages_of_every_set() {
    let modules: Vec<&str> = LICENSED_SETS.iter().map(|set| set.module).collect();
    let harness = consumer_harness("license-sets", &format!("{}\n", modules.join("\n")), false);
    for unused in ["apps", "services"] {
        fs::remove_dir_all(harness.workspace.join(unused)).expect("remove unused manifests");
    }
    for (path, text) in LICENSED_SETS.iter().flat_map(|set| set.files) {
        harness.write_source(path, text);
    }
    let runner = clean_runner();
    let (code, out, err) = run_with(&["license", "--output=json"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(results_complete(&out), "{out}");
    let mut unlicensed: Vec<_> = package_licenses(&out)
        .into_iter()
        .zip(findings(&out))
        .collect();
    unlicensed.sort();
    let mut expected: Vec<_> = LICENSED_SETS
        .iter()
        .map(|set| {
            (
                (set.package.to_owned(), "UNKNOWN".to_owned()),
                ("license/UNKNOWN".to_owned(), set.lock.to_owned()),
            )
        })
        .collect();
    expected.sort();
    assert_eq!(unlicensed, expected, "{out}");

    let inventory: String = LICENSED_SETS
        .iter()
        .flat_map(|set| {
            [
                "[[inventory]]\npackage = \"",
                set.package,
                "\"\nfamily = \"",
                set.ecosystem.name(),
                "\"\nlicense = \"MIT\"\nversions = \"",
                set.versions,
                "\"\ntext_present = true\n\n",
            ]
        })
        .collect();
    harness.write_source("license.toml", &inventory);
    let (licensed_code, licensed_out, licensed_err) =
        run_with(&["license", "--output=json"], &runner, &harness);
    assert_eq!(licensed_code, 0i32, "{licensed_out}{licensed_err}");
    assert_eq!(
        event_codes(&json_events(&licensed_out)),
        ["audit_license_clean"],
        "{licensed_out}"
    );
}

#[test]
fn consumer_license_passes_perls_own_license_through_its_artistic_side() {
    let set = LICENSED_SETS
        .iter()
        .find(|set| set.ecosystem == Ecosystem::Cpan)
        .expect("set");
    let harness = consumer_harness("license-perl", &format!("{}\n", set.module), false);
    for (path, text) in set.files {
        harness.write_source(path, text);
    }
    for (license, expected) in [
        ("Artistic-1.0-Perl OR GPL-1.0-or-later", 0i32),
        ("GPL-1.0-or-later", 1i32),
    ] {
        harness.write_source(
            "license.toml",
            &format!(
                "[[inventory]]\npackage = \"{}\"\nfamily = \"cpan\"\nlicense = \"{license}\"\nversions = \"{}\"\ntext_present = true\n",
                set.package, set.versions
            ),
        );
        let (code, out, err) = run_with(&["license", "--output=json"], &clean_runner(), &harness);
        assert_eq!(code, expected, "{license}: {out}{err}");
    }
}

fn security_of_a_locked_set(ecosystem: Ecosystem, name: &str) -> (i32, String, String) {
    let set = LICENSED_SETS
        .iter()
        .find(|set| set.ecosystem == ecosystem)
        .expect("set");
    let harness = consumer_harness("unchecked-sets", &format!("{}\n", set.module), false);
    let manifest = ecosystem.manifest_name().replace('*', "main");
    let dir = Path::new(set.lock).parent().expect("folder");
    harness.write_source(&dir.join(&manifest).to_string_lossy(), MANIFEST);
    harness.write_source(
        set.lock,
        &hub_lock(
            ecosystem,
            &serde_json::json!({manifest: MANIFEST_DIGEST}),
            (set.package, set.version),
        ),
    );
    run_with(
        &["security", "--output=json", name],
        &clean_runner(),
        &harness,
    )
}

#[test]
fn consumer_security_leaves_sets_without_an_advisory_check_out() {
    for (name, ecosystem) in [("cols", Ecosystem::Ansible), ("bicep", Ecosystem::Bicep)] {
        let (code, out, err) = security_of_a_locked_set(ecosystem, name);
        assert_eq!(code, 0i32, "{name}: {out}{err}");
        assert_eq!(findings(&out), [], "{name}: {out}");
    }
}

#[test]
fn consumer_security_says_zig_packages_are_not_checked_against_a_file_mirror() {
    let (code, out, err) = security_of_a_locked_set(Ecosystem::Zig, "zig_pkgs");

    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        event_codes(&json_events(&out)),
        ["audit_not_checked"],
        "{out}"
    );
    assert_eq!(
        findings(&out),
        [(
            "vuln/no-advisory-coverage".to_owned(),
            "zig/zig.lock.json".to_owned()
        )],
        "{out}"
    );
}

#[test]
fn consumer_audit_names_a_broken_manifest_or_lock_of_a_set_once() {
    for (ecosystem, broken) in [
        (Ecosystem::Julia, "jl/Project.toml"),
        (Ecosystem::Uv, "py/uv.lock"),
    ] {
        let set = LICENSED_SETS
            .iter()
            .find(|set| set.ecosystem == ecosystem)
            .expect("set");
        for command in ["security", "license"] {
            let harness = consumer_harness("broken-set", &format!("{}\n", set.module), false);
            for (path, text) in set.files {
                harness.write_source(path, text);
            }
            harness.write_source(broken, "[workspace\n");
            let (code, out, err) = run_with(&[command, "--output=json"], &clean_runner(), &harness);
            assert_ne!(code, 0i32, "{command} {broken}: {out}{err}");
            let (_, message) = error_event(&out);
            let named = message.lines().filter(|line| line.contains(broken)).count();
            assert_eq!(named, 1, "{command} {broken}: {message}");
        }
    }
}

const MIT_TEXT: &str = r#"MIT License

Copyright (c) 2024 Demo Authors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"#;

fn zlib_module_harness(name: &str) -> Harness {
    let module = "module(name = \"rules_demo\")\nbazel_dep(name = \"zlib\", version = \"1.3.1\")\n";
    let harness = consumer_harness(name, module, false);
    harness.write_source(
        "MODULE.bazel.lock",
        &format!(
            r#"{{"lockFileVersion":26,"registryFileHashes":{{"https://bcr.bazel.build/modules/zlib/1.3.1/source.json":"{MANIFEST_DIGEST}"}}}}"#
        ),
    );
    harness.query.script_stdout("@@zlib+//:zlib\n");
    harness.query.script_stdout("");
    harness.query.script_stdout("");
    fs::create_dir_all(harness.query.output_base.join("external/zlib+")).expect("module source");
    harness
}

#[test]
fn consumer_license_reads_a_locked_bazel_module_from_its_license_file() {
    let harness = zlib_module_harness("license-module-file");
    let source = harness.query.output_base.join("external/zlib+");
    fs::write(source.join("LICENSE"), MIT_TEXT).expect("license file");

    let (code, out, err) = run_with(&["license", "--output=json"], &clean_runner(), &harness);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn consumer_license_reports_a_locked_bazel_module_as_unknown_until_it_is_listed() {
    let harness = zlib_module_harness("license-modules");

    let (code, out, err) = run_with(&["license", "--output=json"], &clean_runner(), &harness);
    assert_eq!(code, 1, "{out}{err}");
    assert_eq!(
        package_licenses(&out),
        [("zlib".to_owned(), "UNKNOWN".to_owned())],
        "{out}"
    );

    harness.write_source(
        "license.toml",
        "[[inventory]]\npackage = \"zlib\"\nfamily = \"bazel\"\nlicense = \"MIT\"\nversions = \"1.3.1\"\ntext_present = true\n",
    );
    harness.query.script_stdout("@@zlib+//:zlib\n");
    harness.query.script_stdout("");
    harness.query.script_stdout("");
    let (listed_code, listed_out, listed_err) =
        run_with(&["license", "--output=json"], &clean_runner(), &harness);
    assert_eq!(listed_code, 0, "{listed_out}{listed_err}");
}
