"""Unit tests for the launcher lines of Perl and Ruby images."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":interpreter_launch.bzl", "perl_launch_lines", "ruby_launch_lines")

visibility("private")

_RUBY = {
    "{binary}": "_main/app.rb",
    "{bundler_command}": "",
    "{ruby}": "ruby/bin/ruby",
    "{runfiles_helper}": "rules_ruby/ruby/runfiles/lib/bazel/runfiles.rb",
}

def interpreter_launch_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "perl_launch_lines starts the entrypoint with the config and the main file",
                perl_launch_lines({
                    "{config}": "_main/app.config.json",
                    "{entrypoint}": "rules_perl/entrypoint.pl",
                    "{interpreter}": "perl/bin/perl",
                    "{main}": "_main/app.pl",
                }),
                [
                    "program=perl/bin/perl",
                    "path=rules_perl/entrypoint.pl",
                    "path=_main/app.config.json",
                    "path=_main/app.pl",
                    "arg=--",
                ],
            ),
            expect_equal(
                "ruby_launch_lines sets the load path and the environment of a program without gems",
                ruby_launch_lines(_RUBY, {"A": "1", "RUBYLIB": "\"$RUBYLIB\""}, ["_main/lib"]),
                [
                    "program=ruby/bin/ruby",
                    "path_dir=ruby/bin/ruby",
                    "env_default=HOME\t/tmp",
                    "env_path=RUBYLIB\trules_ruby/ruby/runfiles/lib",
                    "env_path=RUBYLIB\t_main/lib",
                    "env=A\t1",
                    "path=_main/app.rb",
                ],
            ),
            expect_equal(
                "ruby_launch_lines runs a program with gems under bundle exec",
                ruby_launch_lines(
                    _RUBY | {"{bundler_command}": "bundle exec"},
                    {"BUNDLE_GEMFILE": "gems/Gemfile", "BUNDLE_PATH": "gems/vendor"},
                    [],
                ),
                [
                    "program=ruby/bin/ruby",
                    "path_dir=ruby/bin/ruby",
                    "env_default=HOME\t/tmp",
                    "env_path=RUBYLIB\trules_ruby/ruby/runfiles/lib",
                    "env_path=BUNDLE_GEMFILE\tgems/Gemfile",
                    "env_path=BUNDLE_PATH\tgems/vendor",
                    "path=ruby/bin/bundle",
                    "arg=exec",
                    "arg=ruby",
                    "path=_main/app.rb",
                ],
            ),
        ],
    )
