use super::support::{consistency, testdata_root, unused_and_missing};
use crate::{MissingDep, UnusedDep, parse_ansible_lock};
use dx_ecosystems::Language;

#[test]
fn ansible_lock_reads_the_fixture_versions() {
    let path = testdata_root().join("ansible/mixed/ansible.lock.json");
    let lock = parse_ansible_lock(&path).expect("parse");
    assert_eq!(lock["community.docker"], "3.10.0");
}

#[test]
fn each_fixture_reports_its_unused_and_its_missing_package() {
    for (eco, case, (unused, declared_at), (missing, file, line)) in [
        (
            Language::Ansible,
            "mixed",
            ("community.general", 5),
            ("community.docker", "playbooks/site.yml", 10),
        ),
        (
            Language::Dart,
            "app",
            ("intl", 9),
            ("http_parser", "lib/app.dart", 3),
        ),
        (
            Language::Dlang,
            "mixed",
            ("mir-algorithm", 5),
            ("silly", "source/app.d", 5),
        ),
        (
            Language::Elixir,
            "mixed",
            ("telemetry", 11),
            ("plug", "lib/mixed.ex", 2),
        ),
        (
            Language::Erlang,
            "mixed",
            ("hackney", 12),
            ("ranch", "src/mixed.erl", 6),
        ),
        (
            Language::Fortran,
            "mixed",
            ("json-fortran", 5),
            ("fftpack", "src/hello.f90", 3),
        ),
        (
            Language::Haskell,
            "mixed",
            ("aeson", 10),
            ("bytestring", "src/Hello.hs", 3),
        ),
        (
            Language::Julia,
            "mixed",
            ("CSV", 7),
            ("Known", "src/Hello.jl", 3),
        ),
        (
            Language::Lua,
            "mixed",
            ("penlight", 8),
            ("lpeg", "src/mixed.lua", 3),
        ),
        (
            Language::Ocaml,
            "mixed",
            ("cmdliner", 7),
            ("yojson", "bin/dune", 3),
        ),
        (
            Language::Perl,
            "mixed",
            ("Text::CSV", 3),
            ("Try::Tiny", "lib/Hello.pm", 3),
        ),
        (
            Language::Php,
            "mixed",
            ("guzzlehttp/guzzle", 7),
            ("psr/log", "src/Hello.php", 5),
        ),
        (
            Language::Powershell,
            "mixed",
            ("PSReadLine", 6),
            ("known", "src/Hello.psm1", 2),
        ),
        (
            Language::Swift,
            "mixed",
            ("Vapor", 16),
            ("Alamofire", "Sources/App/main.swift", 1),
        ),
        (
            Language::Zig,
            "mixed",
            ("clap", 10),
            ("known", "src/main.zig", 2),
        ),
    ] {
        assert_eq!(consistency(eco, case), 0, "{eco:?}");
        let (found_unused, found_missing) = unused_and_missing(eco, case);
        assert_eq!(
            found_unused,
            [UnusedDep {
                line: declared_at,
                name: unused.to_owned(),
            }],
            "{eco:?}"
        );
        assert_eq!(
            found_missing,
            [MissingDep {
                file: file.to_owned(),
                line,
                name: missing.to_owned(),
            }],
            "{eco:?}"
        );
    }
}
