"""Wrapper conformance tests for Ruby."""

load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core/testing:defs.bzl", "expect_equal")
load("//ruby/private:defs.bzl", "ruby_coverage_lib_dirs", "ruby_spec_rejection")
load("//ruby/private/coverage:pins.bzl", "RUBY_COVERAGE_GEMS", "gem_dir")

visibility("private")

_GEMS_ROOT = "../+ruby_coverage+dx_ruby_coverage_gems"

def _entries(root):
    return [root + "/" + gem_dir(g) + "/lib/" + g.entry for g in RUBY_COVERAGE_GEMS]

def ruby_wrapper_contract_tests(name, **kwargs):
    """Instantiates Ruby wrapper contract tests."""
    dx_wrapper_contract_tests(
        name,
        file_classes = ["ruby"],
        extra_checks = [
            expect_equal(
                "coverage lib dirs follow the pins",
                ruby_coverage_lib_dirs(["x/README.md"] + _entries(_GEMS_ROOT)),
                [_GEMS_ROOT + "/" + gem_dir(g) + "/lib" for g in RUBY_COVERAGE_GEMS],
            ),
            expect_equal(
                "an RSpec file without main is rejected",
                ruby_spec_rejection("//app:greet_spec", None, ["helper.rb", "greet_spec.rb"]),
                "ruby_test //app:greet_spec runs greet_spec.rb without RSpec; set main = \"@gems//bin:rspec\" and args = [\"$(rootpath greet_spec.rb)\"], or set main to the file that runs the tests.",
            ),
            expect_equal("an RSpec file with a main is accepted", ruby_spec_rejection("//app:greet_spec", "@gems//bin:rspec", ["greet_spec.rb"]), None),
            expect_equal("a plain test needs no main", ruby_spec_rejection("//app:greet_test", None, ["greet_test.rb"]), None),
        ],
        **kwargs,
    )
