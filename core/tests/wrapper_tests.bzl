"""Unit tests proving optional-provider forwarding warns instead of silently skipping."""

load("//core:fuzz_bench.bzl", "merge_tags", "split_runner_kwargs", "split_test_kwargs", "with_default_size")
load("//core:resources.bzl", "DX_QUALITY_TIERS", "dx_bundler_resources", "dx_quality_resource_set", "dx_syntax_resources", "dx_test_cpu", "dx_test_execution_info", "dx_test_resource_tags", "dx_without_cpu_tags")
load("//core:wrapper.bzl", "DX_UPSTREAM_TAG", "dx_append_flags", "dx_binary_forward_kwargs", "dx_binary_upstream_kwargs", "dx_forward_spec", "dx_forward_spec_error", "dx_language_kwargs", "dx_optional_forward_warning", "dx_quality_srcs", "dx_setdefaults", "dx_src_path", "dx_symlink_executable_name", "dx_test_forward_kwargs", "dx_test_upstream_kwargs", "dx_upstream_tags", "dx_warnings_as_errors", "dx_wrap_forward_kwargs", "dx_wrap_upstream_kwargs")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//tools/testing:nested_bazel.bzl", "NESTED_BAZEL_TAGS", "nested_bazel_size")

_PARITY_KWARGS = {
    "aspect_hints": ["//core/quality:hint"],
    "tags": ["cpu:4"],
    "testonly": True,
    "target_compatible_with": ["@platforms//os:linux"],
    "args": ["--x"],
    "data": [":d"],
    "copts": ["-Werror"],
}

def wrapper_optional_forward_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "partial warning names the missing provider and the forward count",
                dx_optional_forward_warning(
                    "csharp_*",
                    "//cs:bin_upstream",
                    ["DotnetAssemblyCompileInfo", "DotnetAssemblyRuntimeInfo"],
                    ["DotnetAssemblyRuntimeInfo"],
                ),
                "csharp_*: upstream //cs:bin_upstream omits optional provider(s) DotnetAssemblyRuntimeInfo (forwarded 1 of 2)",
            ),
            expect_equal(
                "empty forward warns and marks the empty case expected",
                dx_optional_forward_warning("go_*", "//go:bin_upstream", ["GoArchive"], ["GoArchive"]),
                "go_*: upstream //go:bin_upstream omits optional provider(s) GoArchive (forwarded 0 of 1); empty forward is expected when upstream omits the surface",
            ),
        ],
    )

def wrapper_forward_spec_tests(name, size):
    starlark_test(
        name = name,
        size = size,
        mode = "unit",
        checks = [
            expect_equal(
                "default spec builds every kind",
                [dx_forward_spec_error(dx_forward_spec(), kind) for kind in ["library", "executable", "test"]],
                ["", "", ""],
            ),
            expect_equal(
                "library rejects coverage providers",
                dx_forward_spec_error(dx_forward_spec(coverage_providers = len), "library"),
                "dx_forward_spec: coverage_providers does not apply to library rules",
            ),
            expect_equal(
                "test rejects instrumented srcs",
                dx_forward_spec_error(dx_forward_spec(instrument_srcs = True), "test"),
                "dx_forward_spec: instrument_srcs does not apply to test rules",
            ),
            expect_equal(
                "unknown runtime names the accepted values",
                dx_forward_spec_error(dx_forward_spec(runtime = "lazy"), "library"),
                "dx wrapper: unknown runtime 'lazy': want \"mandatory\" or \"besteffort\"",
            ),
            expect_equal(
                "executable rejects extra providers",
                dx_forward_spec_error(dx_forward_spec(extra_providers = len), "executable"),
                "dx_forward_spec: extra_providers does not apply to executable rules",
            ),
        ],
    )

def _forwarded_exec_groups_input():
    """Returns the exec group kwargs after one forward pass reads them."""
    kwargs = {"exec_group_compatible_with": {"test": ["@platforms//os:linux"], "cpp_link": ["@platforms//cpu:x86_64"]}}
    dx_test_forward_kwargs(kwargs)
    return kwargs

def wrapper_kwarg_hooks_tests(name):
    """Checks the append-flags and setdefaults kwargs hooks."""
    append_input = {"copts": ["-O2"], "deps": [":a"]}
    append_output = dx_append_flags(append_input, "copts", ["-Werror", "-O2", "-Wall"])
    select_output = dx_append_flags({"copts": select({"//conditions:default": ["-O2"]})}, "copts", ["-Werror"])
    defaults_input = {"keep": "user", "off": False}
    defaults_output = dx_setdefaults(defaults_input, {"keep": "default", "new": ["net10.0"], "off": True})
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "append flags sets a missing key",
                dx_append_flags({}, "javacopts", ["-Werror", "-Xlint:all"]),
                {"javacopts": ["-Werror", "-Xlint:all"]},
            ),
            expect_equal(
                "append flags replaces none",
                dx_append_flags({"javacopts": None}, "javacopts", ["-Werror"]),
                {"javacopts": ["-Werror"]},
            ),
            expect_equal(
                "append flags skips present flags and keeps order",
                append_output["copts"],
                ["-O2", "-Werror", "-Wall"],
            ),
            expect_equal(
                "append flags keeps other keys",
                append_output["deps"],
                [":a"],
            ),
            expect_equal(
                "append flags leaves its input unchanged",
                append_input,
                {"copts": ["-O2"], "deps": [":a"]},
            ),
            expect_equal(
                "append flags keeps a select",
                type(select_output["copts"]),
                "select",
            ),
            expect_equal(
                "setdefaults sets an absent key",
                defaults_output["new"],
                ["net10.0"],
            ),
            expect_equal(
                "setdefaults keeps a present key",
                defaults_output["keep"],
                "user",
            ),
            expect_equal(
                "setdefaults keeps false",
                defaults_output["off"],
                False,
            ),
            expect_equal(
                "setdefaults keeps an explicit none",
                dx_setdefaults({"opts": None}, {"opts": "default"}),
                {"opts": None},
            ),
            expect_equal(
                "setdefaults leaves its input unchanged",
                defaults_input,
                {"keep": "user", "off": False},
            ),
            expect_equal(
                "language kwargs append tags once",
                dx_language_kwargs({"tags": ["a"]}, ["a", "b"])["tags"],
                ["a", "b"],
            ),
            expect_equal(
                "language kwargs default absent tags to the skip tags",
                dx_language_kwargs({}, [])["tags"],
                [],
            ),
            expect_equal(
                "quality srcs list main, srcs and extra once each",
                dx_quality_srcs("m", ["a", "m"], ["a", "e"]),
                ["m", "a", "e"],
            ),
            expect_equal(
                "quality srcs tolerate absent inputs",
                dx_quality_srcs(None, None),
                [],
            ),
            expect_equal(
                "language kwargs append the platform guard",
                dx_language_kwargs({"target_compatible_with": ["x"]}, [], ["y"])["target_compatible_with"],
                ["x", "y"],
            ),
        ],
    )

def wrapper_shape_kwargs_tests(name):
    """Checks upstream and forwarder kwargs for library, test and binary shapes."""
    wrap_input = {"copts": ["-Werror"], "tags": [DX_UPSTREAM_TAG, "no-lint"], "visibility": ["//visibility:public"]}
    wrap_output = dx_wrap_upstream_kwargs(wrap_input, ["lib.cc"])
    upstream_tags_input = ["no-lint"]
    upstream_tags_output = dx_upstream_tags(upstream_tags_input)
    test_input = {"srcs": ["a_test.go"], "tags": ["no-lint"]}
    test_output = dx_test_upstream_kwargs(test_input, ["b_test.go"])
    binary_input = {"copts": ["-Werror"], "srcs": ["a.go"], "tags": ["no-lint"], "visibility": ["//visibility:public"]}
    binary_output = dx_binary_upstream_kwargs(binary_input, [])
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "src path joins package",
                dx_src_path("pkg", "a/B.java"),
                "pkg/a/B.java",
            ),
            expect_equal(
                "src path strips colon",
                dx_src_path("pkg", ":a/B.java"),
                "pkg/a/B.java",
            ),
            expect_equal(
                "src path resolves absolute label",
                dx_src_path("pkg", "//p:a/B.java"),
                "p/a/B.java",
            ),
            expect_equal(
                "src path resolves shorthand label",
                dx_src_path("pkg", "//p/q"),
                "p/q/q",
            ),
            expect_equal(
                "src path resolves root label",
                dx_src_path("pkg", "//:B.java"),
                "B.java",
            ),
            expect_equal(
                "src path at root has no leading slash",
                dx_src_path("", "a/B.java"),
                "a/B.java",
            ),
            expect_equal(
                "src path skips external labels",
                dx_src_path("pkg", "@x//p:B.java"),
                None,
            ),
            expect_equal(
                "src path resolves a same-repo Label",
                dx_src_path("pkg", Label("//p:a/B.java")),
                "p/a/B.java",
            ),
            expect_equal(
                "src path skips an external Label",
                dx_src_path("pkg", Label("@bazel_tools//tools:x")),
                None,
            ),
            expect_equal(
                "warnings_as_errors true picks on",
                dx_warnings_as_errors({"warnings_as_errors": True, "deps": [":a"]}, ["-Werror"], ["-w"]),
                ({"deps": [":a"]}, ["-Werror"]),
            ),
            expect_equal(
                "warnings_as_errors false picks off",
                dx_warnings_as_errors({"warnings_as_errors": False}, ["-Werror"], ["-w"]),
                ({}, ["-w"]),
            ),
            expect_equal(
                "warnings_as_errors unset follows the flag",
                type(dx_warnings_as_errors({}, ["-Werror"])[1]),
                "select",
            ),
            expect_equal(
                "warnings_as_errors none follows the flag",
                type(dx_warnings_as_errors({"warnings_as_errors": None}, ["-Werror"])[1]),
                "select",
            ),
            expect_equal(
                "warnings_as_errors removes the key when unset",
                dx_warnings_as_errors({"warnings_as_errors": None}, ["-Werror"])[0],
                {},
            ),
            expect_equal(
                "append flags with a select sets a missing key",
                type(dx_append_flags({}, "copts", select({"//conditions:default": ["-b"]}))["copts"]),
                "select",
            ),
            expect_equal(
                "append flags with a select extends a list",
                type(dx_append_flags({"copts": ["-a"]}, "copts", select({"//conditions:default": ["-b"]}))["copts"]),
                "select",
            ),
            expect_equal(
                "append_flags keeps a trivial select appendable",
                type(dx_append_flags({"copts": select({"//conditions:default": ["-a"]})}, "copts", ["-b"])["copts"]),
                "select",
            ),
            expect_equal(
                "library upstream visibility override",
                dx_wrap_upstream_kwargs({}, ["lib.cc"], ["//pkg:__pkg__"])["visibility"],
                ["//pkg:__pkg__"],
            ),
            expect_equal(
                "test upstream visibility override",
                dx_test_upstream_kwargs({}, ["a_test.go"], ["//pkg:__pkg__"])["visibility"],
                ["//pkg:__pkg__"],
            ),
            expect_equal(
                "binary upstream visibility override",
                dx_binary_upstream_kwargs({}, [], ["//pkg:__pkg__"])["visibility"],
                ["//pkg:__pkg__"],
            ),
            expect_equal(
                "src path skips non-strings",
                dx_src_path("pkg", None),
                None,
            ),
            expect_equal(
                "library upstream without tags stays private",
                dx_wrap_upstream_kwargs({}, ["lib.cc"]),
                {"srcs": ["lib.cc"], "tags": [DX_UPSTREAM_TAG], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "library upstream none tags become manual",
                dx_wrap_upstream_kwargs({"tags": None}, []),
                {"srcs": [], "tags": [DX_UPSTREAM_TAG], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "library upstream leaves srcs out when srcs is none",
                "srcs" in dx_wrap_upstream_kwargs({}, None),
                False,
            ),
            expect_equal(
                "library upstream drops a stray srcs kwarg when srcs is none",
                "srcs" in dx_wrap_upstream_kwargs({"srcs": ["stray.cc"]}, None),
                False,
            ),
            expect_equal(
                "library upstream passes empty srcs through",
                dx_wrap_upstream_kwargs({}, [])["srcs"],
                [],
            ),
            expect_equal(
                "library upstream keeps manual",
                dx_wrap_upstream_kwargs({"tags": [DX_UPSTREAM_TAG]}, ["lib.cc"])["tags"],
                [DX_UPSTREAM_TAG],
            ),
            expect_equal(
                "library upstream appends manual after user tags",
                dx_wrap_upstream_kwargs({"tags": ["no-lint"]}, [])["tags"],
                ["dx:no-lint", DX_UPSTREAM_TAG],
            ),
            expect_equal(
                "upstream tags for none are manual",
                dx_upstream_tags(None),
                [DX_UPSTREAM_TAG],
            ),
            expect_equal(
                "upstream tags keep one manual and rewrite skip tags",
                dx_upstream_tags([DX_UPSTREAM_TAG, "no-format"]),
                [DX_UPSTREAM_TAG, "dx:no-format"],
            ),
            expect_equal(
                "upstream tags drop run-only no-sandbox",
                dx_upstream_tags(["no-sandbox", "requires-network"]),
                ["requires-network", DX_UPSTREAM_TAG],
            ),
            expect_equal(
                "upstream tags append manual to a new list",
                upstream_tags_output,
                ["dx:no-lint", DX_UPSTREAM_TAG],
            ),
            expect_equal(
                "upstream tags leave their input unchanged",
                upstream_tags_input,
                ["no-lint"],
            ),
            expect_equal(
                "library upstream keeps execution tags in order and rewrites skip tags",
                dx_wrap_upstream_kwargs({"tags": [DX_UPSTREAM_TAG, "block-network", "no-lint"]}, ["lib.cc"])["tags"],
                [DX_UPSTREAM_TAG, "block-network", "dx:no-lint"],
            ),
            expect_equal(
                "library upstream forces private visibility and passes srcs and copts",
                wrap_output,
                {"copts": ["-Werror"], "srcs": ["lib.cc"], "tags": [DX_UPSTREAM_TAG, "dx:no-lint"], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "library upstream leaves its input unchanged",
                wrap_input,
                {"copts": ["-Werror"], "tags": [DX_UPSTREAM_TAG, "no-lint"], "visibility": ["//visibility:public"]},
            ),
            expect_equal(
                "binary empty stays empty",
                dx_binary_forward_kwargs({}),
                {},
            ),
            expect_equal(
                "binary tags ride verbatim including manual",
                dx_binary_forward_kwargs({"tags": [DX_UPSTREAM_TAG, "cpu:4"]}),
                {"tags": [DX_UPSTREAM_TAG, "cpu:4"]},
            ),
            expect_equal(
                "binary hints ride forwarder",
                dx_binary_forward_kwargs({"aspect_hints": ["//core/quality:hint"]}),
                {"aspect_hints": ["//core/quality:hint"]},
            ),
            expect_equal(
                "binary drops non-forwarded attrs",
                dx_binary_forward_kwargs({"timeout": "short", "copts": ["-Werror"]}),
                {},
            ),
            expect_equal(
                "binary exec_compatible_with rides forwarder",
                dx_binary_forward_kwargs({"exec_compatible_with": ["@platforms//os:linux"]}),
                {"exec_compatible_with": ["@platforms//os:linux"]},
            ),
            expect_equal(
                "binary testonly rides forwarder",
                dx_binary_forward_kwargs({"testonly": True}),
                {"testonly": True},
            ),
            expect_equal(
                "binary args ride forwarder",
                dx_binary_forward_kwargs({"args": ["--x"]}),
                {"args": ["--x"]},
            ),
            expect_equal(
                "binary args carry data",
                dx_binary_forward_kwargs({"args": ["--x"], "data": [":d"]}),
                {"args": ["--x"], "data": [":d"]},
            ),
            expect_equal(
                "binary data alone stays upstream",
                dx_binary_forward_kwargs({"data": [":d"]}),
                {},
            ),
            expect_equal(
                "binary none args stay empty",
                dx_binary_forward_kwargs({"args": None, "data": [":d"]}),
                {},
            ),
            expect_equal(
                "binary target_compatible_with rides forwarder",
                dx_binary_forward_kwargs({"target_compatible_with": ["@platforms//os:linux"]}),
                {"target_compatible_with": ["@platforms//os:linux"]},
            ),
            expect_equal(
                "binary forward is the library forward plus run kwargs",
                dx_binary_forward_kwargs(_PARITY_KWARGS),
                dict(dx_wrap_forward_kwargs(_PARITY_KWARGS), args = ["--x"], data = [":d"]),
            ),
            expect_equal(
                "binary upstream keeps testonly and drops empty srcs",
                dx_binary_upstream_kwargs({"testonly": True}, None),
                {"testonly": True, "tags": [DX_UPSTREAM_TAG], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "binary none tags stay empty",
                dx_binary_forward_kwargs({"tags": None}),
                {},
            ),
            expect_equal(
                "test upstream empty stays private",
                dx_test_upstream_kwargs({}),
                {"tags": [DX_UPSTREAM_TAG], "size": "small", "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test upstream keeps manual-only tags",
                dx_test_upstream_kwargs({"tags": [DX_UPSTREAM_TAG]}),
                {"tags": [DX_UPSTREAM_TAG], "size": "small", "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test upstream keeps non-manual tags",
                dx_test_upstream_kwargs({"tags": [DX_UPSTREAM_TAG, "block-network"]}),
                {"tags": [DX_UPSTREAM_TAG, "block-network"], "size": "small", "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test upstream adds manual",
                dx_test_upstream_kwargs({"tags": ["block-network"]}),
                {"tags": ["block-network", DX_UPSTREAM_TAG], "size": "small", "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test upstream drops cpu reservations, which would reach every build action",
                dx_test_upstream_kwargs({"tags": ["cpu:4", "resources:cpu:2", "resources:memory:512"]})["tags"],
                ["resources:memory:512", DX_UPSTREAM_TAG],
            ),
            expect_equal(
                "test upstream drops shard_count, the forwarder shards",
                dx_test_upstream_kwargs({"shard_count": 2}),
                {"tags": [DX_UPSTREAM_TAG], "size": "small", "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test upstream forces private visibility",
                dx_test_upstream_kwargs({"visibility": ["//visibility:public"]}),
                {"tags": [DX_UPSTREAM_TAG], "size": "small", "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test upstream sets srcs when given",
                dx_test_upstream_kwargs({}, ["hello_test.go"]),
                {"tags": [DX_UPSTREAM_TAG], "size": "small", "visibility": ["//visibility:private"], "srcs": ["hello_test.go"]},
            ),
            expect_equal(
                "test upstream keeps compiler flags",
                dx_test_upstream_kwargs({"copts": ["-Werror"]}),
                {"copts": ["-Werror"], "tags": [DX_UPSTREAM_TAG], "size": "small", "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test upstream rewrites skip tags and adds manual",
                dx_test_upstream_kwargs({"tags": ["no-lint", "block-network"]})["tags"],
                ["dx:no-lint", "block-network", DX_UPSTREAM_TAG],
            ),
            expect_equal(
                "test upstream rewrites skip tags after manual",
                dx_test_upstream_kwargs({"tags": [DX_UPSTREAM_TAG, "no-format"]})["tags"],
                [DX_UPSTREAM_TAG, "dx:no-format"],
            ),
            expect_equal(
                "test upstream sets small size, srcs and rewrites skip tags",
                test_output,
                {"size": "small", "srcs": ["b_test.go"], "tags": ["dx:no-lint", DX_UPSTREAM_TAG], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test upstream leaves its input unchanged",
                test_input,
                {"srcs": ["a_test.go"], "tags": ["no-lint"]},
            ),
            expect_equal(
                "binary upstream empty stays private",
                dx_binary_upstream_kwargs({}, []),
                {"tags": [DX_UPSTREAM_TAG], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "binary upstream sets srcs when given",
                dx_binary_upstream_kwargs({"srcs": ["old.go"]}, ["main.go"]),
                {"srcs": ["main.go"], "tags": [DX_UPSTREAM_TAG], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "binary upstream drops srcs when empty",
                dx_binary_upstream_kwargs({"srcs": ["old.go"]}, []),
                {"tags": [DX_UPSTREAM_TAG], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "binary upstream drops srcs when none",
                dx_binary_upstream_kwargs({"srcs": ["old.go"]}, None),
                {"tags": [DX_UPSTREAM_TAG], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "library forward empty stays empty",
                dx_wrap_forward_kwargs({}),
                {},
            ),
            expect_equal(
                "library forward keeps hints, tags, testonly and compatibility",
                dx_wrap_forward_kwargs({
                    "aspect_hints": ["//hints:a"],
                    "tags": ["no-lint"],
                    "target_compatible_with": ["@platforms//os:linux"],
                    "testonly": True,
                }),
                {
                    "aspect_hints": ["//hints:a"],
                    "tags": ["no-lint"],
                    "target_compatible_with": ["@platforms//os:linux"],
                    "testonly": True,
                },
            ),
            expect_equal(
                "library forward keeps select compatibility",
                dx_wrap_forward_kwargs({"target_compatible_with": select({"//conditions:default": ["@platforms//:incompatible"]})}).keys(),
                ["target_compatible_with"],
            ),
            expect_equal(
                "library forward drops hdrs and copts",
                dx_wrap_forward_kwargs({"copts": ["-Werror"], "hdrs": ["a.h"], "testonly": False}),
                {"testonly": False},
            ),
            expect_equal(
                "library forward drops none tags",
                dx_wrap_forward_kwargs({"tags": None}),
                {},
            ),
            expect_equal(
                "binary upstream rewrites skip tags and keeps manual",
                dx_binary_upstream_kwargs({"tags": [DX_UPSTREAM_TAG, "no-lint", "block-network"]}, [])["tags"],
                [DX_UPSTREAM_TAG, "dx:no-lint", "block-network"],
            ),
            expect_equal(
                "binary upstream appends manual after user tags",
                dx_binary_upstream_kwargs({"tags": ["no-format", "block-network"]}, [])["tags"],
                ["dx:no-format", "block-network", DX_UPSTREAM_TAG],
            ),
            expect_equal(
                "binary upstream forces private visibility and keeps copts",
                binary_output,
                {"copts": ["-Werror"], "tags": ["dx:no-lint", DX_UPSTREAM_TAG], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "binary upstream leaves its input unchanged",
                binary_input,
                {"copts": ["-Werror"], "srcs": ["a.go"], "tags": ["no-lint"], "visibility": ["//visibility:public"]},
            ),
            expect_equal(
                "test forward empty stays empty",
                dx_test_forward_kwargs({}),
                {"size": "small"},
            ),
            expect_equal(
                "test forward keeps manual and moves cpu to test_cpu",
                dx_test_forward_kwargs({"tags": [DX_UPSTREAM_TAG, "cpu:4"]}),
                {"tags": [DX_UPSTREAM_TAG], "size": "small", "test_cpu": 4},
            ),
            expect_equal(
                "test forward keeps manual-only",
                dx_test_forward_kwargs({"tags": [DX_UPSTREAM_TAG]}),
                {"tags": [DX_UPSTREAM_TAG], "size": "small"},
            ),
            expect_equal(
                "test forward keeps timeout and flaky",
                dx_test_forward_kwargs({"timeout": "short", "flaky": True}),
                {"timeout": "short", "flaky": True, "size": "small"},
            ),
            expect_equal(
                "test forward keeps flaky",
                dx_test_forward_kwargs({"flaky": True}),
                {"flaky": True, "size": "small"},
            ),
            expect_equal(
                "test forward keeps args",
                dx_test_forward_kwargs({"args": ["--gtest_filter=Foo.*"]}),
                {"args": ["--gtest_filter=Foo.*"], "size": "small"},
            ),
            expect_equal(
                "test forward keeps data with args",
                dx_test_forward_kwargs({"args": ["$(rootpath :d)"], "data": [":d"]}),
                {"args": ["$(rootpath :d)"], "data": [":d"], "size": "small"},
            ),
            expect_equal(
                "test forward drops data without args",
                dx_test_forward_kwargs({"data": [":d"]}),
                {"size": "small"},
            ),
            expect_equal(
                "test forward carries env",
                dx_test_forward_kwargs({"env": {"K": "1"}, "env_inherit": ["HOME"]}),
                {"env": {"K": "1"}, "env_inherit": ["HOME"], "size": "small"},
            ),
            expect_equal(
                "test forward rides hints",
                dx_test_forward_kwargs({"aspect_hints": ["//core/quality:hint"]}),
                {"aspect_hints": ["//core/quality:hint"], "size": "small"},
            ),
            expect_equal(
                "test forward rides exec_properties",
                dx_test_forward_kwargs({"exec_properties": {"Pool": "gpu"}}),
                {"exec_properties": {"Pool": "gpu"}, "size": "small"},
            ),
            expect_equal(
                "test forward drops other exec group properties",
                dx_test_forward_kwargs({"exec_properties": {"cpp_link.Pool": "c"}}),
                {"size": "small"},
            ),
            expect_equal(
                "test forward keeps test and unprefixed properties",
                dx_test_forward_kwargs({"exec_properties": {"Pool": "a", "test.Pool": "b", "cpp_link.Pool": "c"}}),
                {"exec_properties": {"Pool": "a", "test.Pool": "b"}, "size": "small"},
            ),
            expect_equal(
                "test forward rides exec_compatible_with",
                dx_test_forward_kwargs({"exec_compatible_with": ["@platforms//os:linux"]}),
                {"exec_compatible_with": ["@platforms//os:linux"], "size": "small"},
            ),
            expect_equal(
                "test forward rides exec_group_compatible_with",
                dx_test_forward_kwargs({"exec_group_compatible_with": {"test": ["@platforms//os:linux"], "cpp_link": ["@platforms//cpu:x86_64"]}}),
                {"exec_group_compatible_with": {"test": ["@platforms//os:linux"]}, "size": "small"},
            ),
            expect_equal(
                "test forward keeps upstream-only exec groups upstream",
                dx_test_forward_kwargs({"exec_group_compatible_with": {"cpp_link": ["@platforms//cpu:x86_64"]}}),
                {"size": "small"},
            ),
            expect_equal(
                "test upstream keeps exec groups",
                dx_test_upstream_kwargs({"exec_group_compatible_with": {"test": ["@platforms//os:linux"], "cpp_link": ["@platforms//cpu:x86_64"]}}),
                {"exec_group_compatible_with": {"test": ["@platforms//os:linux"], "cpp_link": ["@platforms//cpu:x86_64"]}, "tags": [DX_UPSTREAM_TAG], "size": "small", "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test forward leaves exec groups input unchanged",
                _forwarded_exec_groups_input(),
                {"exec_group_compatible_with": {"test": ["@platforms//os:linux"], "cpp_link": ["@platforms//cpu:x86_64"]}},
            ),
            expect_equal(
                "test forward rides local",
                dx_test_forward_kwargs({"local": True}),
                {"local": True, "size": "small"},
            ),
            expect_equal(
                "test forward keeps exec placement, drops copts",
                dx_test_forward_kwargs({"local": True, "exec_properties": {"Pool": "gpu"}, "copts": ["-Werror"]}),
                {"local": True, "exec_properties": {"Pool": "gpu"}, "size": "small"},
            ),
            expect_equal(
                "test upstream keeps exec placement",
                dx_test_upstream_kwargs({"exec_properties": {"Pool": "gpu"}}),
                {"exec_properties": {"Pool": "gpu"}, "tags": [DX_UPSTREAM_TAG], "size": "small", "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test upstream drops env",
                dx_test_upstream_kwargs({"env": {"K": "1"}, "env_inherit": ["HOME"]}),
                {"tags": [DX_UPSTREAM_TAG], "size": "small", "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "test forward defaults size to small",
                dx_test_forward_kwargs({"tags": ["a"]})["size"],
                "small",
            ),
            expect_equal(
                "test forward keeps an explicit size",
                dx_test_forward_kwargs({"size": "medium"})["size"],
                "medium",
            ),
            expect_equal(
                "test forward drops non-test attrs",
                dx_test_forward_kwargs({"copts": ["-Werror"]}),
                {"size": "small"},
            ),
        ],
    )

def fuzz_bench_kwargs_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "bench split sends size and timeout to the runner",
                split_test_kwargs({"size": "large", "timeout": "long", "srcs": ["a"]}),
                ({"srcs": ["a"]}, {"size": "large", "timeout": "long"}),
            ),
            expect_equal(
                "bench split sends env and args to the runner",
                split_test_kwargs({"env": {"BENCH_MODE": "fast"}, "args": ["-test.short"], "deps": ["d"]}),
                ({"deps": ["d"]}, {"env": {"BENCH_MODE": "fast"}, "args": ["-test.short"]}),
            ),
            expect_equal(
                "bench split drops tags and testonly",
                split_test_kwargs({"tags": ["t"], "testonly": True}),
                ({}, {}),
            ),
            expect_equal(
                "runner split keeps only args and target_compatible_with",
                split_runner_kwargs({"args": ["a"], "target_compatible_with": ["@platforms//:incompatible"], "size": "large", "env": {"K": "1"}}),
                ({"size": "large", "env": {"K": "1"}}, {"args": ["a"], "target_compatible_with": ["@platforms//:incompatible"]}),
            ),
            expect_equal(
                "bench size defaults to small",
                with_default_size({}),
                {"size": "small"},
            ),
            expect_equal(
                "bench keeps an explicit size",
                with_default_size({"size": "large"}),
                {"size": "large"},
            ),
            expect_equal(
                "bench tags gain dx-bench once and keep order",
                (merge_tags(["extra", "dx-bench"], "dx-bench"), merge_tags(None, "dx-bench")),
                (["extra", "dx-bench"], ["dx-bench"]),
            ),
        ],
    )

def wrapper_symlink_naming_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "extensionless upstream keeps the forwarder name",
                dx_symlink_executable_name("hello", struct(basename = "hello")),
                "hello",
            ),
            expect_equal(
                "windows executables stay .exe",
                dx_symlink_executable_name("hello", struct(basename = "hello.exe")),
                "hello.exe",
            ),
            expect_equal(
                "windows batch launchers stay .bat",
                dx_symlink_executable_name("hello", struct(basename = "hello.bat")),
                "hello.bat",
            ),
            expect_equal(
                "powershell and py launchers keep their own suffix",
                [
                    dx_symlink_executable_name("greet", struct(basename = "greet.ps1")),
                    dx_symlink_executable_name("greet", struct(basename = "greet.py")),
                ],
                ["greet.ps1", "greet.py"],
            ),
            expect_equal(
                "upstream basenames map onto the forwarder name",
                [
                    dx_symlink_executable_name("hello", struct(basename = "hello_upstream")),
                    dx_symlink_executable_name("hello", struct(basename = "hello_upstream.exe")),
                ],
                ["hello", "hello.exe"],
            ),
            expect_equal(
                "dotted target names keep the whole name",
                [
                    dx_symlink_executable_name("tool.v2", struct(basename = "tool.v2_upstream")),
                    dx_symlink_executable_name("tool.v2", struct(basename = "tool.v2_upstream.exe")),
                    dx_symlink_executable_name("tool.v2", struct(basename = "tool.v2_upstream.bat")),
                ],
                ["tool.v2", "tool.v2.exe", "tool.v2.bat"],
            ),
            expect_equal(
                "other executables keep their own suffix",
                dx_symlink_executable_name("deploy", struct(basename = "push.sh")),
                "deploy.sh",
            ),
            expect_equal(
                "a longer upstream name is not a match",
                dx_symlink_executable_name("hello", struct(basename = "hello_upstream2")),
                "hello",
            ),
        ],
    )

_SMALLEST_CI_BUDGET_MB = 1400

def wrapper_resource_tags_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "forward kwargs add the memory tag to empty tags",
                dx_test_forward_kwargs({"size": "large", "tags": []})["tags"],
                ["resources:memory:2048"],
            ),
            expect_equal(
                "forward kwargs add the memory tag after user tags",
                dx_test_forward_kwargs({"size": "large", "tags": ["x"]})["tags"],
                ["x", "resources:memory:2048"],
            ),
            expect_equal(
                "forward kwargs keep small empty tags empty",
                dx_test_forward_kwargs({"size": "small", "tags": []})["tags"],
                [],
            ),
            expect_equal(
                "upstream kwargs keep size and hints and mark manual",
                dx_test_upstream_kwargs({"tags": ["x"], "size": "large", "aspect_hints": ["//h"]}, None),
                {"tags": ["x", DX_UPSTREAM_TAG], "size": "large", "aspect_hints": ["//h"], "visibility": ["//visibility:private"]},
            ),
            expect_equal(
                "small tests declare nothing",
                dx_test_resource_tags("small", ["a"]),
                ["a"],
            ),
            expect_equal(
                "unsized tests declare nothing",
                dx_test_resource_tags(None, None),
                [],
            ),
            expect_equal(
                "large tests declare 2 GB",
                dx_test_resource_tags("large", ["a"]),
                ["a", "resources:memory:2048"],
            ),
            expect_equal(
                "enormous tests declare 4 GB",
                dx_test_resource_tags("enormous", None),
                ["resources:memory:4096"],
            ),
            expect_equal(
                "explicit memory tags win and cpu tags leave",
                dx_test_resource_tags("large", ["resources:memory:512", "resources:cpu:1", "cpu:3"]),
                ["resources:memory:512"],
            ),
            expect_equal(
                "a lone nested_bazel tag keeps the default memory",
                dx_test_resource_tags("large", ["resources:nested_bazel:1"]),
                ["resources:nested_bazel:1", "resources:memory:2048"],
            ),
            expect_equal(
                "small and unsized tests reserve no cpu",
                [dx_test_cpu("small", ["a"]), dx_test_cpu(None, None)],
                [0, 0],
            ),
            expect_equal(
                "large and enormous tests reserve 2 and 4 cpus",
                [dx_test_cpu("large", None), dx_test_cpu("enormous", [])],
                [2, 4],
            ),
            expect_equal(
                "an explicit cpu tag wins over the size default, in either spelling",
                [dx_test_cpu("large", ["resources:cpu:8"]), dx_test_cpu("enormous", ["cpu:1"]), dx_test_cpu("small", ["resources:cpu:3"])],
                [8, 1, 3],
            ),
            expect_equal(
                "without_cpu_tags drops both spellings and keeps the rest",
                dx_without_cpu_tags(["cpu:4", "a", "resources:cpu:2", "resources:memory:1", "@platforms//cpu:x86_64"]),
                ["a", "resources:memory:1", "@platforms//cpu:x86_64"],
            ),
            expect_equal(
                "zero cpus returns no execution info",
                dx_test_execution_info(0),
                [],
            ),
            expect_equal(
                "cpus become a resources:cpu execution requirement of the test action",
                [info.requirements for info in dx_test_execution_info(2)],
                [{"resources:cpu:2": ""}],
            ),
            expect_equal(
                "forwarded large tests carry memory as a tag and cpu as test_cpu",
                dx_test_forward_kwargs({"size": "large", "tags": ["a"]}),
                {"size": "large", "tags": ["a", "resources:memory:2048"], "test_cpu": 2},
            ),
            expect_equal(
                "nested Bazel tests keep 2 cpus and 2560 MB through the test wrapper",
                [[t for t in dx_test_forward_kwargs({"size": "large", "tags": NESTED_BAZEL_TAGS})["tags"] if t.startswith("resources:")], dx_test_forward_kwargs({"size": "large", "tags": NESTED_BAZEL_TAGS})["test_cpu"]],
                [["resources:memory:2560", "resources:nested_bazel:1"], 2],
            ),
            expect_equal(
                "nested Bazel tests default to size large",
                nested_bazel_size("t"),
                "large",
            ),
            expect_equal(
                "nested Bazel tests may ask for enormous",
                [nested_bazel_size("t", "large"), nested_bazel_size("t", "enormous")],
                ["large", "enormous"],
            ),
            expect_equal(
                "bundler actions reserve the same memory on every host",
                [dx_bundler_resources("linux", 0), dx_bundler_resources("osx", 0), dx_bundler_resources("windows", 0)],
                [{"cpu": 1, "memory": 512}] * 3,
            ),
            expect_equal(
                "bundler actions fit the macOS CI budget",
                dx_bundler_resources("osx", 0)["memory"] <= _SMALLEST_CI_BUDGET_MB,
                True,
            ),
            expect_equal(
                "bundler actions reserve the light memory on every host",
                [dx_bundler_resources("linux", 0), dx_bundler_resources("osx", 0)],
                [dx_quality_resource_set(["light"])("linux", 0), dx_quality_resource_set(["light"])("osx", 0)],
            ),
            expect_equal(
                "light quality actions reserve the same memory on every host",
                [dx_quality_resource_set(["light"])(host, 0) for host in ["linux", "osx", "windows"]],
                [{"cpu": 1, "memory": 512}] * 3,
            ),
            expect_equal(
                "syntax checks reserve the light memory on every host",
                [dx_syntax_resources("linux", 0), dx_syntax_resources("osx", 0)],
                [dx_quality_resource_set(["light"])("linux", 0), dx_quality_resource_set(["light"])("osx", 0)],
            ),
            expect_equal(
                "tiny quality actions reserve a quarter cpu and 64 MB on every host",
                [dx_quality_resource_set(["tiny"])(host, 0) for host in ["linux", "osx", "windows"]],
                [{"cpu": 0.25, "memory": 64}] * 3,
            ),
            expect_equal(
                "a tiny tool beside a light one reserves the light tier",
                dx_quality_resource_set(["tiny", "light"])("linux", 0),
                {"cpu": 1, "memory": 512},
            ),
            expect_equal(
                "quality actions take the costliest tier",
                [
                    dx_quality_resource_set(["light", "heavy"])("linux", 0),
                    dx_quality_resource_set(["medium", "light"])("linux", 0),
                ],
                [{"cpu": 2, "memory": 768}, {"cpu": 1, "memory": 512}],
            ),
            expect_equal(
                "medium and heavy quality actions reserve the same memory on every host",
                [
                    dx_quality_resource_set([tier])(host, 0)
                    for tier in ["medium", "heavy"]
                    for host in ["linux", "osx", "windows"]
                ],
                [{"cpu": 1, "memory": 512}] * 3 + [{"cpu": 2, "memory": 768}] * 3,
            ),
            expect_equal(
                "a heavy and a light quality action fit the smallest CI budget together",
                dx_quality_resource_set(["heavy"])("osx", 0)["memory"] + dx_quality_resource_set(["light"])("osx", 0)["memory"] <= _SMALLEST_CI_BUDGET_MB,
                True,
            ),
            expect_equal(
                "node quality actions reserve one cpu and sit between medium and heavy",
                [
                    dx_quality_resource_set(["node"])("linux", 0),
                    dx_quality_resource_set(["medium", "node"])("linux", 0),
                    dx_quality_resource_set(["node", "heavy"])("linux", 0),
                ],
                [{"cpu": 1, "memory": 640}, {"cpu": 1, "memory": 640}, {"cpu": 2, "memory": 768}],
            ),
            expect_equal(
                "a node and a light quality action fit the smallest CI budget together",
                dx_quality_resource_set(["node"])("osx", 0)["memory"] + dx_quality_resource_set(["light"])("osx", 0)["memory"] <= _SMALLEST_CI_BUDGET_MB,
                True,
            ),
            expect_equal(
                "no quality tier reserves more than the smallest CI budget on any host",
                [
                    tier + "/" + host
                    for tier in DX_QUALITY_TIERS
                    for host in ["linux", "osx", "windows"]
                    if dx_quality_resource_set([tier])(host, 0)["memory"] > _SMALLEST_CI_BUDGET_MB
                ] + [
                    "syntax/" + host
                    for host in ["linux", "osx", "windows"]
                    if dx_syntax_resources(host, 0)["memory"] > _SMALLEST_CI_BUDGET_MB
                ],
                [],
            ),
            expect_equal(
                "quality actions with no launched tool are light",
                dx_quality_resource_set([])("linux", 0),
                {"cpu": 1, "memory": 512},
            ),
        ],
    )
