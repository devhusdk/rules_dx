use super::consistency::RENAMED_MANIFEST;
use super::support::{exit_code, js_fixture, js_usage, usage};
use crate::{
    DepcheckError, Usage, cmd_usage, find_missing_go, find_usages, is_test_file, missing, usage,
};
use dx_ecosystems::Language;
use dx_error::DxError;
use dx_error::ErrorKind;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[test]
fn a_source_whose_name_is_not_utf8_is_scanned() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let _source = dx_test_scratch::create_non_utf8(dir.path(), "name", ".rs", |path| {
        fs::write(path, "use serde::Serialize;\n")
    })
    .expect("write");
    let usages = find_usages(Language::Rust, dir.path(), &["serde".to_owned()]).expect("scan");
    assert!(usages["serde"].src);
}

#[test]
fn a_source_with_a_byte_order_mark_counts_its_first_import() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(&dir.path().join("app.py"), "\u{feff}import requests\n");
    let usages = find_usages(Language::Python, dir.path(), &["requests".to_owned()]).expect("scan");
    assert!(usages["requests"].src);
}

#[test]
fn a_starred_manifest_matches_any_stem() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    assert!(!usage::holds(dir.path(), "*.opam"));
    fs::write(dir.path().join("app.opam"), "").expect("manifest");
    assert!(usage::holds(dir.path(), "*.opam"));
}

#[test]
fn a_symlink_back_to_an_ancestor_is_not_walked() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(&dir.path().join("src/lib.rs"), "fn main() {}\n");
    dx_os_sys_core::fs::link_dir(dir.path(), &dir.path().join("src/loop")).expect("link");
    let files = usage::collect_sources(dir.path(), None).expect("walk");
    assert_eq!(files, vec![dir.path().join("src/lib.rs")]);
    dx_testing::write(&dir.path().join("main.go"), "package main\n");
    let found = missing::go_files(dir.path()).expect("walk");
    assert_eq!(found, vec![dir.path().join("main.go")]);
}

#[test]
fn an_unreadable_go_source_fails_the_missing_scan() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("go.mod");
    dx_testing::write(&manifest, "module example.com/app\n\ngo 1.22\n");
    let locked = dir.path().join("main.go");
    let partner = dir.path().join("partner");
    fs::create_dir_all(&partner).expect("partner");
    dx_os_sys_core::fs::link_dir(&partner, &locked).expect("link");
    fs::remove_dir(&partner).expect("remove partner");
    dx_os_sys_core::fs::link_dir(&locked, &partner).expect("link back");
    let found = find_missing_go(&manifest, dir.path(), &[]);
    assert_unreadable_sources(found.expect_err("unreadable source"), &locked);
}

#[test]
fn a_source_path_that_is_not_a_directory_fails_the_listing() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let locked = dir.path().join("src");
    dx_testing::write(&locked, "package main\n");
    let listed = usage::list_dir(&locked);
    assert_unreadable_sources(listed.expect_err("not a directory"), &locked);
}

#[test]
fn a_source_path_that_is_a_directory_fails_the_read() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let locked = dir.path().join("locked.rs");
    fs::create_dir_all(&locked).expect("mkdir");
    let read = usage::read_source(&locked);
    assert_unreadable_sources(read.expect_err("directory read as source"), &locked);
}

#[test]
fn a_qt_translation_is_not_read_as_typescript() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    for (name, text, read) in [
        ("de.ts", "<?xml version=\"1.0\"?>\n<!DOCTYPE TS>\n", false),
        ("app.ts", "import x from \"x\";\n", true),
    ] {
        let path = dir.path().join(name);
        dx_testing::write(&path, text);
        let source = usage::read_source(&path).expect("read");
        assert_eq!(source.is_some(), read, "{name}");
    }
}

fn assert_unreadable_sources(error: DepcheckError, path: &Path) {
    assert!(
        matches!(&error, DepcheckError::SourcesIo { path: at, .. } if at == path),
        "{error:?}"
    );
    let message = error.to_string();
    assert!(message.contains(&path.display().to_string()), "{message}");
    assert_eq!(DxError::from(error).kind(), ErrorKind::Infra);
}

#[test]
fn a_test_file_is_told_from_a_source_in_every_ecosystem() {
    let mut untested: HashSet<Language> = Language::ALL.into_iter().collect();
    for (eco, tests, sources) in [
        (
            Language::Rust,
            vec![
                "tests/a.rs",
                "a/tests/a.rs",
                "benches/a.rs",
                "src/a_test.rs",
                "src/a_tests.rs",
                "src/test.rs",
                "src/tests.rs",
            ],
            vec!["src/latest.rs", "src/contest.rs", "src/testing.rs"],
        ),
        (
            Language::Python,
            vec!["test_a.py", "a_test.py", "tests/conftest.py"],
            vec!["a.py", "latest_a.py", "contests/a.py"],
        ),
        (
            Language::Go,
            vec!["a_test.go", "test/a.go", "tests/a.go"],
            vec!["a.go", "latest/a.go"],
        ),
        (
            Language::Java,
            vec!["ATest.java", "src/Test/A.java", "tests/A.java"],
            vec!["src/main/A.java", "src/latest/A.java"],
        ),
        (
            Language::Csharp,
            vec!["ATests.cs", "Test/A.cs", "tests/A.cs"],
            vec!["src/A.cs"],
        ),
        (
            Language::Kotlin,
            vec!["ATest.kt", "src/Test/A.kt", "tests/A.kt"],
            vec!["src/main/A.kt", "src/latest/A.kt"],
        ),
        (
            Language::Scala,
            vec!["ATest.scala", "src/Test/A.scala", "tests/A.scala"],
            vec!["src/main/A.scala", "src/latest/A.scala"],
        ),
        (
            Language::Fsharp,
            vec!["ATests.fs", "Test/A.fs", "tests/A.fs"],
            vec!["src/A.fs"],
        ),
        (
            Language::Cc,
            vec!["a_Test.cc", "Test/a.cc", "tests/a.cc"],
            vec!["src/a.cc"],
        ),
        (
            Language::Js,
            vec![
                "a.test.js",
                "a.test.mjs",
                "a.test.jsx",
                "__tests__/a.js",
                "tests/a.js",
            ],
            vec!["a.js", "test.js", "a.test/b.js", "a.latest.js"],
        ),
        (
            Language::Ts,
            vec![
                "a.test.ts",
                "a.test.mts",
                "a.test.cts",
                "a.test.tsx",
                "__tests__/a.ts",
                "tests/a.ts",
            ],
            vec!["a.ts", "test.ts", "contests/a.ts"],
        ),
        (
            Language::Dart,
            vec!["a_test.dart", "test/a.dart", "integration_test/a.dart"],
            vec!["lib/a.dart"],
        ),
        (
            Language::Ruby,
            vec!["a_spec.rb", "a_test.rb", "tests/a.rb"],
            vec!["a.rb"],
        ),
        (
            Language::Julia,
            vec!["runtests.jl", "test/a.jl", "tests/a.jl"],
            vec!["src/a.jl"],
        ),
        (
            Language::Zig,
            vec!["a_test.zig", "test/a.zig", "tests/a.zig"],
            vec!["src/a.zig"],
        ),
        (
            Language::Php,
            vec!["ATest.php", "tests/A.php", "Tests/A.php"],
            vec!["src/A.php"],
        ),
        (
            Language::Fortran,
            vec!["a_test.f90", "test/a.f90", "tests/a.f90"],
            vec!["src/a.f90"],
        ),
        (
            Language::Dlang,
            vec!["a_test.d", "test/a.d", "tests/a.d"],
            vec!["source/a.d", "source/latest/a.d"],
        ),
        (
            Language::Haskell,
            vec![
                "ASpec.hs",
                "ATest.hs",
                "ATests.hs",
                "test/A.hs",
                "tests/A.hs",
            ],
            vec!["src/A.hs"],
        ),
        (
            Language::Swift,
            vec!["Tests/A.swift", "ATests.swift"],
            vec!["Sources/A.swift"],
        ),
        (
            Language::Powershell,
            vec!["A.Tests.ps1", "tests/A.ps1"],
            vec!["A.ps1"],
        ),
        (
            Language::Lua,
            vec!["a_spec.lua", "spec/a.lua", "tests/a.lua"],
            vec!["a.lua"],
        ),
        (
            Language::Ocaml,
            vec!["test/dune", "tests/dune"],
            vec!["bin/dune"],
        ),
        (
            Language::Ansible,
            vec!["test/play.yml", "tests/play.yml"],
            vec!["roles/a/tasks/main.yml"],
        ),
        (
            Language::Perl,
            vec!["a.t", "t/A.pm", "xt/A.pm"],
            vec!["lib/A.pm"],
        ),
        (
            Language::Elixir,
            vec!["a_test.exs", "test/a.ex"],
            vec!["lib/a.ex"],
        ),
        (
            Language::Erlang,
            vec!["a_SUITE.erl", "test/a.erl"],
            vec!["src/a.erl"],
        ),
    ] {
        for (paths, want) in [(tests, true), (sources, false)] {
            for path in paths {
                assert_eq!(is_test_file(eco, Path::new(path)), want, "{eco:?} {path}");
            }
        }
        let _first = untested.remove(&eco);
    }
    assert_eq!(untested, HashSet::new());
}

#[test]
fn build_output_and_vendored_directories_are_no_sources() {
    for dir in [
        ".git",
        "node_modules",
        "target",
        ".dart_tool",
        "bazel-out",
        "a/target",
    ] {
        let rel = format!("{dir}/a.rs");
        assert!(
            !hits(Language::Rust, &rel, "use anyhow::Result;\n", "anyhow"),
            "{dir}"
        );
    }
    assert!(hits(
        Language::Rust,
        "bazel/targets/a.rs",
        "use anyhow::Result;\n",
        "anyhow"
    ));
}

#[test]
fn an_elixir_package_is_found_by_its_module_names() {
    for (dep, text, want) in [
        ("gen_stage", "use GenStage\n", true),
        ("gen_stage", "use Gen\n", true),
        ("gen_stage", "GenStage.call(pid, :go)\n", true),
        ("gen_stage", "use GenStages\n", false),
        ("jason", "alias Jason\n", true),
        ("jason", "# Jason is not used\n", false),
    ] {
        assert_eq!(
            hits(Language::Elixir, "lib/a.ex", text, dep),
            want,
            "{dep}: {text}"
        );
    }
}

#[test]
fn usage_rust_names_what_is_wrong_with_each_declaration() {
    const BUILD: (&str, &str) = ("build.rs", "fn main() { foo::x(); }\n");
    const LIB: (&str, &str) = ("src/lib.rs", "pub fn f() { foo::x(); }\n");
    const TEST: (&str, &str) = ("tests/it.rs", "fn t() { foo::x(); }\n");
    let twice = "[dependencies]\nfoo = \"1\"\n\n[dev-dependencies]\nfoo = \"1\"\n";
    let prod = "[dependencies]\nfoo = \"1\"\n";
    let dev = "[dev-dependencies]\nfoo = \"1\"\n";
    let build = "[build-dependencies]\nfoo = \"1\"\n";
    let optional = "[dependencies]\nfoo = { version = \"1\", optional = true }\n";
    let platform = "[target.'cfg(windows)'.dependencies]\nfoo = \"1\"\n";
    for (manifest, sources, want) in [
        (prod, vec![LIB], None),
        (prod, vec![LIB, TEST, BUILD], None),
        (prod, vec![TEST, BUILD], None),
        (dev, vec![TEST], None),
        (build, vec![BUILD], None),
        (twice, vec![LIB, TEST], None),
        (twice, vec![TEST], Some("used only by tests (move to dev)")),
        (prod, vec![TEST], Some("used only by tests (move to dev)")),
        (
            prod,
            vec![BUILD],
            Some("used only by build tooling (move to build-dependencies)"),
        ),
        (prod, vec![], Some("unused declaration 'foo'")),
        (optional, vec![], Some("unused optional declaration 'foo'")),
        (
            platform,
            vec![],
            Some("unused platform-specific declaration 'foo'"),
        ),
    ] {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        dx_testing::write(&dir.path().join("Cargo.toml"), manifest);
        for &(rel, text) in &sources {
            dx_testing::write(&dir.path().join(rel), text);
        }
        let mut out = String::new();
        let mut err = String::new();
        let code = exit_code(cmd_usage(
            Language::Rust,
            &dir.path().join("Cargo.toml"),
            dir.path(),
            &mut out,
            &mut err,
        ));
        assert_eq!(
            code,
            i32::from(want.is_some()),
            "{manifest}{sources:?}: {err}"
        );
        assert_eq!(
            err.contains(want.unwrap_or("FAIL")),
            want.is_some(),
            "{err}"
        );
        assert_eq!(out.is_empty(), want.is_some(), "{out}");
    }
}

#[test]
fn d_and_fortran_usage_patterns() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("a.d"),
        "import std.stdio, vibe.core;\nimport x = mir.ndslice;\n// import nope.a;\n",
    );
    dx_testing::write(&dir.path().join("test/t.d"), "import silly;\n");
    let names: Vec<String> = ["vibe-d", "mir-algorithm", "silly", "nope"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Dlang, dir.path(), &names).expect("usages");
    assert!(hits["vibe-d"].src);
    assert!(!hits["mir-algorithm"].src);
    assert!(hits["silly"].test && !hits["silly"].src);
    assert!(!hits["nope"].src);
    dx_testing::write(
        &dir.path().join("m.f90"),
        "USE Stdlib_Ascii\nuse, intrinsic :: iso_c_binding\nuse stdlibx\n",
    );
    let fortran_names: Vec<String> = ["stdlib", "iso-c-binding"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let fortran_hits = find_usages(Language::Fortran, dir.path(), &fortran_names).expect("usages");
    assert!(fortran_hits["stdlib"].src);
    assert!(fortran_hits["iso-c-binding"].src);
}

#[test]
fn find_usages_reads_only_source_suffixes() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("notes.txt"),
        "fn main() { codegen::run(); }\n",
    );
    let dep = ["codegen".to_owned()];
    let skipped = find_usages(Language::Rust, dir.path(), &dep).expect("usages");
    assert!(!skipped["codegen"].src && !skipped["codegen"].test);
    dx_testing::write(
        &dir.path().join("notes.rs"),
        "fn main() { codegen::run(); }\n",
    );
    let read = find_usages(Language::Rust, dir.path(), &dep).expect("usages");
    assert!(read["codegen"].src);
}

#[test]
fn source_files_without_a_quality_extension_are_read() {
    for (eco, file, text, dep) in [
        (
            Language::Ansible,
            "plugins/modules/x.py",
            "from ansible_collections.community.general.plugins.module_utils.mh import X\n",
            "community.general",
        ),
        (
            Language::Ansible,
            "plugins/modules/x.ps1",
            "#AnsibleRequires -PowerShell ansible_collections.ansible.windows.plugins.module_utils.Y\n",
            "ansible.windows",
        ),
        (
            Language::Ansible,
            "plugins/module_utils/x.cs",
            "using ansible_collections.ansible.windows.plugins.module_utils.Z;\n",
            "ansible.windows",
        ),
        (
            Language::Cc,
            "a.go",
            "package a\n\n// #include <zlib.h>\nimport \"C\"\n",
            "zlib",
        ),
        (Language::Dlang, "a.di", "import silly;\n", "silly"),
        (Language::Fortran, "a.F90", "use stdlib\n", "stdlib"),
        (Language::Fsharp, "a.fsi", "open Argu\n", "Argu"),
        (Language::Haskell, "A.lhs", "import Data.Text\n", "text"),
        (Language::Perl, "app.psgi", "use Plack;\n", "Plack"),
        (Language::Ocaml, "dune", "(libraries fmt)\n", "fmt"),
        (
            Language::Dart,
            "analysis_options.yaml",
            "include: package:lints/core.yaml\n",
            "lints",
        ),
    ] {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        dx_testing::write(&dir.path().join(file), text);
        let found = find_usages(eco, dir.path(), &[dep.to_owned()]).expect("usages");
        assert!(found[dep].src, "{file}");
    }
}

#[test]
fn a_package_used_only_in_a_module_or_component_file_is_used() {
    let script = "<script lang=\"ts\">\n  import pad from \"left-pad\";\n</script>\n";
    let deps = ["left-pad".to_owned(), "right-pad".to_owned()];
    for (file, text) in [
        ("a.mts", "import pad from \"left-pad\";\n"),
        ("a.cts", "import pad = require(\"left-pad\");\n"),
        ("A.vue", script),
        ("A.svelte", script),
        (
            "A.astro",
            "---\nimport pad from \"left-pad\";\n---\n<p>hi</p>\n",
        ),
        (
            "A.mdx",
            "import pad from \"left-pad\";\n\n# Hi\n\n{pad(\"a\", 2)}\n",
        ),
    ] {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        dx_testing::write(&dir.path().join(file), text);
        let found = find_usages(Language::Js, dir.path(), &deps).expect("usages");
        assert!(found["left-pad"].src, "{file}");
        assert!(!found["right-pad"].src, "{file}");
    }
}

#[test]
fn an_import_in_fenced_mdx_code_is_neither_used_nor_missing() {
    const IMPORT: &str = "import pad from \"left-pad\";";
    let names = ["left-pad".to_owned()];
    for (before, after, line) in [
        ("", "", Some(1)),
        ("```js\n", "\n```\n", None),
        ("~~~js\n", "\n~~~\n", None),
        ("```js\n", "", None),
        ("```js\r\n", "\r\n```\r\n", None),
        ("```js\nx\n```\n\n", "\n", Some(5)),
        ("```js\r\nx\r\n```\r\n\r\n", "\r\n", Some(5)),
        ("```js\nx\n   ```\n", "\n", Some(4)),
        ("```js\nx\n    ```\n", "\n", None),
        ("```js\nx\n`````\n", "\n", Some(4)),
        ("````js\nx\n```\n", "\n", None),
        ("```js\nx\n``` y\n", "\n", None),
        ("```js\nx\n~~~\n", "\n", None),
        ("```x``` is code\n\n", "\n", Some(3)),
        ("- item\n\n  ```js\n  ", "\n  ```\n", None),
        ("1. ```js\n   ", "\n   ```\n", None),
        ("-\t```js\n\t", "\n\t```\n", None),
        ("- ```js\n  x\n\n", "\n", Some(4)),
        ("> ```js\n> ", "\n> ```\n", None),
        ("> ```js\n> x\n\n", "\n", Some(4)),
        (
            "<Tabs>\n    ```js\n    x\n    ```\n</Tabs>\n\n",
            "\n",
            Some(7),
        ),
        ("<Tabs>\n```js\n", "\n```\n</Tabs>\n", None),
    ] {
        let text = format!("{before}{IMPORT}{after}");
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        dx_testing::write(&dir.path().join("A.mdx"), &text);
        let used = find_usages(Language::Js, dir.path(), &names).expect("usages");
        assert_eq!(used["left-pad"].src, line.is_some(), "{text:?}");
        let imports =
            usage::find_first_imports(Language::Js, dir.path(), "", &names).expect("imports");
        assert_eq!(
            imports.get("left-pad").cloned(),
            line.map(|number| ("A.mdx".to_owned(), number)),
            "{text:?}"
        );
    }
}

#[test]
fn find_usages_rust_and_python() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(&dir.path().join("src/lib.rs"), "use anyhow::Result;\n");
    dx_testing::write(&dir.path().join("src/main.py"), "import pytest\n");
    let rust_hits =
        find_usages(Language::Rust, dir.path(), &["anyhow".to_owned()]).expect("usages");
    assert!(rust_hits["anyhow"].src);
    let py_hits =
        find_usages(Language::Python, dir.path(), &["pytest".to_owned()]).expect("usages");
    assert!(py_hits["pytest"].src);
}

#[test]
fn find_usages_walks_odd_files() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(&dir.path().join("notes.txt"), "not a source\n");
    dx_testing::write(
        &dir.path().join("build.rs"),
        "fn main() { codegen::run(); }\n",
    );
    dx_testing::write(&dir.path().join("lib.rb"), "require 'rspec'\n");
    let _odd = dx_test_scratch::create_non_utf8(dir.path(), "bad", "", |path| {
        fs::write(path, "fn odd() {}\n")
    })
    .expect("odd name");
    let rust_hits =
        find_usages(Language::Rust, dir.path(), &["codegen".to_owned()]).expect("usages");
    assert!(rust_hits["codegen"].build);
    let ruby_hits = find_usages(Language::Ruby, dir.path(), &["rspec".to_owned()]).expect("usages");
    assert!(ruby_hits["rspec"].src);
    let missing_root = dir.path().join("MISSING_DIR");
    let none = find_usages(Language::Rust, &missing_root, &["anyhow".to_owned()]).expect("empty");
    assert!(!none["anyhow"].src);
}

#[test]
fn haskell_usage_covers_import_forms() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("A.hs"),
        "import qualified Data.Text.IO as T\n",
    );
    dx_testing::write(&dir.path().join("B.hs"), "import Data.Map (Map)\n");
    dx_testing::write(
        &dir.path().join("C.hs"),
        "import \"acme-widgets\" Acme.Widgets\n",
    );
    dx_testing::write(&dir.path().join("test/D.hs"), "import Test.Hspec\n");
    dx_testing::write(
        &dir.path().join("E.hs"),
        "import Data.TextFoo\n-- import Data.Set\n",
    );
    let names: Vec<String> = ["text", "containers", "acme-widgets", "hspec"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Haskell, dir.path(), &names).expect("usages");
    assert!(hits["text"].src && hits["containers"].src && hits["acme-widgets"].src);
    assert!(hits["hspec"].test && !hits["hspec"].src);
}

fn hits(eco: Language, rel: &str, text: &str, dep: &str) -> bool {
    let usage = usage_of(eco, &[(rel, text)], dep);
    usage.src || usage.test || usage.build
}

#[test]
fn js_usage_requires_concrete_dependency_also_declared_as_peer() {
    let manifest = r#"{"dependencies":{"react":"^18.0.0"},"peerDependencies":{"react":">=16"}}"#;
    let unused = js_fixture(manifest, &[("react", "18.2.0")], "export const x = 1;\n");
    let (code, err) = js_usage(unused.path());
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("react"), "{err}");

    let used = js_fixture(
        manifest,
        &[("react", "18.2.0")],
        "import { createElement } from 'react';\nexport const x = createElement;\n",
    );
    assert_eq!(js_usage(used.path()).0, 0);

    let peer_only = js_fixture(
        r#"{"peerDependencies":{"react":">=16"}}"#,
        &[],
        "export const x = 1;\n",
    );
    assert_eq!(js_usage(peer_only.path()).0, 0);
}

#[test]
fn julia_usage_covers_using_import_and_lists() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("a.jl"),
        "using A, B\nimport C: x\nusing D.Sub\nimport EE\n",
    );
    dx_testing::write(&dir.path().join("test/runtests.jl"), "using T\n");
    let names: Vec<String> = ["A", "B", "C", "D", "E", "T"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Julia, dir.path(), &names).expect("usages");
    for name in ["A", "B", "C", "D"] {
        assert!(hits[name].src, "{name}");
    }
    assert!(!hits["E"].src);
    assert!(hits["T"].test && !hits["T"].src);
}

#[test]
fn lua_usage_covers_require_forms() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("a.lua"),
        "local s = require(\"socket.http\")\n",
    );
    dx_testing::write(&dir.path().join("b.lua"), "local c = require 'cjson'\n");
    dx_testing::write(&dir.path().join("spec/c_spec.lua"), "require(\"busted\")\n");
    dx_testing::write(
        &dir.path().join("d.lua"),
        "-- x\nlocal z = require(\"socketx\")\n",
    );
    dx_testing::write(
        &dir.path().join("e.lua"),
        "require('pl.path')\nrequire('lfs')\nrequire('posix')\n",
    );
    let names: Vec<String> = [
        "luasocket",
        "lua-cjson",
        "busted",
        "other",
        "penlight",
        "luafilesystem",
        "luaposix",
    ]
    .iter()
    .map(|name| (*name).to_owned())
    .collect();
    let hits = find_usages(Language::Lua, dir.path(), &names).expect("usages");
    assert!(hits["luasocket"].src);
    assert!(hits["lua-cjson"].src);
    assert!(hits["busted"].test && !hits["busted"].src);
    for renamed in ["penlight", "luafilesystem", "luaposix"] {
        assert!(hits[renamed].src, "{renamed}");
    }
    assert!(!hits["other"].src);
}

#[test]
fn ocaml_usage_reads_libraries_and_pps() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("a/dune"),
        "(library\n (name a)\n (libraries base lwt.unix)\n (preprocess (pps ppx_deriving.show)))\n",
    );
    dx_testing::write(
        &dir.path().join("test/dune"),
        "(test (libraries alcotest))\n",
    );
    let names: Vec<String> = ["lwt", "ppx_deriving", "alcotest", "bas"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Ocaml, dir.path(), &names).expect("usages");
    assert!(hits["lwt"].src);
    assert!(hits["ppx_deriving"].src);
    assert!(hits["alcotest"].test && !hits["alcotest"].src);
    assert!(!hits["bas"].src);
}

#[test]
fn parity_usage_truth_table() {
    for eco in [
        Language::Rust,
        Language::Python,
        Language::Js,
        Language::Ts,
        Language::Go,
        Language::Java,
        Language::Kotlin,
        Language::Scala,
        Language::Csharp,
        Language::Fsharp,
        Language::Cc,
    ] {
        let (ok_code, _) = usage(eco, "ok_used");
        assert_eq!(ok_code, 0, "{eco:?} ok_used usage");
        let (stale_code, _) = usage(eco, "stale");
        assert_eq!(stale_code, 0, "{eco:?} stale usage");
        let (unused_code, _) = usage(eco, "unused");
        assert_eq!(unused_code, 1, "{eco:?} unused usage");
        let (trans_code, _) = usage(eco, "transitive_shared");
        assert_eq!(trans_code, 0, "{eco:?} transitive usage");
        let (plat_code, _) = usage(eco, "platform_optional");
        assert_eq!(plat_code, 0, "{eco:?} platform usage");
        let (plat_unused_code, _) = usage(eco, "platform_optional_unused");
        assert_eq!(plat_unused_code, 1, "{eco:?} platform unused");
        let (cat_ok_code, _) = usage(eco, "category_ok");
        assert_eq!(cat_ok_code, 0, "{eco:?} category_ok usage");
        let (cat_code, cat_err) = usage(eco, "category");
        if matches!(
            eco,
            Language::Csharp
                | Language::Fsharp
                | Language::Java
                | Language::Kotlin
                | Language::Scala
        ) {
            assert_eq!(cat_code, 0, "{eco:?} has no test-only group: {cat_err}");
            continue;
        }
        assert_eq!(cat_code, 1, "{eco:?} category usage");
        assert!(
            cat_err.contains("category error"),
            "{eco:?} category error text: {cat_err}"
        );
    }
}

#[test]
fn perl_usage_covers_use_require_and_parent() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(&dir.path().join("a.pm"), "use Foo::Bar qw(x);\n");
    dx_testing::write(&dir.path().join("b.pl"), "require Baz;\n");
    dx_testing::write(&dir.path().join("c.pm"), "use parent -norequire, 'Qux';\n");
    dx_testing::write(&dir.path().join("t/d.t"), "use Test::More;\n");
    dx_testing::write(&dir.path().join("e.pm"), "use Foo::BarBaz;\n# use Nope;\n");
    let names: Vec<String> = ["Foo::Bar", "Baz", "Qux", "Test::More", "Nope"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Perl, dir.path(), &names).expect("usages");
    assert!(hits["Foo::Bar"].src);
    assert!(hits["Baz"].src);
    assert!(hits["Qux"].src);
    assert!(hits["Test::More"].test && !hits["Test::More"].src);
    assert!(!hits["Nope"].src);
}

#[test]
fn php_usage_covers_namespaces() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("a.php"),
        "<?php\nuse GuzzleHttp\\Client;\n",
    );
    dx_testing::write(
        &dir.path().join("b.php"),
        "<?php\nuse Symfony\\Component\\Console\\Application;\n",
    );
    dx_testing::write(
        &dir.path().join("c.php"),
        "<?php\n$x = new \\Monolog\\Logger('c');\n",
    );
    dx_testing::write(
        &dir.path().join("tests/dTest.php"),
        "<?php\nuse Mockery\\Mock;\n",
    );
    dx_testing::write(
        &dir.path().join("e.php"),
        "<?php\n// use Symfony\\Component\\Process\\Process;\n",
    );
    let names: Vec<String> = [
        "guzzlehttp/guzzle",
        "symfony/console",
        "monolog/monolog",
        "mockery/mockery",
        "symfony/process",
    ]
    .iter()
    .map(|name| (*name).to_owned())
    .collect();
    let hits = find_usages(Language::Php, dir.path(), &names).expect("usages");
    assert!(hits["guzzlehttp/guzzle"].src);
    assert!(hits["symfony/console"].src);
    assert!(hits["monolog/monolog"].src);
    assert!(hits["mockery/mockery"].test && !hits["mockery/mockery"].src);
    assert!(!hits["symfony/process"].src);
}

#[test]
fn powershell_usage_covers_import_using_and_requires() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("a.ps1"),
        "Import-Module 'Foo.Bar' -Force\n",
    );
    dx_testing::write(&dir.path().join("b.psm1"), "using module Baz\n");
    dx_testing::write(&dir.path().join("c.ps1"), "#Requires -Modules Qux, Other\n");
    dx_testing::write(&dir.path().join("d.Tests.ps1"), "Import-Module Pester\n");
    dx_testing::write(
        &dir.path().join("e.ps1"),
        "Import-Module Foo.BarBaz\n# Import-Module Nope\n",
    );
    let names: Vec<String> = ["Foo.Bar", "Baz", "Other", "Pester", "Nope", "Foo"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Powershell, dir.path(), &names).expect("usages");
    assert!(hits["Foo.Bar"].src);
    assert!(hits["Baz"].src);
    assert!(hits["Other"].src);
    assert!(hits["Pester"].test && !hits["Pester"].src);
    assert!(!hits["Nope"].src);
    assert!(!hits["Foo"].src);
}

#[test]
fn swift_usage_covers_import_forms() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(&dir.path().join("a.swift"), "import Foo\n");
    dx_testing::write(
        &dir.path().join("b.swift"),
        "@_exported import struct Bar.Thing\n",
    );
    dx_testing::write(&dir.path().join("Tests/c.swift"), "@testable import Baz\n");
    dx_testing::write(
        &dir.path().join("d.swift"),
        "import FooBar\n// import Nope\n",
    );
    let names: Vec<String> = ["Foo", "Bar", "Baz", "Nope"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Swift, dir.path(), &names).expect("usages");
    assert!(hits["Foo"].src && hits["Bar"].src);
    assert!(hits["Baz"].test && !hits["Baz"].src);
    assert!(!hits["Nope"].src);
}

#[test]
fn usage_cmd_error_paths() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("Cargo.toml");
    dx_testing::write(&man, "[dependencies]\nanyhow = \"1\"\n");
    let src = dir.path().join("src");
    dx_testing::write(&src.join("lib.rs"), "use anyhow::Result;\n");
    let mut out = String::new();
    let mut err = String::new();

    let code = exit_code(cmd_usage(
        Language::Rust,
        &dir.path().join("MISSING.toml"),
        &src,
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 2);
    assert!(err.contains("manifest missing"), "{err}");

    err.clear();
    let missing_dir_code = exit_code(cmd_usage(
        Language::Rust,
        &man,
        &dir.path().join("MISSING_DIR"),
        &mut out,
        &mut err,
    ));
    assert_eq!(missing_dir_code, 2);
    assert!(err.contains("sources missing"), "{err}");

    err.clear();
    let bad = dir.path().join("bad.toml");
    dx_testing::write(&bad, "not = [valid");
    let error = cmd_usage(Language::Rust, &bad, &src, &mut out, &mut err).expect_err("bad");
    assert_eq!(error.kind(), ErrorKind::Failure);
    assert!(err.contains("unreadable manifest"), "{err}");
}

#[test]
fn usage_matches_renamed_crate_by_alias() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("Cargo.toml");
    dx_testing::write(&man, RENAMED_MANIFEST);
    dx_testing::write(&dir.path().join("src/lib.rs"), "use json::Value;\n");
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_usage(
        Language::Rust,
        &man,
        dir.path(),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
}

fn usage_of(eco: Language, files: &[(&str, &str)], dep: &str) -> Usage {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    for &(rel, text) in files {
        dx_testing::write(&dir.path().join(rel), text);
    }
    find_usages(eco, dir.path(), &[dep.to_owned()]).expect("usages")[dep]
}

#[test]
fn usage_patterns_cc_include() {
    assert!(!hits(
        Language::Cc,
        "a.cc",
        "#include \"zlib_wrapper.h\"\n",
        "zlib"
    ));
    assert!(hits(Language::Cc, "a.cc", "#include <zlib.h>\n", "zlib"));
    assert!(hits(
        Language::Cc,
        "a.cc",
        "#include <zlib/zlib.h>\n",
        "zlib"
    ));
    assert!(hits(
        Language::Cc,
        "a.cc",
        "#include \"greet/greet.h\"\n",
        "greet"
    ));
}

#[test]
fn usage_patterns_js_subpath_and_side_effect() {
    assert!(hits(
        Language::Js,
        "a.js",
        "import debounce from 'lodash/debounce';\n",
        "lodash"
    ));
    assert!(hits(
        Language::Ts,
        "a.ts",
        "const x = require(\"@scope/pkg/sub\");\n",
        "@scope/pkg"
    ));
    assert!(hits(Language::Js, "a.js", "import 'pkg';\n", "pkg"));
    assert!(hits(
        Language::Js,
        "a.js",
        "const m = await import('pkg/x');\n",
        "pkg"
    ));
    assert!(!hits(
        Language::Js,
        "a.js",
        "import x from 'lodash-es';\n",
        "lodash"
    ));
    assert!(!hits(
        Language::Js,
        "a.js",
        "import d from 'lodash.debounce';\n",
        "lodash"
    ));
}

#[test]
fn usage_patterns_jvm_group_and_artifact() {
    assert!(!hits(
        Language::Java,
        "A.java",
        "import org.foo.other.X;\n",
        "org.foo:core"
    ));
    assert!(!hits(
        Language::Java,
        "A.java",
        "import a.core.B;\n",
        "org.foo:core"
    ));
    assert!(hits(
        Language::Java,
        "A.java",
        "import org.foo.core.X;\n",
        "org.foo:core"
    ));
    assert!(hits(
        Language::Java,
        "A.java",
        "import org.junit.Test;\n",
        "junit:junit"
    ));
    assert!(hits(
        Language::Java,
        "A.java",
        "import static org.foo.core.X.y;\n",
        "org.foo:core"
    ));
    assert!(hits(
        Language::Scala,
        "A.scala",
        "import zio._\n",
        "dev.zio:zio"
    ));
    assert!(hits(
        Language::Scala,
        "A.scala",
        "import zio.{ZIO, Console}\n",
        "dev.zio:zio"
    ));
    assert!(hits(
        Language::Scala,
        "A.scala",
        "import upickle.default._\n",
        "com.lihaoyi:upickle"
    ));
    assert!(!hits(
        Language::Scala,
        "A.scala",
        "import other.zio.X\n",
        "dev.zio:zio"
    ));
    assert!(hits(
        Language::Kotlin,
        "A.kt",
        "import example.greet.Greeter\n",
        "example:greet"
    ));
}

#[test]
fn usage_patterns_root_under_tests_dir_stays_src() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let root = dir.path().join("tests/fixtures/x");
    dx_testing::write(&root.join("src/lib.rs"), "use anyhow::Result;\n");
    let usage =
        find_usages(Language::Rust, &root, &["anyhow".to_owned()]).expect("usages")["anyhow"];
    assert!(usage.src && !usage.test);
}

#[test]
fn usage_patterns_rust_local_module_shadows_crate() {
    assert!(!hits(
        Language::Rust,
        "src/lib.rs",
        "mod config;\nfn f() { config::load(); }\n",
        "config"
    ));
    assert!(!hits(
        Language::Rust,
        "src/lib.rs",
        "pub(crate) mod config {\n}\nuse config::X;\n",
        "config"
    ));
    assert!(!hits(
        Language::Rust,
        "src/lib.rs",
        "fn f() { crate::config::x(); self::config::y(); }\n",
        "config"
    ));
    assert!(hits(
        Language::Rust,
        "src/lib.rs",
        "mod config;\nextern crate config;\n",
        "config"
    ));
    assert!(hits(
        Language::Rust,
        "src/lib.rs",
        "mod config;\nfn f() { ::config::x(); }\n",
        "config"
    ));
    assert!(hits(
        Language::Rust,
        "src/lib.rs",
        "use config::X;\n",
        "config"
    ));
    assert!(hits(
        Language::Rust,
        "src/lib.rs",
        "fn f() {\nanyhow::bail!(\"x\");\n}\n",
        "anyhow"
    ));
}

#[test]
fn usage_patterns_rust_test_file_detection() {
    for rel in ["src/latest.rs", "src/contest.rs"] {
        let usage = usage_of(Language::Rust, &[(rel, "use anyhow::Result;\n")], "anyhow");
        assert!(usage.src && !usage.test, "{rel}");
    }
    for rel in [
        "src/tests.rs",
        "src/x_test.rs",
        "tests/a.rs",
        "benches/b.rs",
    ] {
        let usage = usage_of(Language::Rust, &[(rel, "use anyhow::Result;\n")], "anyhow");
        assert!(usage.test && !usage.src, "{rel}");
    }
    let usage = usage_of(
        Language::Rust,
        &[("src/helpers.rs", "#![cfg(test)]\nuse anyhow::Result;\n")],
        "anyhow",
    );
    assert!(usage.test && !usage.src);
}

#[test]
fn usage_python_prod_and_dev_dep_used_only_by_tests() {
    for (src, want) in [("x = 1\n", 1), ("import foo\n", 0)] {
        let dir = dx_test_scratch::tempdir("dx-depcheck-");
        dx_testing::write(
            &dir.path().join("pyproject.toml"),
            "[project]\nname = \"hello\"\ndependencies = [\"foo\"]\n\n[dependency-groups]\ndev = [\"foo\"]\n",
        );
        dx_testing::write(&dir.path().join("src/mod.py"), src);
        dx_testing::write(&dir.path().join("tests/test_it.py"), "import foo\n");
        let mut out = String::new();
        let mut err = String::new();
        let code = exit_code(cmd_usage(
            Language::Python,
            &dir.path().join("pyproject.toml"),
            dir.path(),
            &mut out,
            &mut err,
        ));
        assert_eq!(code, want, "{err}");
        assert_eq!(err.contains("used only by tests"), want == 1, "{err}");
    }
}

#[test]
fn zig_usage_covers_dependency_calls_and_imports() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("build.zig"),
        "const d = b.lazyDependency(\"lz\", .{});\n",
    );
    dx_testing::write(&dir.path().join("a.zig"), "const x = @import(\"imp\");\n");
    dx_testing::write(
        &dir.path().join("b_test.zig"),
        "const y = @import(\"tst\");\n",
    );
    dx_testing::write(&dir.path().join("c.zig"), "const z = @import(\"impx\");\n");
    let names: Vec<String> = ["lz", "imp", "tst", "other"]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    let hits = find_usages(Language::Zig, dir.path(), &names).expect("usages");
    assert!(hits["lz"].src);
    assert!(hits["imp"].src);
    assert!(hits["tst"].test && !hits["tst"].src);
    assert!(!hits["other"].src);
}
