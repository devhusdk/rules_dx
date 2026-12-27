use crate::consistency::load_manifest;
use crate::{
    DepcheckError, LockVersions, ecosystem::beam::parse_hex_lock, parse_ansible_lock,
    parse_cc_lock, parse_cc_lock_sha, parse_d_lock, parse_dart_lock, parse_fortran_lock,
    parse_haskell_lock, parse_julia_lock, parse_jvm_lock, parse_lua_lock, parse_nuget_lock,
    parse_ocaml_lock, parse_perl_lock, parse_php_lock, parse_powershell_lock, parse_python_lock,
    parse_ruby_lock, parse_rust_lock, parse_swift_lock, parse_zig_lock,
};
use alloc::collections::BTreeMap;
use core::error::Error;
use dx_ecosystems::Language;
use dx_error::DxError;
use dx_error::ErrorKind;
use std::io::Error as IoError;
use std::path::Path;

#[test]
fn dep_keys_per_ecosystem() {
    use crate::dep_key::normalize_dep_key;
    for (eco, want) in [
        (Language::Python, "foo_bar_baz"),
        (Language::Rust, "foo-bar.baz"),
        (Language::Js, "foo-bar.baz"),
        (Language::Ts, "foo-bar.baz"),
        (Language::Go, "foo-bar.baz"),
        (Language::Java, "foo-bar.baz"),
        (Language::Kotlin, "foo-bar.baz"),
        (Language::Scala, "foo-bar.baz"),
        (Language::Csharp, "foo-bar.baz"),
        (Language::Fsharp, "foo-bar.baz"),
        (Language::Cc, "foo_bar.baz"),
        (Language::Ruby, "foo-bar.baz"),
        (Language::Dart, "foo-bar.baz"),
        (Language::Elixir, "foo-bar.baz"),
        (Language::Erlang, "foo-bar.baz"),
    ] {
        assert_eq!(normalize_dep_key(eco, "Foo-Bar.Baz"), want, "{eco:?}");
    }
}

#[test]
fn depcheck_errors_map_to_kinds() {
    let io = || IoError::other("io");
    for (error, kind) in [
        (
            DepcheckError::UnknownEcosystem("x".to_owned()),
            ErrorKind::Usage,
        ),
        (DepcheckError::ManifestIo(io()), ErrorKind::Infra),
        (DepcheckError::LockIo(io()), ErrorKind::Infra),
        (DepcheckError::LockParse("x".to_owned()), ErrorKind::Failure),
        (DepcheckError::CcEntry, ErrorKind::Failure),
    ] {
        assert_eq!(DxError::from(error).kind(), kind);
    }
}

#[test]
fn a_broken_file_is_reported_with_its_line() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let file = dir.path().join("broken.toml");
    dx_testing::write(&file, "name = 1\n[broken\n");
    let lock = parse_rust_lock(&file).expect_err("lock");
    let manifest = load_manifest(Language::Rust, &file).expect_err("manifest");
    assert_eq!((lock.line(), manifest.line()), (Some(2), Some(2)));
}

#[test]
fn a_vcpkg_manifest_of_the_wrong_shape_is_an_error() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let file = dir.path().join("vcpkg.json");
    for (text, detail) in [
        ("[]", "the top level must be an object"),
        (
            "{\"dependencies\": {\"fmt\": \"1\"}}",
            "dependencies must be an array",
        ),
        ("{\"features\": [\"gui\"]}", "features must be an object"),
        (
            "{\"dependencies\": [\"fmt\"], \"features\": {\"gui\": [\"sdl2\"]}}",
            "features.gui must be an object",
        ),
        (
            "{\"features\": {\"gui\": {\"dependencies\": \"sdl2\"}}}",
            "features.gui.dependencies must be an array",
        ),
    ] {
        dx_testing::write(&file, text);
        let answer = crate::declares_unmanaged("vcpkg", &file);
        assert!(
            matches!(&answer, Err(DepcheckError::ManifestParse(found)) if found == detail),
            "{text}: {answer:?}"
        );
    }
}

#[test]
fn ecosystem_parse_covers_every_name() {
    for (text, eco) in [
        ("rust", Language::Rust),
        ("python", Language::Python),
        ("js", Language::Js),
        ("ts", Language::Ts),
        ("go", Language::Go),
        ("java", Language::Java),
        ("kotlin", Language::Kotlin),
        ("scala", Language::Scala),
        ("csharp", Language::Csharp),
        ("fsharp", Language::Fsharp),
        ("cc", Language::Cc),
        ("ruby", Language::Ruby),
        ("perl", Language::Perl),
        ("zig", Language::Zig),
        ("julia", Language::Julia),
        ("dart", Language::Dart),
        ("php", Language::Php),
        ("elixir", Language::Elixir),
        ("erlang", Language::Erlang),
        ("fortran", Language::Fortran),
        ("d", Language::Dlang),
        ("haskell", Language::Haskell),
        ("swift", Language::Swift),
        ("powershell", Language::Powershell),
        ("lua", Language::Lua),
        ("ocaml", Language::Ocaml),
        ("ansible", Language::Ansible),
    ] {
        assert_eq!(Language::parse(text), Some(eco), "{text}");
    }
    assert_eq!(Language::parse("node"), None);
}

#[test]
fn parser_error_paths_are_typed() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let jvm = dir.path().join("jvm_deps.toml");
    dx_testing::write(&jvm, "[[dep]]\nversion = \"1.0.0\"\n");
    let err = load_manifest(Language::Java, &jvm).expect_err("missing group/artifact");
    assert!(
        err.to_string()
            .contains("jvm dep entry without group/artifact"),
        "{err}"
    );

    let cc = dir.path().join("cc_deps.toml");
    dx_testing::write(&cc, "[[dep]]\nversion = \"1.0.0\"\n");
    let cc_err = load_manifest(Language::Cc, &cc).expect_err("missing name");
    assert!(
        cc_err.to_string().contains("cc dep entry without name"),
        "{cc_err}"
    );
}

#[test]
fn parsers_skip_unrecognized_lines() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let props = dir.path().join("Directory.Packages.props");
    dx_testing::write(
        &props,
        "<Project>\n<!-- comment -->\n<PropertyGroup><Nullable>enable</Nullable></PropertyGroup>\n<ItemGroup><PackageVersion Include=\"Foo\" Version=\"1.0.0\" /></ItemGroup>\n</Project>\n",
    );
    let deps = load_manifest(Language::Csharp, &props).expect("parse");
    assert_eq!(deps.len(), 1);
    assert_eq!(deps["foo"].spec, "1.0.0");
}

#[test]
fn parsers_tolerate_missing_sections() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let rust_lock = dir.path().join("Cargo.lock");
    dx_testing::write(&rust_lock, "[metadata]\n");
    let pkgs = parse_rust_lock(&rust_lock).expect("parse");
    assert!(pkgs.is_empty());

    let pkg = dir.path().join("package.json");
    dx_testing::write(&pkg, "{\"devDependencies\": {\"dev\": \"1\"}}");
    let deps = load_manifest(Language::Js, &pkg).expect("parse");
    assert_eq!(deps["dev"].category, "dev");

    let maven = dir.path().join("maven_install.json");
    dx_testing::write(&maven, "{\"compilation_level\": \"A\"}");
    let maven_pkgs = parse_jvm_lock(&maven).expect("parse");
    assert!(maven_pkgs.is_empty());

    let cc = dir.path().join("cc_lock.json");
    dx_testing::write(&cc, "{\"other\": {}}");
    let cc_pkgs = parse_cc_lock(&cc).expect("parse");
    assert!(cc_pkgs.is_empty());
    assert!(parse_cc_lock_sha(&cc).is_empty());

    let missing = dir.path().join("MISSING.json");
    assert!(parse_cc_lock_sha(&missing).is_empty());

    let bad = dir.path().join("bad.json");
    dx_testing::write(&bad, "{not json");
    assert!(parse_cc_lock_sha(&bad).is_empty());
}

#[test]
fn typed_errors_keep_display_and_source_chain() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let missing = dir.path().join("missing.toml");
    let err = load_manifest(Language::Rust, &missing).expect_err("missing manifest");
    assert!(err.to_string().contains("unreadable manifest"), "{err}");
    assert!(Error::source(&err).is_some(), "chains io cause");
    let bad = dir.path().join("bad.toml");
    dx_testing::write(&bad, "not = [valid");
    let bad_err = load_manifest(Language::Rust, &bad).expect_err("bad toml");
    assert!(
        bad_err.to_string().contains("unreadable manifest"),
        "{bad_err}"
    );
    assert!(Error::source(&bad_err).is_some(), "chains toml cause");
}

#[test]
fn a_broken_lock_is_never_blamed_on_the_manifest() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let broken = dir.path().join("broken.lock");
    dx_testing::write(&broken, "{ not a lock");
    let absent = dir.path().join("absent.lock");
    let flat = |parse: fn(&Path) -> Result<BTreeMap<String, String>, DepcheckError>| {
        [parse(&broken).err(), parse(&absent).err()]
    };
    let versions = |parse: fn(&Path) -> Result<LockVersions, DepcheckError>| {
        [parse(&broken).err(), parse(&absent).err()]
    };
    for (name, [malformed, missing]) in [
        ("cc", flat(parse_cc_lock)),
        ("d", flat(parse_d_lock)),
        ("dart", versions(parse_dart_lock)),
        ("julia", flat(parse_julia_lock)),
        ("jvm", flat(parse_jvm_lock)),
        ("perl", flat(parse_perl_lock)),
        ("php", flat(parse_php_lock)),
        ("python", versions(parse_python_lock)),
        ("rust", versions(parse_rust_lock)),
        ("swift", flat(parse_swift_lock)),
    ] {
        assert!(
            matches!(
                malformed,
                Some(DepcheckError::LockFile(_) | DepcheckError::LockJson(_))
            ),
            "{name}: {malformed:?}"
        );
        assert!(
            matches!(missing, Some(DepcheckError::LockIo(_))),
            "{name}: {missing:?}"
        );
    }
}

type Parse = fn(&Path) -> Result<BTreeMap<String, String>, DepcheckError>;

#[test]
fn a_lock_without_packages_or_a_version_is_an_error() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("hub.lock.json");
    let parsers: [(&str, Parse); 7] = [
        ("ansible", parse_ansible_lock),
        ("fortran", parse_fortran_lock),
        ("hex", parse_hex_lock),
        ("lua", parse_lua_lock),
        ("nuget", parse_nuget_lock),
        ("powershell", parse_powershell_lock),
        ("zig", parse_zig_lock),
    ];
    for (text, message) in [
        ("{}", "missing packages"),
        ("{\"packages\": [{\"name\": \"a\"}]}", "no version for a"),
    ] {
        dx_testing::write(&lock, text);
        for (name, parse) in parsers {
            let error = parse(&lock).expect_err(name);
            assert!(
                matches!(error, DepcheckError::LockFile(_)),
                "{name}: {error:?}"
            );
            assert!(error.to_string().contains(message), "{name}: {error}");
        }
    }
}

type Refuse = fn(&Path) -> Option<DepcheckError>;

#[test]
fn a_conflicted_file_is_refused_with_its_line() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let file = dir.path().join("conflicted");
    let refusal = |ours: &str, theirs: &str, parse: Refuse| {
        dx_testing::write(
            &file,
            format!("<<<<<<< HEAD\n{ours}\n=======\n{theirs}\n>>>>>>> branch\n"),
        );
        parse(&file).map(|error| error.to_string())
    };
    let want = "merge conflict marker on line 1; resolve the conflict first";
    let cases: [(&str, &str, &str, Refuse); 4] = [
        ("ruby", "    rake (13.0.6)", "    rake (13.1.0)", |path| {
            parse_ruby_lock(path).err()
        }),
        (
            "perl",
            "    provides:\n      Moo 2.005004",
            "    provides:\n      Moo 2.005005",
            |path| parse_perl_lock(path).err(),
        ),
        (
            "haskell",
            "constraints: any.text ==2.0.2",
            "constraints: any.text ==2.1",
            |path| parse_haskell_lock(path).err(),
        ),
        (
            "ocaml",
            "depends: [\"fmt\" {= \"0.9.0\"}]",
            "depends: [\"fmt\" {= \"0.10.0\"}]",
            |path| parse_ocaml_lock(path).err(),
        ),
    ];
    for (name, ours, theirs, parse) in cases {
        assert_eq!(
            refusal(ours, theirs, parse),
            Some(format!("unreadable lock: {want}")),
            "{name}"
        );
    }
    assert_eq!(
        refusal("gem \"rake\"", "gem \"rack\"", |path| {
            load_manifest(Language::Ruby, path).err()
        }),
        Some(format!("unreadable manifest: {want}"))
    );
}

#[test]
fn a_manifest_with_logic_is_refused_at_its_line() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("manifest");
    let cases = [
        (
            Language::Ruby,
            "gem \"rake\"\ngem \"rack\" if ENV[\"RACK\"]\n",
            2,
        ),
        (Language::Perl, "requires 'Moo';\nrequires $name;\n", 2),
        (
            Language::Lua,
            "package = \"a\"\ndependencies = rocks()\n",
            2,
        ),
        (
            Language::Elixir,
            "defmodule A do\n  use Mix.Project\n  def project do\n    [deps: deps() ++ more()]\n  end\nend\n",
            4,
        ),
        (
            Language::Swift,
            "import PackageDescription\nlet version = \"1.0.0\"\n",
            2,
        ),
    ];
    let found = cases.map(|(language, text, _)| {
        dx_testing::write(&manifest, text);
        let error = load_manifest(language, &manifest).expect_err(text);
        (language, error.line())
    });
    assert_eq!(
        found,
        cases.map(|(language, _, line)| (language, Some(line)))
    );
}
