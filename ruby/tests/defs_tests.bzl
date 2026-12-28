"""Wrapper conformance tests for Ruby."""

load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core/testing:defs.bzl", "expect_equal")
load("//ruby/private:defs.bzl", "ruby_coverage_lib_dirs")
load("//ruby/private:load_path.bzl", "ruby_load_dirs")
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
                "the load path has the lib folders of the Ruby files, then their spec and test folders",
                ruby_load_dirs([
                    "tools/lib/widget.rb",
                    "lib/acme/widget.rb",
                    "lib/acme.rb",
                    "vendor/lib/acme/lib/acme/part.rb",
                    "../+acme+acme/lib/acme.rb",
                    "app/main.rb",
                    "app/lib.rb",
                    "mylib/acme.rb",
                    "docs/lib/README.md",
                    "gem/spec/support/spec/helper.rb",
                    "gem/test/widget_test.rb",
                    "gem/lib/acme/test/utils.rb",
                ]),
                [
                    "tools/lib",
                    "lib",
                    "vendor/lib/acme/lib",
                    "../+acme+acme/lib",
                    "gem/lib",
                    "gem/spec",
                    "gem/test",
                ],
            ),
        ],
        **kwargs,
    )
