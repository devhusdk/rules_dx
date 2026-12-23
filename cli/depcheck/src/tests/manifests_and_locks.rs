use super::consistency::MODULE_EMPTY;
use super::support::{exit_code, testdata_root};
use crate::ecosystem::swift;
use crate::{
    cmd_consistency, parse_ansible_manifest, parse_cc_lock, parse_cc_manifest, parse_d_lock,
    parse_d_manifest, parse_dotnet_manifest, parse_elixir_manifest, parse_erlang_manifest,
    parse_fortran_manifest, parse_haskell_lock, parse_haskell_manifest, parse_julia_lock,
    parse_julia_manifest, parse_jvm_lock, parse_jvm_manifest, parse_lua_lock, parse_lua_manifest,
    parse_maven_artifacts_list, parse_ocaml_manifest, parse_paket_lock, parse_perl_lock,
    parse_perl_manifest, parse_php_lock, parse_php_manifest, parse_powershell_manifest,
    parse_ruby_lock, parse_ruby_manifest, parse_swift_lock, parse_swift_manifest,
    parse_zig_manifest,
};
use alloc::collections::BTreeMap;
use dx_ecosystems::Language;

#[test]
fn ansible_manifest_reads_named_and_bare_collections() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("requirements.yml");
    dx_testing::write(
        &manifest,
        "---\ncollections:\n  - name: ansible.posix\n    version: \"2.2.2\"\n  - community.general\nroles:\n  - name: geerlingguy.java\n",
    );
    let deps = parse_ansible_manifest(&manifest).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(names, ["ansible.posix", "community.general"]);
    assert_eq!(deps["ansible.posix"].spec, "2.2.2");
    assert_eq!(deps["community.general"].spec, "*");
    dx_testing::write(&manifest, "collections: ansible.posix\n");
    let _error = parse_ansible_manifest(&manifest).unwrap_err();
}

#[test]
fn cc_manifest_and_lock() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("cc_deps.toml");
    dx_testing::write(
        &man,
        "[[dep]]\nname = \"greet\"\nversion = \"1.0.0\"\nsha256 = \"abc\"\nscope = \"prod\"\n",
    );
    let deps = parse_cc_manifest(&man).expect("parse");
    assert_eq!(deps["greet"].spec, "1.0.0");
    assert_eq!(deps["greet"].sha256, "abc");
    let lock = dir.path().join("cc_lock.json");
    dx_testing::write(
        &lock,
        r#"{"packages": {"greet": {"version": "1.0.0", "sha256": "abc"}}}"#,
    );
    let pkgs = parse_cc_lock(&lock).expect("parse");
    assert_eq!(pkgs["greet"], "1.0.0");
}

#[test]
fn d_manifest_reads_json_and_sdl() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let json = dir.path().join("dub.json");
    dx_testing::write(
        &json,
        r#"{"dependencies": {"vibe-d:http": "~>0.9.4", "a": {"version": ">=1.0.0 <2.0.0", "optional": true}, "b": {"path": "../b"}}}"#,
    );
    let deps = parse_d_manifest(&json).expect("json");
    assert_eq!(deps["vibe-d"].spec, "~>0.9.4");
    assert_eq!(deps["a"].spec, ">=1.0.0,<2.0.0");
    assert!(deps["a"].optional);
    assert_eq!(deps["b"].spec, "*");
    let sdl = dir.path().join("dub.sdl");
    dx_testing::write(
        &sdl,
        "name \"x\"\ndependency \"vibe-d\" version=\"~>0.9.4\"\ndependency \"c\" path=\"../c\" optional=true\n",
    );
    let sdl_deps = parse_d_manifest(&sdl).expect("sdl");
    assert_eq!(sdl_deps["vibe-d"].spec, "~>0.9.4");
    assert!(sdl_deps["c"].optional);
    assert_eq!(sdl_deps["c"].spec, "*");
    let lock = dir.path().join("dub.selections.json");
    dx_testing::write(
        &lock,
        r#"{"fileVersion": 1, "versions": {"vibe-d": "0.9.4", "b": {"path": "../b"}, "c": {"version": "1.0.0"}, "d": {"repository": "git+https://example.com/d.git", "version": "0123abc"}}}"#,
    );
    let pkgs = parse_d_lock(&lock).expect("lock");
    assert_eq!(pkgs["vibe-d"], "0.9.4");
    assert_eq!(pkgs["b"], "*");
    assert_eq!(pkgs["c"], "1.0.0");
    assert_eq!(pkgs["d"], "*");
}

#[test]
fn dotnet_lock_ignores_nested_constraints() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("paket.dependencies"),
        "source https://nuget.org/api/v2\nnuget xunit.v3 4.0.0\nnuget xunit.analyzers 2.0.0\n",
    );
    dx_testing::write(
        &dir.path().join("paket.lock"),
        "NUGET\n  remote: https://nuget.org/api/v2\n    xunit.analyzers (2.0)\n    xunit.v3 (4.0)\n      xunit.analyzers (>= 2.0)\n",
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = exit_code(cmd_consistency(
        Language::Csharp,
        &dir.path().join("paket.dependencies"),
        &dir.path().join("paket.lock"),
        &mut out,
        &mut err,
    ));
    assert_eq!(code, 0, "{err}");
}

#[test]
fn dotnet_manifest_and_lock() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("paket.dependencies");
    dx_testing::write(
        &man,
        "source https://api.nuget.org/v3/index.json\nnuget Foo 1.0.0\ngroup Test\nnuget Bar 2.0.0 // optional\nnuget Foo 0.9.0\n",
    );
    let deps = parse_dotnet_manifest(&man).expect("parse");
    assert_eq!(deps["foo"].category, "prod");
    assert_eq!(deps["foo"].spec, "1.0.0");
    assert_eq!(deps["bar"].category, "dev");
    assert_eq!(deps["bar"].spec, "2.0.0");
    assert!(deps["bar"].optional && !deps["foo"].optional);
    let lock = dir.path().join("paket.lock");
    dx_testing::write(
        &lock,
        "NUGET\n  remote: x\n    Foo (1.0.0)\n      Dep.Only (>= 1.0)\nGIT\n  remote: y\n    Lib (abc)\nGROUP Test\nNUGET\n  remote: x\n    Foo (0.9.0)\n",
    );
    let pkgs = parse_paket_lock(&lock).expect("parse");
    assert_eq!(
        pkgs,
        BTreeMap::from([
            ("foo".to_owned(), "1.0.0".to_owned()),
            ("lib".to_owned(), "abc".to_owned()),
            ("test/foo".to_owned(), "0.9.0".to_owned())
        ])
    );
    dx_testing::write(&lock, "NUGET\n  remote: x\n    Foo\n");
    assert!(matches!(
        parse_paket_lock(&lock),
        Err(crate::DepcheckError::LockFile(_))
    ));
}

#[test]
fn elixir_manifest_reads_flags_and_skips_other_tuples() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let mix = dir.path().join("mix.exs");
    dx_testing::write(
        &mix,
        "def project, do: {:ok, 1}\ndefp deps do\n  [\n    {:a, \"~> 1.0\"},\n    {:b, \"~> 1.0 or ~> 2.0\", optional: true},\n    {:c, git: \"https://x\", only: :test}, # {:d, \"1\"}\n  ]\nend\n",
    );
    let deps = parse_elixir_manifest(&mix).expect("parse");
    assert_eq!(deps.keys().collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(deps["a"].spec, "~> 1.0");
    assert_eq!(deps["b"].spec, "*");
    assert!(deps["b"].optional);
    assert_eq!(deps["c"].category, "dev");
}

#[test]
fn erlang_manifest_reads_atoms_tuples_and_git_deps() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let config = dir.path().join("rebar.config");
    dx_testing::write(
        &config,
        "{deps, [a, {b, \"1.0.0\"}, {c, {git, \"https://x\", {tag, \"1\"}}}]}. % {deps, [z]}\n",
    );
    let deps = parse_erlang_manifest(&config).expect("parse");
    assert_eq!(deps.keys().collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(deps["b"].spec, "1.0.0");
    assert_eq!(deps["a"].spec, "*");
}

#[test]
fn fortran_manifest_reads_tables_and_versions() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("fpm.toml");
    dx_testing::write(
        &manifest,
        "[dependencies]\nstdlib = \"0.5.0\"\nfpm-x = { git = \"https://x\", tag = \"v1\" }\n[dev-dependencies]\ntest-drive = { version = \"0.4.0\" }\n",
    );
    let deps = parse_fortran_manifest(&manifest).expect("parse");
    assert_eq!(deps["stdlib"].spec, "0.5.0");
    assert_eq!(deps["fpm-x"].spec, "*");
    assert_eq!(deps["test-drive"].category, "dev");
    assert_eq!(deps["test-drive"].spec, "0.4.0");
}

#[test]
fn haskell_lock_reads_freeze_and_stack() {
    let root = testdata_root().join("haskell/mixed/cabal.project.freeze");
    let lock = parse_haskell_lock(&root).expect("parse");
    assert_eq!(lock["text"], ["2.0.2"]);
    assert_eq!(lock["hspec"], ["2.10.10"]);
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let stack = dir.path().join("stack.yaml.lock");
    dx_testing::write(
        &stack,
        "packages:\n- completed:\n    hackage: acme-widgets-1.2.3@sha256:abc,100\n    pantry-tree:\n      size: 1\n",
    );
    assert_eq!(
        parse_haskell_lock(&stack).expect("parse")["acme-widgets"],
        ["1.2.3"]
    );
    let broken = dir.path().join("cabal.project.freeze");
    dx_testing::write(&broken, "index-state: x\n");
    assert!(matches!(
        parse_haskell_lock(&broken),
        Err(crate::DepcheckError::LockFile(_))
    ));
}

#[test]
fn haskell_manifest_reads_components_and_ranges() {
    let root = testdata_root().join("haskell/mixed/hello.cabal");
    let deps = parse_haskell_manifest(&root).expect("parse");
    assert!(!deps.contains_key("base") && !deps.contains_key("hello"));
    assert_eq!(deps["aeson"].spec, "~2.1");
    assert_eq!(deps["containers"].spec, ">=0.6, <0.7");
    assert_eq!(deps["text"].spec, "~2.0");
    assert_eq!(deps["containers"].category, "prod");
    assert_eq!(deps["hspec"].category, "dev");
}

#[test]
fn julia_lock_maps_each_name_to_its_first_version_or_stdlib() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("Manifest.toml");
    dx_testing::write(
        &lock,
        "manifest_format = \"2.0\"\n[[deps.A]]\nuuid = \"u1\"\npath = \"A\"\n[[deps.A]]\nuuid = \"u2\"\nversion = \"1.2.3\"\n[[deps.A]]\nuuid = \"u3\"\nversion = \"2.0.0\"\n[[deps.Dates]]\nuuid = \"u4\"\n",
    );
    let versions = parse_julia_lock(&lock).expect("parse");
    assert_eq!(
        versions.into_iter().collect::<Vec<_>>(),
        [
            ("A".to_owned(), "1.2.3".to_owned()),
            ("Dates".to_owned(), "stdlib".to_owned())
        ]
    );
    dx_testing::write(&lock, "[[A]]\nversion = \"1.2.3\"\n");
    assert!(matches!(
        parse_julia_lock(&lock),
        Err(crate::DepcheckError::LockFile(_))
    ));
}

#[test]
fn julia_manifest_reads_deps_extras_and_weakdeps() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let project = dir.path().join("Project.toml");
    dx_testing::write(
        &project,
        "name = \"P\"\n[deps]\nA = \"1\"\n[weakdeps]\nW = \"2\"\n[extras]\nTest = \"3\"\n[targets]\ntest = [\"Test\"]\n",
    );
    let deps = parse_julia_manifest(&project).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(names, ["A", "Test", "W"]);
    assert_eq!(deps["A"].category, "prod");
    assert!(deps["W"].optional);
    assert_eq!(deps["Test"].category, "dev");
    dx_testing::write(&project, "[deps]\nA = 1\n");
    assert!(matches!(
        parse_julia_manifest(&project),
        Err(crate::DepcheckError::ManifestFile(_))
    ));
}

#[test]
fn jvm_manifest_and_lock() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let man = dir.path().join("jvm_deps.toml");
    dx_testing::write(
        &man,
        "[[dep]]\ngroup = \"example\"\nartifact = \"greet\"\nversion = \"1.0.0\"\nscope = \"compile\"\n",
    );
    let deps = parse_jvm_manifest(&man).expect("parse");
    assert_eq!(deps["example:greet"].category, "prod");
    let lock = dir.path().join("maven_install.json");
    dx_testing::write(
        &lock,
        r#"{"artifacts": {"example:greet": {"version": "1.0.0"}}}"#,
    );
    let pkgs = parse_jvm_lock(&lock).expect("parse");
    assert_eq!(pkgs["example:greet"], "1.0.0");
}

#[test]
fn lua_lock_drops_the_rock_revision() {
    let lock =
        parse_lua_lock(&testdata_root().join("lua/mixed/luarocks.lock.json")).expect("parse");
    assert_eq!(lock["luasocket"], "3.1.0");
    assert_eq!(lock["lua-cjson"], "2.1.0");
}

#[test]
fn lua_manifest_reads_tables_and_skips_lua() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let rockspec = dir.path().join("a-1.0-1.rockspec");
    dx_testing::write(
        &rockspec,
        "package = \"a\"\ndependencies = {\n  \"lua >= 5.1\", -- interpreter\n  \"luasocket >= 3.0, < 4\",\n  'penlight',\n}\nbuild_dependencies = { \"luarocks-build-rust-mlua\" }\ntest_dependencies = { \"busted\" }\n",
    );
    let deps = parse_lua_manifest(&rockspec).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "busted",
            "luarocks-build-rust-mlua",
            "luasocket",
            "penlight"
        ]
    );
    assert_eq!(deps["luasocket"].spec, ">= 3.0, < 4");
    assert_eq!(deps["penlight"].spec, "*");
    assert_eq!(deps["busted"].category, "dev");
    assert_eq!(deps["luarocks-build-rust-mlua"].category, "build");
}

#[test]
fn maven_artifacts_list_parses_a_version_catalog() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let catalog = dir.path().join("libs.versions.toml");
    dx_testing::write(
        &catalog,
        "[versions]\njupiter = \"6.1.3\"\n\n[libraries]\njunit = { module = \"junit:junit\", version = \"4.13.2\" }\napi = { group = \"org.junit.jupiter\", name = \"junit-jupiter-api\", version.ref = \"jupiter\" }\njmh = \"org.openjdk.jmh:jmh-core:1.37\"\n",
    );
    let deps = parse_maven_artifacts_list(&catalog).expect("coords");
    assert_eq!(deps.len(), 3);
    assert_eq!(deps["junit:junit"].spec, "4.13.2");
    assert_eq!(deps["org.junit.jupiter:junit-jupiter-api"].spec, "6.1.3");
    assert_eq!(deps["org.openjdk.jmh:jmh-core"].spec, "1.37");
}

#[test]
fn maven_artifacts_list_parses_coordinates() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("MODULE.bazel"),
        "bazel_dep(name = \"a:b:c\")\nmaven.install(\n    name = \"other\",\n    artifacts = [\"x:y:1\"],\n    lock_file = \"//other:lock.json\",\n)\nmaven.install(\n    artifacts = [\n        \"junit:junit:4.13.2\",\n        \"org.junit.jupiter:junit-jupiter-api:6.1.3\",\n    ],\n    lock_file = \"//java/private/deps:maven_install.json\",\n    repositories = [\"https://r.example/maven2\"],\n)\n",
    );
    let deps = parse_maven_artifacts_list(&dir.path().join("MODULE.bazel")).expect("coords");
    assert_eq!(deps.len(), 2);
    assert_eq!(deps["junit:junit"].spec, "4.13.2");
    assert_eq!(deps["org.junit.jupiter:junit-jupiter-api"].spec, "6.1.3");
}

#[test]
fn maven_artifacts_list_rejects_a_catalog_without_libraries() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let catalog = dir.path().join("libs.versions.toml");
    dx_testing::write(&catalog, "[versions]\njunit = \"4.13.2\"\n");
    let error = parse_maven_artifacts_list(&catalog).expect_err("no libraries");
    assert!(
        error.to_string().contains("no maven coordinates"),
        "{error}"
    );
}

#[test]
fn maven_artifacts_list_rejects_empty() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(&dir.path().join("MODULE.bazel"), MODULE_EMPTY);
    let _error = parse_maven_artifacts_list(&dir.path().join("MODULE.bazel")).unwrap_err();
}

#[test]
fn maven_artifacts_list_rejects_missing_install() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("MODULE.bazel"),
        "bazel_dep(name = \"x\")\n",
    );
    let _error = parse_maven_artifacts_list(&dir.path().join("MODULE.bazel")).unwrap_err();
}

#[test]
fn ocaml_manifest_reads_filters_and_skips_tools() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let opam = dir.path().join("x.opam");
    dx_testing::write(
        &opam,
        "depends: [\n  \"ocaml\" {>= \"4.14\"}\n  \"dune\"\n  \"lwt\" {>= \"5.6\" & < \"6.0\"}\n  \"alcotest\" {with-test}\n  # \"gone\"\n  \"cppo\" {build}\n]\ndepopts: [\"yojson\"]\n",
    );
    let deps = parse_ocaml_manifest(&opam).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(names, ["alcotest", "cppo", "lwt", "yojson"]);
    assert_eq!(deps["lwt"].spec, ">= 5.6, < 6.0");
    assert_eq!(deps["alcotest"].category, "dev");
    assert_eq!(deps["cppo"].category, "build");
    assert!(deps["yojson"].optional);
}

#[test]
fn perl_lock_maps_provided_modules() {
    let root = testdata_root().join("perl/mixed/cpanfile.snapshot");
    let lock = parse_perl_lock(&root).expect("parse");
    assert_eq!(lock["Moo::Object"], "2.005005");
    assert_eq!(lock["Try::Tiny"], "0.32");
    assert!(!lock.contains_key("ExtUtils::MakeMaker"));
}

#[test]
fn perl_manifest_reads_phases_and_skips_perl() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let cpanfile = dir.path().join("cpanfile");
    dx_testing::write(
        &cpanfile,
        "requires 'perl', '5.020';\nrequires 'Moo', '== 2.005';\nrecommends 'JSON::XS';\ntest_requires 'Test::More', 0;\non 'test' => sub {\n    requires 'Test::Deep', '1.1';\n};\nbuild_requires \"Module::Build\";\n",
    );
    let deps = parse_perl_manifest(&cpanfile).expect("parse");
    assert!(!deps.contains_key("perl"));
    assert_eq!(deps["Moo"].spec, "== 2.005");
    assert_eq!(deps["Moo"].category, "prod");
    assert!(deps["JSON::XS"].optional);
    assert_eq!(deps["JSON::XS"].spec, "*");
    assert_eq!(deps["Test::More"].category, "dev");
    assert_eq!(deps["Test::Deep"].category, "dev");
    assert_eq!(deps["Test::Deep"].spec, ">= 1.1");
    assert_eq!(deps["Module::Build"].category, "build");
}

#[test]
fn perl_manifest_reads_statements_not_lines() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let cpanfile = dir.path().join("cpanfile");
    dx_testing::write(
        &cpanfile,
        "on 'test' => sub { requires 'Test::Deep', '1.1'; };\nrequires(\n    'Moo',\n    '== 2.005',\n);\nrequires 'Try::Tiny'; requires 'Path::Tiny' => 0.1;\n",
    );
    let deps = parse_perl_manifest(&cpanfile).expect("parse");
    let found: Vec<_> = deps
        .iter()
        .map(|(name, info)| (name.as_str(), info.category.as_str(), info.spec.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("Moo", "prod", "== 2.005"),
            ("Path::Tiny", "prod", ">= 0.1"),
            ("Test::Deep", "dev", ">= 1.1"),
            ("Try::Tiny", "prod", "*"),
        ]
    );
}

#[test]
fn php_lock_reads_both_package_lists() {
    let lock = testdata_root().join("php/mixed/composer.lock");
    let parsed = parse_php_lock(&lock).expect("parse");
    assert_eq!(parsed["monolog/monolog"], "3.5.0");
    assert_eq!(parsed["phpunit/phpunit"], "10.5.9");
}

#[test]
fn a_php_lock_without_its_packages_is_an_error() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("composer.lock");
    for text in ["[]", "{\"packages\": [{\"name\": \"psr/log\"}]}"] {
        dx_testing::write(&lock, text);
        assert!(parse_php_lock(&lock).is_err(), "{text}");
    }
}

#[test]
fn php_manifest_reads_require_and_skips_platform() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("composer.json");
    dx_testing::write(
        &manifest,
        r#"{"require":{"php":">=8.1","ext-json":"*","Monolog/Monolog":"^3.0"},"require-dev":{"phpunit/phpunit":"^10"}}"#,
    );
    let deps = parse_php_manifest(&manifest).expect("parse");
    assert_eq!(deps.len(), 2);
    assert_eq!(deps["monolog/monolog"].spec, "^3.0");
    assert_eq!(deps["monolog/monolog"].category, "prod");
    assert_eq!(deps["phpunit/phpunit"].category, "dev");
}

#[test]
fn powershell_manifest_reads_names_and_pins() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let psd1 = dir.path().join("M.psd1");
    dx_testing::write(
        &psd1,
        "@{\n  RequiredModules = @(\n    'A', # note\n    @{ ModuleName = 'B'; ModuleVersion = '1.2' },\n    @{ ModuleName = 'C'; RequiredVersion = '2.0'; GUID = 'x' },\n    @{ ModuleName = 'D'; ModuleVersion = '1.0'; MaximumVersion = '3.0' }\n  )\n  FunctionsToExport = @('Not-AModule')\n}\n",
    );
    let deps = parse_powershell_manifest(&psd1).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(names, ["a", "b", "c", "d"]);
    assert_eq!(deps["a"].raw, "A");
    assert_eq!(deps["a"].spec, "*");
    assert_eq!(deps["b"].spec, ">= 1.2");
    assert_eq!(deps["c"].spec, ">= 2.0, <= 2.0");
    assert_eq!(deps["d"].spec, ">= 1.0, <= 3.0");
}

#[test]
fn ruby_lock_parses_specs() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("Gemfile.lock"),
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    diff-lcs (1.5.0)\n    rspec (3.13.0)\n",
    );
    let lock = dir.path().join("Gemfile.lock");
    let pkgs = parse_ruby_lock(&lock).expect("parse");
    assert_eq!(pkgs["rspec"], "3.13.0");
    assert_eq!(pkgs["diff-lcs"], "1.5.0");
    dx_testing::write(&lock, "GEM\n  specs:\n    rspec\n");
    assert!(matches!(
        parse_ruby_lock(&lock),
        Err(crate::DepcheckError::LockFile(_))
    ));
}

#[test]
fn ruby_manifest_covers_gem_spec() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    dx_testing::write(
        &dir.path().join("Gemfile"),
        "source \"https://rubygems.org\"\n\ngem \"rspec\", \"3.13.0\"\ngem \"rake\"\n",
    );
    let deps = parse_ruby_manifest(&dir.path().join("Gemfile")).expect("parse");
    assert_eq!(deps["rspec"].spec, "3.13.0");
    assert_eq!(deps["rake"].spec, "*");
}

#[test]
fn a_gem_is_dev_only_where_every_group_is() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("Gemfile");
    dx_testing::write(
        &manifest,
        "gem \"rack\" # optional\ngroup :development, :test do\n  gem \"rake\"\n  gem \"rack\"\nend\ngem \"puma\", group: :production\n",
    );
    let found = parse_ruby_manifest(&manifest).expect("Gemfile");
    let read: Vec<(&str, &str, bool)> = found
        .values()
        .map(|gem| (gem.raw.as_str(), gem.category.as_str(), gem.optional))
        .collect();
    assert_eq!(
        read,
        [
            ("puma", "prod", false),
            ("rack", "prod", true),
            ("rake", "dev", false)
        ]
    );
}

#[test]
fn swift_lock_maps_each_pin_to_its_version_branch_or_revision() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock_path = dir.path().join("Package.resolved");
    let text = r#"{"pins":[
        {"identity":"Tagged","kind":"remoteSourceControl","location":"https://github.com/a/tagged","state":{"revision":"r1","version":"1.0.0"}},
        {"identity":"branched","kind":"remoteSourceControl","location":"https://github.com/a/branched","state":{"branch":"main","revision":"r2"}},
        {"identity":"fixed","kind":"localSourceControl","location":"/src/fixed","state":{"revision":"r3"}},
        {"identity":"mona.linkedlist","kind":"registry","location":"","state":{"version":"2.0.0"}}
    ],"version":3}"#;
    dx_testing::write(&lock_path, text);
    let lock = parse_swift_lock(&lock_path).expect("lock");
    assert_eq!(
        lock.into_iter().collect::<Vec<_>>(),
        [
            ("branched", "main"),
            ("fixed", "r3"),
            ("mona.linkedlist", "2.0.0"),
            ("tagged", "1.0.0"),
        ]
        .map(|(name, version)| (name.to_owned(), version.to_owned()))
    );
    for (from, to, line) in [
        ("\"kind\":\"localSourceControl\",", "", 4),
        ("\"version\":3", "\"version\":1", 6),
    ] {
        dx_testing::write(&lock_path, text.replace(from, to));
        let error = parse_swift_lock(&lock_path).expect_err(from);
        assert_eq!(error.line(), Some(line), "{error}");
    }
}

#[test]
fn swift_manifest_bumps_short_and_prerelease_versions_and_rejects_bad_parts() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("Package.swift");
    dx_testing::write(
        &manifest,
        "let package = Package(\n    dependencies: [\n        .package(url: \"https://github.com/a/short\", from: \"1.2\"),\n        .package(url: \"https://github.com/a/padded\", from: \"1.2.0\"),\n        .package(url: \"https://github.com/a/minor\", .upToNextMinor(from: \"1.2\")),\n        .package(url: \"https://github.com/a/pre\", .upToNextMinor(from: \"1.3.0-beta.1\")),\n    ]\n)\n",
    );
    let deps = parse_swift_manifest(&manifest).expect("parse");
    assert_eq!(deps["short"].spec, ">= 1.2, < 2.0.0");
    assert_eq!(deps["padded"].spec, ">= 1.2.0, < 2.0.0");
    assert_eq!(deps["minor"].spec, ">= 1.2, < 1.3.0");
    assert_eq!(deps["pre"].spec, ">= 1.3.0-beta.1, < 1.4.0");
    dx_testing::write(
        &manifest,
        "let package = Package(dependencies: [.package(url: \"https://github.com/a/bad\", from: \"1.x\")])\n",
    );
    let error = parse_swift_manifest(&manifest).expect_err("1.x is not a version");
    assert!(error.to_string().contains("wildcard"), "{error}");
}

#[test]
fn swift_manifest_reads_products_specs_and_skips_paths() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("Package.swift");
    dx_testing::write(
        &manifest,
        "let package = Package(\n    dependencies: [\n        .package(url: \"https://github.com/a/Foo.git\", .upToNextMinor(from: \"1.2.0\")),\n        .package(path: \"../local\"),\n        .package(url: \"https://github.com/a/bar\", \"1.0.0\"..<\"2.0.0\"),\n        .package(url: \"https://github.com/a/baz\", branch: \"main\"),\n    ],\n    targets: [\n        .target(name: \"T\", dependencies: [.product(name: \"FooKit\", package: \"Foo\")]),\n        .testTarget(name: \"TTests\", dependencies: [.product(name: \"FooKit\", package: \"Foo\"), .product(name: \"Bar\", package: \"bar\")]),\n    ] // .package(url: \"https://github.com/a/commented\", from: \"1.0.0\")\n)\n",
    );
    let deps = parse_swift_manifest(&manifest).expect("parse");
    assert_eq!(deps["FooKit"].spec, ">= 1.2.0, < 1.3.0");
    assert_eq!(deps["FooKit"].category, "prod");
    assert_eq!(deps["FooKit"].package, "foo");
    assert_eq!(deps["Bar"].spec, ">= 1.0.0, < 2.0.0");
    assert_eq!(deps["Bar"].category, "dev");
    assert_eq!(deps["baz"].spec, "*");
    assert!(!deps.contains_key("commented") && !deps.contains_key("local"));
}

#[test]
fn swift_missing_reads_library_products_from_checkouts() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let lock = dir.path().join("Package.resolved");
    dx_testing::write(
        &dir.path().join(".build/checkouts/swift-log/Package.swift"),
        "products: [.library(name: \"Logging\", targets: [\"Logging\"])]",
    );
    let names = swift::module_candidates(&lock, "swift-log");
    assert_eq!(names, ["Logging"]);
    let nio_names = swift::module_candidates(&lock, "swift-nio");
    assert_eq!(nio_names, ["SwiftNio", "Nio"]);
}

#[test]
fn zig_manifest_reads_hashes_lazy_and_skips_paths() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let zon = dir.path().join("build.zig.zon");
    dx_testing::write(
        &zon,
        ".{\n    .dependencies = .{\n        .a = .{ .url = \"u\", .hash = \"h1\" },\n        .@\"b-c\" = .{ .url = \"u\", .hash = \"h2\", .lazy = true },\n        .p = .{ .path = \"p\" },\n        // .d = .{ .hash = \"h3\" },\n    },\n}\n",
    );
    let deps = parse_zig_manifest(&zon).expect("parse");
    let names: Vec<&str> = deps.keys().map(String::as_str).collect();
    assert_eq!(names, ["a", "b-c"]);
    assert_eq!(deps["a"].sha256, "h1");
    assert!(!deps["a"].optional);
    assert!(deps["b-c"].optional);
}

#[test]
fn zig_manifest_reads_entries_by_token() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let zon = dir.path().join("build.zig.zon");
    let texts = [
        r#".{.dependencies=.{.foo=.{.url="u",.hash="h"}}}"#,
        r#".{ .dependencies = .{ .foo = .{ .url = "https://x/a.path.zip", .hash = "h" } } }"#,
        r#".{ .dependencies = .{ .foo = .{ .url = "https://x/a//b", .hash = "h" } } }"#,
        r#".{ .dependencies = .{ .foo = .{ .url = "c:\\", .hash = "h" }, .bar = .{ .path = "bar" } } }"#,
        r#".{ .dependencies = .{ .foo = .{ .url = "a\"}b", .hash = "h" } } }"#,
        r#".{ .about = ".dependencies = .{", .dependencies = .{ .foo = .{ .url = "u", .hash = "h" } } }"#,
    ];
    let found = texts.map(|text| {
        dx_testing::write(&zon, text);
        let deps = parse_zig_manifest(&zon).expect(text);
        let hashes: Vec<_> = deps
            .into_iter()
            .map(|(name, dep)| (name, dep.sha256))
            .collect();
        (text, hashes)
    });
    assert_eq!(
        found,
        texts.map(|text| (text, vec![("foo".to_owned(), "h".to_owned())]))
    );
}

#[test]
fn swift_manifest_reads_past_escaped_quotes() {
    let dir = dx_test_scratch::tempdir("dx-depcheck-");
    let manifest = dir.path().join("Package.swift");
    let arguments = [
        r#"path: "a \") b""#,
        r#"path: "a \"// b""#,
        "path: \"a\\\\\" // the \"root\n",
    ];
    let found = arguments.map(|argument| {
        dx_testing::write(
            &manifest,
            format!(
                "let package = Package(dependencies: [.package(url: \"https://x/swift-log.git\", from: \"1.0.0\")], targets: [.testTarget(name: \"T\", {argument}, dependencies: [.product(name: \"Logging\", package: \"swift-log\")])])\n"
            ),
        );
        let deps = parse_swift_manifest(&manifest).expect(argument);
        let categories: Vec<_> = deps
            .into_iter()
            .map(|(name, dep)| (name, dep.category))
            .collect();
        (argument, categories)
    });
    assert_eq!(
        found,
        arguments.map(|argument| (argument, vec![("Logging".to_owned(), "dev".to_owned())]))
    );
}
