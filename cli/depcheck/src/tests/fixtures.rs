use super::support::{consistency, declared_in, testdata_root};
use crate::parse_ansible_lock;
use dx_ecosystems::Language;

#[test]
fn ansible_lock_reads_the_fixture_versions() {
    let path = testdata_root().join("ansible/mixed/ansible.lock.json");
    let lock = parse_ansible_lock(&path).expect("parse");
    assert_eq!(lock["community.docker"], "3.10.0");
}

#[test]
fn each_fixture_is_consistent_and_says_where_a_package_is_declared() {
    for (eco, case, name, line) in [
        (
            Language::Ansible,
            "mixed",
            "community.general",
            5,
        ),
        (
            Language::Dart,
            "app",
            "intl",
            9,
        ),
        (
            Language::Dlang,
            "mixed",
            "mir-algorithm",
            5,
        ),
        (
            Language::Elixir,
            "mixed",
            "telemetry",
            11,
        ),
        (
            Language::Erlang,
            "mixed",
            "hackney",
            12,
        ),
        (
            Language::Fortran,
            "mixed",
            "json-fortran",
            5,
        ),
        (
            Language::Haskell,
            "mixed",
            "aeson",
            10,
        ),
        (
            Language::Julia,
            "mixed",
            "CSV",
            7,
        ),
        (
            Language::Lua,
            "mixed",
            "penlight",
            8,
        ),
        (
            Language::Ocaml,
            "mixed",
            "cmdliner",
            7,
        ),
        (
            Language::Perl,
            "mixed",
            "Text::CSV",
            3,
        ),
        (
            Language::Php,
            "mixed",
            "guzzlehttp/guzzle",
            7,
        ),
        (
            Language::Powershell,
            "mixed",
            "PSReadLine",
            6,
        ),
        (
            Language::Swift,
            "mixed",
            "Vapor",
            16,
        ),
        (
            Language::Zig,
            "mixed",
            "clap",
            10,
        ),
    ] {
        assert_eq!(consistency(eco, case), 0, "{eco:?}");
        let lines: Vec<usize> = declared_in(eco, case)
            .into_iter()
            .filter(|dep| dep.name == name)
            .map(|dep| dep.line)
            .collect();
        assert_eq!(lines, [line], "{eco:?}");
    }
}
