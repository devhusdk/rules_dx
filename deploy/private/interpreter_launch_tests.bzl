"""Unit tests for the launcher lines of Julia, Perl, Ruby and PowerShell images."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":interpreter_launch.bzl", "julia_launch_lines", "perl_launch_lines", "pwsh_launch_lines", "ruby_launch_lines")

visibility("private")

_RUBY = {
    "{binary}": "_main/app.rb",
    "{bundler_command}": "",
    "{ruby}": "ruby/bin/ruby",
    "{runfiles_helper}": "rules_ruby/ruby/runfiles/lib/bazel/runfiles.rb",
}

_JULIA = {
    "{config}": "_main/app.config",
    "{entrypoint}": "rules_julia/entrypoint.jl",
    "{init_depot}": "",
    "{init_directory}": "",
    "{interpreter}": "julia/bin/julia",
    "{julia_flags}": "''",
    "{main}": "_main/app.jl",
    "{sysimage}": "",
}

_JULIA_ENVIRONMENT = [
    "program=julia/bin/julia",
    "env=JULIA_DEPOT_PATH\t/tmp/rules_julia_depot:",
    "env=JULIA_LOAD_PATH\t@:@stdlib",
    "env=JULIA_PKG_PRECOMPILE_AUTO\t0",
    "env_default=HOME\t/tmp",
]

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
                "julia_launch_lines starts the entrypoint without a sysimage, flags or a depot",
                julia_launch_lines(_JULIA, {}),
                _JULIA_ENVIRONMENT + [
                    "arg=--compiled-modules=yes",
                    "path=rules_julia/entrypoint.jl",
                    "arg=",
                    "arg=",
                    "path=_main/app.config",
                    "path=_main/app.jl",
                    "arg=--",
                ],
            ),
            expect_equal(
                "julia_launch_lines unquotes the flags and passes the sysimage and the depot",
                julia_launch_lines(
                    _JULIA | {
                        "{init_depot}": "_main/depot",
                        "{init_directory}": "init",
                        "{julia_flags}": "'-O2' '-e a'\\''b'",
                        "{sysimage}": "_main/app.so",
                    },
                    {"A": "1"},
                ),
                _JULIA_ENVIRONMENT + [
                    "env=A\t1",
                    "arg=--sysimage",
                    "path=_main/app.so",
                    "arg=-O2",
                    "arg=-e a'b",
                    "arg=--compiled-modules=yes",
                    "path=rules_julia/entrypoint.jl",
                    "path=_main/depot",
                    "arg=init",
                    "path=_main/app.config",
                    "path=_main/app.jl",
                    "arg=--",
                ],
            ),
            expect_equal(
                "pwsh_launch_lines runs the process wrapper with the config and the main file",
                pwsh_launch_lines({
                    "{CONFIG}": "_main/app.config.json",
                    "{MAIN}": "_main/app.ps1",
                    "{PROCESS_WRAPPER}": "rules_powershell/wrapper.ps1",
                    "{PWSH_INTERPRETER}": "pwsh/pwsh",
                }, {"A": "1"}),
                [
                    "program=pwsh/pwsh",
                    "arg=-NoProfile",
                    "arg=-File",
                    "path=rules_powershell/wrapper.ps1",
                    "env_path=RULES_POWERSHELL_CONFIG\t_main/app.config.json",
                    "env_path=RULES_POWERSHELL_MAIN\t_main/app.ps1",
                    "env_default=HOME\t/tmp",
                    "env_default=DOTNET_SYSTEM_GLOBALIZATION_INVARIANT\t1",
                    "env=A\t1",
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
