"""Wrapper conformance tests for Elixir."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:conformance.bzl", "dx_wrapper_contract_tests")
load("//core/testing:defs.bzl", "coverage_subject_settings", "expect_contains", "expect_equal", "target_test")
load("//elixir/private:defs.bzl", "app_sources", "escript_headers", "helper_first")
load("//elixir/private:hex.bzl", "hex_metadata_entry", "hex_tarball_url")
load("//elixir/private:kwargs.bzl", "COVER_LOAD", "elixir_app_kwargs", "elixir_app_mod_entry", "elixir_kwargs")
load("//elixir/private/lock:hex_repo.bzl", "build_file", "package_folder")

visibility(["//elixir/tests/fixtures/elixir_app/catalog"])

_HEX_PACKAGE = {"deps": ["telemetry"], "name": "plug", "version": "1.16.1"}

def _glob(patterns, exclude = [], **_kwargs):
    return [",".join(patterns) + "!" + ",".join(exclude)]

def _cover_sources_impl(env, target):
    """Checks which sources the test reports coverage for."""
    asserts.equals(env, env.ctx.attr.expect, target[RunEnvironmentInfo].environment["DX_ELIXIR_COVER_SOURCES"].split(","))

elixir_cover_sources_test = target_test(
    _cover_sources_impl,
    attrs = {"expect": attr.string_list(doc = "Expected short paths of the covered sources.")},
    config_settings = coverage_subject_settings(),
)

def elixir_wrapper_contract_tests(name):
    """Instantiates Elixir wrapper contract tests."""
    dx_wrapper_contract_tests(
        name,
        file_classes = ["elixir"],
        extra_checks = [
            expect_contains("elixir hex packages build without warnings as errors", build_file(_HEX_PACKAGE, "elixir"), "elixir_app(\n    name = \"plug\",\n    data = glob([\"**\"], exclude = [\"BUILD.bazel\",\"priv/**\",\"lib/**/*.ex\",\"src/**/*.erl\",\"src/**/*.hrl\",\"include/**/*.hrl\"], allow_empty = True),\n    mix_exs = \"mix.exs\",\n    app_version = \"1.16.1\",\n    target_compatible_with = ELIXIR_COMPATIBLE_WITH,\n    visibility = [\"//visibility:public\"],\n    deps = [\"//telemetry\"],\n    warnings_as_errors = False,\n)"),
            expect_contains("erlang hex packages build without warnings as errors", build_file(_HEX_PACKAGE, "erlang"), "erlang_app(\n    name = \"plug\",\n    app_version = \"1.16.1\",\n    target_compatible_with = ERLANG_COMPATIBLE_WITH,\n    visibility = [\"//visibility:public\"],\n    deps = [\"//telemetry\"],\n    erlc_opts = [\"-W0\"],\n    warnings_as_errors = False,\n)"),
            expect_contains("a hex package keeps the name of its application", build_file({"name": "uuid_erl", "provides": ["app:uuid", "uuid"], "version": "2.0.7"}, "erlang"), "    name = \"uuid_erl\",\n    app_name = \"uuid\",\n"),
            expect_equal("a package with sparse uses one folder of its archive", package_folder({"extra": {"assets": True, "sparse": "optimized"}, "name": "heroicons"}), "/optimized"),
            expect_equal("a package without sparse uses its whole archive", package_folder(_HEX_PACKAGE), ""),
            expect_equal("elixir guard is a select by default", type(elixir_kwargs({})["target_compatible_with"]), "select"),
            expect_equal("elixir guard stays with a user list", type(elixir_kwargs({"target_compatible_with": ["//x:y"]})["target_compatible_with"]), "select"),
            expect_equal("elixir keeps user tags", elixir_kwargs({"tags": ["t"]})["tags"], ["t"]),
            expect_equal("default apps own the glob", app_sources({}, _glob), ["lib/**/*.ex,src/**/*.erl,src/**/*.hrl,include/**/*.hrl!"]),
            expect_equal("explicit srcs are the owned files", app_sources({"srcs": ["lib/a.ex"]}, _glob), ["lib/a.ex"]),
            expect_equal("warnings are errors by default", elixir_app_kwargs({}, [])["elixirc_opts"], ["--warnings-as-errors"]),
            expect_equal("warnings can be forced on", elixir_app_kwargs({"warnings_as_errors": True}, [])["elixirc_opts"], ["--warnings-as-errors"]),
            expect_equal("warnings can be forced off", elixir_app_kwargs({"warnings_as_errors": False}, [])["elixirc_opts"], []),
            expect_equal("user options follow the flag", elixir_app_kwargs({"elixirc_opts": ["--no-docs"], "warnings_as_errors": True}, [])["elixirc_opts"], ["--warnings-as-errors", "--no-docs"]),
            expect_equal("owned sources reach the compiler", elixir_app_kwargs({"app_name": "a"}, ["lib/a.ex"])["srcs"], ["lib/a.ex"]),
            expect_equal("Erlang warnings can be forced on", "-Werror" in elixir_app_kwargs({"warnings_as_errors": True}, [])["erlc_opts"], True),
            expect_equal("Erlang warnings can be forced off", "-Werror" in elixir_app_kwargs({"warnings_as_errors": False}, [])["erlc_opts"], False),
            expect_equal("only debug_info follows the user Erlang options", elixir_app_kwargs({"erlc_opts": ["+nowarn_unused_vars"]}, [])["erlc_opts"][-2:], ["+nowarn_unused_vars", "+debug_info"]),
            expect_equal("app modules are Elixir modules", elixir_app_mod_entry("Stock.Application"), "{mod, {'Elixir.Stock.Application', []}}"),
            expect_equal("app_module becomes the mod entry", elixir_app_kwargs({"app_module": "A"}, [])["app_extra_keys"], "{mod, {'Elixir.A', []}}"),
            expect_equal("app_module keeps other extra keys", elixir_app_kwargs({"app_extra_keys": "{x, 1}", "app_module": "A"}, [])["app_extra_keys"], "{mod, {'Elixir.A', []}},\n{x, 1}"),
            expect_equal("app_module is not passed upstream", "app_module" in elixir_app_kwargs({"app_module": "A"}, []), False),
            expect_equal("escripts start the Elixir module in a UTF-8 VM", escript_headers("Stockctl"), ["shebang", '{emu_args, "+fnu -kernel standard_io_encoding unicode -escript main Elixir.Stockctl"}']),
            expect_equal("test helpers are required first", helper_first(["test/a_test.exs", "test/test_helper.exs", "test/z_test.exs"]), ["test/test_helper.exs", "test/a_test.exs", "test/z_test.exs"]),
            expect_equal("a helper label is required first", helper_first(["//t:a_test.exs", "//t:test_helper.exs"]), ["//t:test_helper.exs", "//t:a_test.exs"]),
            expect_equal("the coverage load has no double quotes", COVER_LOAD.count('"'), 0),
            expect_equal("srcs without a helper keep their order", helper_first(["b.exs", "a.exs"]), ["b.exs", "a.exs"]),
            expect_equal("hex tarballs come from repo.hex.pm", hex_tarball_url("jason", "1.4.4"), "https://repo.hex.pm/tarballs/jason-1.4.4.tar"),
            expect_equal("hex metadata names the release", hex_metadata_entry("version", "1.4.4"), '{<<"version">>,<<"1.4.4">>}.'),
        ],
    )
