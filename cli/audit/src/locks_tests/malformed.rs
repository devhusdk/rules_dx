use crate::locks::{
    parse_cabal_freeze, parse_cpanfile_snapshot, parse_gemfile_lock, parse_julia_manifest,
    parse_maven_install, parse_opam_locked, parse_paket_lock, parse_stack_lock, parse_yarn_lock,
    split_paket_line,
};
use crate::vuln;
use crate::vuln::LockedPackage;
use dx_error::DxError;

type Parser = fn(&str) -> Result<Vec<LockedPackage>, DxError>;

#[test]
fn malformed_package_entries_fail_closed() {
    let rows: [(&str, Parser, &str); 8] = [
        (
            "maven artifact without a version",
            parse_maven_install,
            r#"{"artifacts": {"junit:junit": {"version": "4.13.2"}, "com.google.guava:guava": {"shasums": {}}}}"#,
        ),
        (
            "maven artifact with a blank version",
            parse_maven_install,
            r#"{"artifacts": {"junit:junit": {"version": " "}}}"#,
        ),
        (
            "maven artifact with a blank key",
            parse_maven_install,
            r#"{"artifacts": {" ": {"version": "1.0"}}}"#,
        ),
        (
            "paket package line without a version",
            parse_paket_lock,
            "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    FSharp.Core\n",
        ),
        (
            "paket package line with trailing text",
            parse_paket_lock,
            "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    FSharp.Core (4.7.2) extra\n",
        ),
        (
            "paket git package line without a version",
            parse_paket_lock,
            "GIT\n  remote: https://github.com/example/lib.git\n    Git.Lib ()\n",
        ),
        (
            "gem spec without a version",
            parse_gemfile_lock,
            "GEM\n  remote: https://rubygems.org/\n  specs:\n    rack\n",
        ),
        (
            "gem spec with two versions",
            parse_gemfile_lock,
            "GEM\n  remote: https://rubygems.org/\n  specs:\n    rack (2.0) (3.0)\n",
        ),
    ];
    for (case, parse, text) in rows {
        assert!(parse(text).is_err(), "{case}: {text}");
    }
}

#[test]
fn a_merge_conflict_marker_between_two_packages_fails_closed() {
    let rows: [(&str, Parser, &str, &str); 7] = [
        (
            "cabal freeze",
            parse_cabal_freeze,
            "constraints: any.base ==4.20.2.0,\n",
            "             any.split ==0.2.5\n",
        ),
        (
            "stack lock",
            parse_stack_lock,
            "packages:\n- completed:\n    hackage: acme-1.2.3@sha256:aa,100\n",
            "- completed:\n    hackage: safe-0.3.21@sha256:bb,100\n",
        ),
        (
            "cpanfile snapshot",
            parse_cpanfile_snapshot,
            "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Try-Tiny-0.31\n    pathname: E/Try-Tiny-0.31.tar.gz\n",
            "  Moo-2.005005\n    pathname: H/Moo-2.005005.tar.gz\n",
        ),
        (
            "gemfile lock",
            parse_gemfile_lock,
            "GEM\n  remote: https://rubygems.org/\n  specs:\n    rack (2.2.0)\n",
            "    rake (13.0.6)\n",
        ),
        (
            "paket lock",
            parse_paket_lock,
            "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    FSharp.Core (4.7.2)\n",
            "    Newtonsoft.Json (13.0.3)\n",
        ),
        (
            "opam.locked",
            parse_opam_locked,
            "depends: [\n  \"astring\" {= \"0.8.5\"}\n",
            "  \"fmt\" {= \"0.9.0\"}\n]\n",
        ),
        (
            "yarn lock",
            parse_yarn_lock,
            "react@^18.0.0:\n  version \"18.2.0\"\n\nleft-pad@^1.0.0:\n",
            "  version \"1.3.0\"\n",
        ),
    ];
    for (case, parse, before, after) in rows {
        let packages = parse(&format!("{before}{after}")).expect(case);
        assert_eq!(packages.len(), 2, "{case}: {packages:?}");
        for marker in [
            "<<<<<<< HEAD",
            "||||||| 1a2b3c4",
            "=======",
            ">>>>>>> branch",
        ] {
            for end in ["\n", "\r\n"] {
                let text = format!("{before}{marker}{end}{after}");
                assert!(parse(&text).is_err(), "{case}: {text:?}");
            }
        }
    }
}

#[test]
fn paket_package_lines_split_name_version_and_settings() {
    for (line, expected) in [
        ("Demo (1.0.0)", Some(("Demo", "1.0.0"))),
        (
            "Demo (1.0.0) - restriction: || (>= net46) (< netstandard1.3)",
            Some(("Demo", "1.0.0")),
        ),
        (
            "Demo (1.0.0-beta.1) - framework: >= net45",
            Some(("Demo", "1.0.0-beta.1")),
        ),
        ("Akka.remote (1.0.0)", Some(("Akka.remote", "1.0.0"))),
        ("Demo (1.0.0) remote", None),
        ("Demo (1.0.0) (2.0.0)", None),
        ("Demo ()", None),
        ("(1.0.0)", None),
        ("Demo )1.0.0(", None),
        ("Demo", None),
        ("remote: foo (1.0.0)", None),
        ("remote:foo (1.0.0)", None),
        ("Demo remote (1.0.0)", None),
        ("Demo (1.0 .0)", None),
    ] {
        assert_eq!(
            split_paket_line(line),
            expected.map(|(name, version)| (name.to_owned(), version.to_owned())),
            "{line}"
        );
    }
}

#[test]
fn paket_lock_reads_packages_with_restrictions_and_skips_group_options() {
    let text = "RESTRICTION: == net45\nNUGET\n  remote: https://api.nuget.org/v3/index.json\n    Microsoft.NETCore.Platforms (5.0) - restriction: || (&& (>= net461) (< netstandard2.0)) (>= netcoreapp2.0)\n      System.Runtime (>= 4.3)\nGROUP Build\nSTORAGE: NONE\nRESTRICTION: || (== net6.0)\nNUGET\n  remote: https://api.nuget.org/v3/index.json\n    FAKE (5.0.0)\nGITHUB\n  remote: fsharp/FAKE\n    src/app/FakeLib/Globbing/Globbing.fs (0341a2e614eb2a7f34607cec914eb0ed83ce9add)\n";
    let packages = parse_paket_lock(text).expect("parses");
    let found: Vec<(&str, &str)> = packages
        .iter()
        .map(|package| (package.name.as_str(), package.version.as_str()))
        .collect();
    assert_eq!(
        found,
        [("FAKE", "5.0.0"), ("Microsoft.NETCore.Platforms", "5.0")]
    );
}

#[test]
fn julia_entries_without_a_version_are_unassessed_unless_stdlib() {
    let text = "manifest_format = \"2.0\"\n[[deps.Dates]]\nuuid = \"ade2ca70-3891-5945-98fb-dc099432e06a\"\n[[deps.Unregistered]]\nuuid = \"00000000-0000-0000-0000-000000000001\"\nrepo-url = \"https://example.com/Unregistered.jl.git\"\ngit-tree-sha1 = \"0123456789abcdef0123456789abcdef01234567\"\n[[deps.Local]]\nuuid = \"00000000-0000-0000-0000-000000000002\"\npath = \"dev/Local\"\n";
    let packages = parse_julia_manifest(text).expect("parses");
    let (findings, unassessed) = vuln::match_packages(&packages, &[]);
    assert_eq!(findings, Vec::<vuln::VulnFinding>::new());
    let reasons: Vec<(&str, &str)> = unassessed
        .iter()
        .map(|entry| (entry.package.as_str(), entry.reason))
        .collect();
    assert_eq!(
        reasons,
        [
            ("Local", vuln::REASON_PRIVATE),
            ("Unregistered", vuln::REASON_GIT)
        ]
    );
}
