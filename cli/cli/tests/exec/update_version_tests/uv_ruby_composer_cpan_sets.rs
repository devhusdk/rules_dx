use super::harness::CONSUMER_MODULE;
use super::harness::assert_unchanged;
use super::harness::read;
use crate::test_support::Harness;
use std::fs;

const CONSUMER_PYPROJECT: &str = r#"
[project]
name = "frontend"
version = "0.1.0"
requires-python = ">=3.9"
dependencies = ["anyio>=4"]
"#;
const PINNED_MODULE: &str = "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//apps/rb:ruby.lock.json\")\n";
const COMPOSER_MODULE: &str = "composer = use_extension(\"@rules_dx//php:extensions.bzl\", \"composer\")\ncomposer.lock(name = \"vendor\", lock = \"//apps/php:composer.lock.json\")\n";
const COMPOSER_JSON: &str = "{\n    \"require\": {\n        \"psr/log\": \"^1.1\"\n    }\n}\n";
const CPANFILE: &str = "requires 'Text::CSV', '== 2.06';\n";

#[test]
fn consumer_configured_uv_set_needs_a_package_and_widens_pyproject() {
    let harness = Harness::new("update-consumer");
    harness.write_source("MODULE.bazel", CONSUMER_MODULE);
    harness.write_source("apps/frontend/pyproject.toml", CONSUMER_PYPROJECT);
    let (code, _, err) = harness.run(&["update", "pypi-frontend", "4.1.0", "--apply"]);
    assert_ne!(code, 0i32, "{err}");
    assert!(
        err.contains("update needs one package, not a whole set"),
        "{err}"
    );
    assert_eq!(
        fs::read(harness.workspace.join("apps/frontend/pyproject.toml")).expect("manifest"),
        CONSUMER_PYPROJECT.as_bytes()
    );
    assert!(harness.seen_env.borrow().is_empty());
    let (code_18, _, err_17) = harness.run(&[
        "update",
        "pypi-frontend:anyio",
        "4.1.0",
        "--apply",
        "--offline",
    ]);
    assert_eq!(code_18, 1i32, "{err_17}");
    assert!(err_17.contains("without network"), "{err_17}");
    assert_eq!(
        fs::read(harness.workspace.join("apps/frontend/pyproject.toml")).expect("manifest"),
        CONSUMER_PYPROJECT.as_bytes()
    );
}

#[test]
fn consumer_ruby_set_refuses_an_unversioned_gem_without_mutation() {
    let harness = Harness::new("update-consumer-pinned");
    harness.write_source("MODULE.bazel", PINNED_MODULE);
    let files = [
        (
            "apps/rb/Gemfile",
            "source \"https://rubygems.org\"\ngem \"rack\"\n",
        ),
        ("apps/rb/Gemfile.lock", "GEM\n  specs:\n    rack (3.0.0)\n"),
    ];
    for (rel, text) in files {
        harness.write_source(rel, text);
    }
    let (code, _, err) = harness.run(&["update", "gems:rack", "1.0", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert!(
        err.contains("the gem line needs exactly one literal version requirement"),
        "{err}"
    );
    for (rel, text) in files {
        assert_eq!(
            fs::read(harness.workspace.join(rel)).expect("unchanged"),
            text.as_bytes(),
            "{rel}"
        );
    }
    assert!(harness.seen_env.borrow().is_empty());
}

fn seed_composer_set(harness: &Harness) {
    harness.write_source("MODULE.bazel", COMPOSER_MODULE);
    harness.write_source("apps/php/composer.json", COMPOSER_JSON);
    harness.write_source("apps/php/composer.lock", "{\"packages\":[]}\n");
    harness.write_source("apps/php/composer.lock.json", "{}\n");
}

#[test]
fn consumer_composer_set_refuses_an_undeclared_package_without_mutation() {
    let harness = Harness::new("update-consumer-composer-undeclared");
    seed_composer_set(&harness);
    let (code, _, err) = harness.run(&["update", "vendor:acme/other", "1.0.0", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    assert_unchanged(&harness, &[("apps/php/composer.json", COMPOSER_JSON)]);
    assert!(harness.seen_env.borrow().is_empty());
}

#[test]
fn consumer_composer_set_widens_the_constraint_and_refreshes() {
    let harness = Harness::new("update-consumer-composer");
    seed_composer_set(&harness);
    let (code, out, err) = harness.run(&["update", "vendor:psr/log", "3.0.2", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, "apps/php/composer.json"),
        COMPOSER_JSON.replace("^1.1", "^3.0.2")
    );
    assert!(!harness.build_argv.borrow().is_empty());
}

fn cpan_registry() -> &'static dx_families::Hub {
    dx_families::hub("cpan").expect("setup.hubs entry cpan")
}

fn cpan_manifest() -> String {
    format!("pl/{}", cpan_registry().manifest)
}

fn seed_cpan_set(harness: &Harness) {
    let hub = cpan_registry();
    let tag = hub.tag.as_ref().expect("cpan tag");
    let lock = hub.lock.as_ref().expect("cpan lock");
    let state = hub.state.as_ref().expect("cpan state");
    harness.write_source(
        "MODULE.bazel",
        &format!(
            "cpan = use_extension(\"{}\", \"{}\")\ncpan.{tag}(name = \"cpan_deps\", lock = \"//pl:{lock}\")\n",
            hub.extension, hub.ecosystem
        ),
    );
    harness.write_source(&cpan_manifest(), CPANFILE);
    harness.write_source(
        &format!("pl/{state}"),
        "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  Text-CSV-2.06\n    pathname: I/IS/ISHIGAKI/Text-CSV-2.06.tar.gz\n",
    );
    harness.write_source(
        &format!("pl/{lock}"),
        "{\"schema\":1,\"ecosystem\":\"cpan\",\"inputs\":{},\"packages\":[{\"name\":\"Text-CSV\",\"version\":\"2.06\",\"archives\":[{\"urls\":[\"https://cpan.metacpan.org/authors/id/I/IS/ISHIGAKI/Text-CSV-2.06.tar.gz\"],\"sha256\":\"0000000000000000000000000000000000000000000000000000000000000000\",\"strip_prefix\":\"Text-CSV-2.06\"}],\"deps\":[],\"provides\":[\"Text::CSV\"]}]}\n",
    );
}

#[test]
fn consumer_cpan_set_widens_the_cpanfile_and_refreshes() {
    let harness = Harness::new("update-consumer-cpan");
    seed_cpan_set(&harness);
    let (code, out, err) = harness.run(&["update", "cpan_deps:Text::CSV", "2.07", "--apply"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read(&harness, &cpan_manifest()),
        CPANFILE.replace("2.06", "2.07")
    );
    let runs = harness.build_argv.borrow();
    assert_eq!(runs.len(), 2, "{runs:?}");
    assert!(
        runs[0]
            .iter()
            .any(|arg| arg == "@rules_dx//perl/private/tools:carton"),
        "{:?}",
        runs[0]
    );
    assert!(
        runs[1]
            .iter()
            .any(|arg| arg == "@rules_dx//perl/private/tools/lock"),
        "{:?}",
        runs[1]
    );
}

#[test]
fn consumer_cpan_set_refusals_write_nothing_and_launch_nothing() {
    let harness = Harness::new("update-consumer-cpan-refuse");
    seed_cpan_set(&harness);
    let (code, _, err) = harness.run(&["update", "cpan_deps:Other::Mod", "1.0", "--apply"]);
    assert_eq!(code, 1i32, "{err}");
    let (code_17, _, err_16) = harness.run(&[
        "update",
        "cpan_deps:Text::CSV",
        "2.07",
        "--apply",
        "--frozen",
    ]);
    assert_eq!(code_17, 1i32, "{err_16}");
    assert_unchanged(&harness, &[(&cpan_manifest(), CPANFILE)]);
    assert!(harness.build_argv.borrow().is_empty());
}
