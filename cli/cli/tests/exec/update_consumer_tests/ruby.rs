use super::harness::consumer_harness;
use super::harness::read_bytes;
use super::harness::run_with;
use super::harness::strings_of;
use crate::test_support::Harness;
use crate::update_live::ScriptRunner;
use std::path::Path;

const RUBY_MODULE: &str = "ruby = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nruby.lock(name = \"gems\", lock = \"//apps/rb:ruby.lock.json\")\n";
const RUBY_FILES: [(&str, &str); 3] = [
    (
        "apps/rb/Gemfile",
        "source \"https://rubygems.org\"\ngem \"rspec-core\"\n",
    ),
    (
        "apps/rb/Gemfile.lock",
        "GEM\n  remote: https://rubygems.org/\n  specs:\n    rspec-core (3.13.0)\n",
    ),
    (
        "apps/rb/ruby.lock.json",
        "{\"ecosystem\": \"ruby\", \"packages\": []}\n",
    ),
];
const RUBY_RESOLVER: &str = "@rules_dx//ruby/private/tools/lock";

fn ruby_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, RUBY_MODULE, true);
    for (rel, text) in RUBY_FILES {
        harness.write_source(rel, text);
    }
    harness
}

fn assert_ruby_files_unchanged(harness: &Harness) {
    for (rel, text) in RUBY_FILES {
        assert_eq!(read_bytes(harness, rel), text.as_bytes(), "{rel}");
    }
}

fn resolver_tail(argv: &[String]) -> Vec<String> {
    let at = argv
        .iter()
        .position(|arg| arg == RUBY_RESOLVER)
        .unwrap_or_else(|| panic!("no ruby resolver in {argv:?}"));
    argv[at.saturating_add(1)..]
        .iter()
        .filter(|arg| !Path::new(arg).is_absolute())
        .cloned()
        .collect()
}

#[test]
fn consumer_ruby_check_runs_the_lock_step_in_check_mode() {
    let harness = ruby_harness("ruby-check");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "gems"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(
        resolver_tail(&launches[0].argv),
        strings_of(&["--", "--dir", "--check"])
    );
    assert_ruby_files_unchanged(&harness);
}

#[test]
fn consumer_ruby_apply_runs_the_lock_step_and_upgrades_named_gems() {
    for (selector, tail) in [
        ("gems", vec!["--", "--dir"]),
        (
            "gems:rspec-core",
            vec!["--", "--dir", "--upgrade", "rspec-core"],
        ),
    ] {
        let harness = ruby_harness("ruby-apply");
        let runner = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(&["update", "--apply", selector], &runner, &harness);
        assert_eq!(code, 0i32, "{selector}: {out}{err}");
        let launches = runner.launches.borrow();
        assert_eq!(launches.len(), 1, "{launches:?}");
        assert_eq!(resolver_tail(&launches[0].argv), strings_of(&tail));
        assert!(!out.contains("pins are manual"), "{out}");
    }
}

#[test]
fn consumer_ruby_refusals_launch_nothing() {
    let harness = ruby_harness("ruby-refuse");
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update", "--offline", "gems"], &runner, &harness);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    let (code_15, _, err_15) = run_with(
        &["update", "--apply", "--frozen", "gems"],
        &runner,
        &harness,
    );
    assert_eq!(code_15, 1i32, "{err_15}");
    assert!(runner.launches.borrow().is_empty());
    assert_ruby_files_unchanged(&harness);
}
