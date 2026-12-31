"""Unit tests for the wrapper forward specs and kwarg hooks."""

load("//core:fuzz_bench.bzl", "merge_tags", "split_runner_kwargs", "split_test_kwargs", "with_default_size")
load("//core:outputs.bzl", "DX_UPSTREAM_TAG", "dx_pick_kwargs")
load("//core:resources.bzl", "DX_QUALITY_TIERS", "dx_bundler_resources", "dx_quality_resource_set", "dx_syntax_resources", "dx_test_execution_info", "dx_test_resources", "dx_without_cpu_tags", "dx_without_resource_tags")
load("//core:wrapper.bzl", "dx_append_flags", "dx_binary_forward_kwargs", "dx_binary_upstream_kwargs", "dx_forward_spec", "dx_forward_spec_error", "dx_language_kwargs", "dx_prepend_flags", "dx_setdefaults", "dx_src_path", "dx_symlink_executable_name", "dx_test_forward_kwargs", "dx_test_upstream_kwargs", "dx_testonly_rejection", "dx_upstream_tags", "dx_warnings_as_errors", "dx_wrap_forward_kwargs", "dx_wrap_upstream_kwargs")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//tools/testing:nested_bazel.bzl", "NESTED_BAZEL_TAGS", "nested_bazel_size", "nested_bazel_timeout")

visibility("private")

_OWN_PLATFORM = str(Label("//tools/platforms:linux_riscv64"))

_MIN_OS = {"ios": "99.0"}

# Why: lists platforms as data and restricts no target.
_PARITY_KWARGS = {
    "aspect_hints": ["//core/quality:hint"],
    "tags": ["cpu:4"],
    "testonly": True,
    "target_compatible_with": ["@platforms//os:linux"],
    "args": ["--x"],
    "data": [":d"],
    "copts": ["-Werror"],
}

_PICK_CASES = [
    ("keeps only the named keys", {"copts": ["-O2"], "tags": ["a"]}, ["tags"], {"tags": ["a"]}),
    ("drops none and absent keys", {"tags": None}, ["tags", "testonly"], {}),
    ("keeps false, zero and empty values", {"deps": [], "local": False, "shard_count": 0}, ["deps", "local", "shard_count"], {"deps": [], "local": False, "shard_count": 0}),
    ("of no keys is empty", {"tags": ["a"]}, [], {}),
]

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
                "library rejects coverage tools",
                dx_forward_spec_error(dx_forward_spec(coverage_tools = {"tool": None}), "library"),
                "dx_forward_spec: coverage_tools does not apply to library rules",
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
                "every kind takes extra providers",
                [dx_forward_spec_error(dx_forward_spec(extra_providers = len), kind) for kind in ["library", "executable", "test"]],
                ["", "", ""],
            ),
        ],
    )

def _forwarded_exec_groups_input():
    """Returns the exec group kwargs after one forward pass reads them."""
    kwargs = {"exec_group_compatible_with": {"test": ["@platforms//os:linux"], "cpp_link": ["@platforms//cpu:x86_64"]}}
    dx_test_forward_kwargs(kwargs)
    return kwargs

def wrapper_kwarg_hooks_tests(name):
    """Checks the append-flags, setdefaults, language and pick kwargs hooks."""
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
                "prepend flags keeps every flag of the user last",
                [dx_prepend_flags(kwargs, "copts", ["-Wall", "-Wundef"])["copts"] for kwargs in [{}, {"copts": None}, {"copts": ["-Wno-undef", "-Wall"]}]],
                [["-Wall", "-Wundef"], ["-Wall", "-Wundef"], ["-Wall", "-Wundef", "-Wno-undef", "-Wall"]],
            ),
            expect_equal(
                "prepend flags keeps a select",
                type(dx_prepend_flags({"copts": select({"//conditions:default": ["-O2"]})}, "copts", ["-Wall"])["copts"]),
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
                "language kwargs append the platform guard",
                dx_language_kwargs({"tags": ["a"], "target_compatible_with": ["x"]}, ["y"]),
                {"tags": ["a"], "target_compatible_with": ["x", "y"]},
            ),
        ] + [
            expect_equal("pick " + what, dx_pick_kwargs(kwargs, keys), want)
            for what, kwargs, keys, want in _PICK_CASES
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
                "warnings_as_errors unset picks on",
                dx_warnings_as_errors({}, ["-Werror"])[1],
                ["-Werror"],
            ),
            expect_equal(
                "warnings_as_errors none picks on",
                dx_warnings_as_errors({"warnings_as_errors": None}, ["-Werror"])[1],
                ["-Werror"],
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
                "test upstream drops its reservations, which would reach every build action",
                dx_test_upstream_kwargs({"tags": ["cpu:4", "resources:cpu:2", "resources:memory:512"]})["tags"],
                [DX_UPSTREAM_TAG],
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
                "every forward carries platforms",
                [forward({"platforms": [_OWN_PLATFORM]})["platforms"] for forward in [dx_wrap_forward_kwargs, dx_binary_forward_kwargs, dx_test_forward_kwargs]],
                [[_OWN_PLATFORM]] * 3,
            ),
            expect_equal(
                "no upstream takes platforms",
                ["platforms" in upstream for upstream in [
                    dx_wrap_upstream_kwargs({"platforms": [_OWN_PLATFORM]}),
                    dx_binary_upstream_kwargs({"platforms": [_OWN_PLATFORM]}, []),
                    dx_test_upstream_kwargs({"platforms": [_OWN_PLATFORM]}),
                ]],
                [False] * 3,
            ),
            expect_equal(
                "every forward carries min_os",
                [forward({"min_os": _MIN_OS})["min_os"] for forward in [dx_wrap_forward_kwargs, dx_binary_forward_kwargs, dx_test_forward_kwargs]],
                [_MIN_OS] * 3,
            ),
            expect_equal(
                "no upstream takes min_os",
                ["min_os" in upstream for upstream in [
                    dx_wrap_upstream_kwargs({"min_os": _MIN_OS}),
                    dx_binary_upstream_kwargs({"min_os": _MIN_OS}, []),
                    dx_test_upstream_kwargs({"min_os": _MIN_OS}),
                ]],
                [False] * 3,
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
                "test forward keeps manual and moves cpu to test_resources",
                dx_test_forward_kwargs({"tags": [DX_UPSTREAM_TAG, "cpu:4"]}),
                {"tags": [DX_UPSTREAM_TAG], "size": "small", "test_resources": ["resources:cpu:4"]},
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
                "runner split keeps args, env and the attributes both parts take",
                split_runner_kwargs({"args": ["a"], "deprecation": "old", "target_compatible_with": ["@platforms//:incompatible"], "size": "large", "env": {"K": "1"}}),
                (
                    {"deprecation": "old", "target_compatible_with": ["@platforms//:incompatible"], "size": "large"},
                    {"args": ["a"], "env": {"K": "1"}, "deprecation": "old", "target_compatible_with": ["@platforms//:incompatible"]},
                ),
            ),
            expect_equal(
                "bench split gives deprecation, target_compatible_with and toolchains to both parts",
                split_test_kwargs({"deprecation": "old", "target_compatible_with": ["@platforms//:incompatible"], "toolchains": [":vars"]}),
                ({"deprecation": "old", "target_compatible_with": ["@platforms//:incompatible"], "toolchains": [":vars"]},) * 2,
            ),
            expect_equal(
                "bench split gives the exec attributes to both parts",
                split_test_kwargs({"exec_compatible_with": [":c"], "exec_group_compatible_with": {"test": [":c"]}, "exec_properties": {"cpu": "4"}}),
                ({"exec_compatible_with": [":c"], "exec_group_compatible_with": {"test": [":c"]}, "exec_properties": {"cpu": "4"}},) * 2,
            ),
            expect_equal(
                "bench split sends env_inherit to the runner",
                split_test_kwargs({"env_inherit": ["HOME"], "deps": ["d"]}),
                ({"deps": ["d"]}, {"env_inherit": ["HOME"]}),
            ),
            expect_equal(
                "only testonly = False is rejected",
                [dx_testonly_rejection(kwargs) != None for kwargs in [{"testonly": False}, {"testonly": True}, {"testonly": None}, {}]],
                [True, False, False, False],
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

def _upstream_file(basename, directory = ""):
    """Fakes the two File fields the forwarder naming reads."""
    return struct(basename = basename, dirname = "bazel-out/bin/pkg" + ("/" + directory if directory else ""))

def wrapper_symlink_naming_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "extensionless upstream keeps the forwarder name",
                dx_symlink_executable_name("hello", _upstream_file("hello")),
                "hello",
            ),
            expect_equal(
                "windows executables stay .exe",
                dx_symlink_executable_name("hello", _upstream_file("hello.exe")),
                "hello.exe",
            ),
            expect_equal(
                "windows batch launchers stay .bat",
                dx_symlink_executable_name("hello", _upstream_file("hello.bat")),
                "hello.bat",
            ),
            expect_equal(
                "powershell and py launchers keep their own suffix",
                [
                    dx_symlink_executable_name("greet", _upstream_file("greet.ps1")),
                    dx_symlink_executable_name("greet", _upstream_file("greet.py")),
                ],
                ["greet.ps1", "greet.py"],
            ),
            expect_equal(
                "upstream basenames map onto the forwarder name",
                [
                    dx_symlink_executable_name("hello", _upstream_file("hello_upstream")),
                    dx_symlink_executable_name("hello", _upstream_file("hello_upstream.exe")),
                ],
                ["hello", "hello.exe"],
            ),
            expect_equal(
                "dotted target names keep the whole name",
                [
                    dx_symlink_executable_name("tool.v2", _upstream_file("tool.v2_upstream")),
                    dx_symlink_executable_name("tool.v2", _upstream_file("tool.v2_upstream.exe")),
                    dx_symlink_executable_name("tool.v2", _upstream_file("tool.v2_upstream.bat")),
                ],
                ["tool.v2", "tool.v2.exe", "tool.v2.bat"],
            ),
            expect_equal(
                "other executables keep their own suffix",
                dx_symlink_executable_name("deploy", _upstream_file("push.sh")),
                "deploy.sh",
            ),
            expect_equal(
                "a longer upstream name is not a match",
                dx_symlink_executable_name("hello", _upstream_file("hello_upstream2")),
                "hello",
            ),
            expect_equal(
                "an upstream built in <name>_upstream/ keeps its own filename",
                [
                    dx_symlink_executable_name("probe.so", _upstream_file("libprobe.so", "probe.so_upstream")),
                    dx_symlink_executable_name("sub/plugin", _upstream_file("plugin.dll", "sub/plugin_upstream")),
                ],
                ["libprobe.so", "sub/plugin.dll"],
            ),
        ],
    )

_SMALLEST_CI_BUDGET_MB = 1400

_TIER_PAIRS = [
    [cheaper, dearer]
    for rank, dearer in enumerate(DX_QUALITY_TIERS)
    for cheaper in DX_QUALITY_TIERS[:rank]
]

def _tier_resources(tiers):
    """Returns the resources a quality action with these tool tiers reserves."""
    return dx_quality_resource_set(tiers)("linux", 0)

def wrapper_resource_tags_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "forward kwargs keep large empty tags empty",
                dx_test_forward_kwargs({"size": "large", "tags": []})["tags"],
                [],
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
                "large and enormous tests leave memory to the Bazel size default",
                [dx_test_forward_kwargs({"size": size, "tags": ["a"]})["tags"] for size in ["large", "enormous"]],
                [["a"], ["a"]],
            ),
            expect_equal(
                "explicit memory tags stay and cpu tags leave",
                dx_without_cpu_tags(["resources:memory:512", "resources:cpu:1", "cpu:3"]),
                ["resources:memory:512"],
            ),
            expect_equal(
                "small and unsized tests reserve no cpu",
                [dx_test_resources("small", ["a"]), dx_test_resources(None, None)],
                [[], []],
            ),
            expect_equal(
                "large and enormous tests reserve 2 and 4 cpus",
                [dx_test_resources("large", None), dx_test_resources("enormous", [])],
                [["resources:cpu:2"], ["resources:cpu:4"]],
            ),
            expect_equal(
                "an explicit cpu tag wins over the size default, in either spelling",
                [dx_test_resources("large", ["resources:cpu:8"]), dx_test_resources("enormous", ["cpu:1"]), dx_test_resources("small", ["resources:cpu:3"])],
                [["resources:cpu:8"], ["resources:cpu:1"], ["resources:cpu:3"]],
            ),
            expect_equal(
                "a fractional cpu tag reserves the next whole cpu",
                [dx_test_resources("small", ["resources:cpu:%s" % amount]) for amount in ["0.5", "2.0", "1.25", ".5"]],
                [["resources:cpu:1"], ["resources:cpu:2"], ["resources:cpu:2"], ["resources:cpu:1"]],
            ),
            expect_equal(
                "without_cpu_tags drops both spellings and keeps the rest",
                dx_without_cpu_tags(["cpu:4", "a", "resources:cpu:2", "resources:memory:1", "@platforms//cpu:x86_64"]),
                ["a", "resources:memory:1", "@platforms//cpu:x86_64"],
            ),
            expect_equal(
                "without_resource_tags drops every reservation and keeps the rest",
                dx_without_resource_tags(["cpu:4", "a", "resources:cpu:2", "resources:memory:1", "@platforms//cpu:x86_64"]),
                ["a", "@platforms//cpu:x86_64"],
            ),
            expect_equal(
                "no reservations return no execution info",
                dx_test_execution_info([]),
                [],
            ),
            expect_equal(
                "a reservation of the test replaces that of a requirement for the same resource alone",
                [info.requirements for info in dx_test_execution_info(["resources:cpu:2", "resources:gpu:2"], {"requires-gpu": "", "resources:gpu:1": "", "resources:gpu_memory:1": ""})],
                [{"requires-gpu": "", "resources:cpu:2": "", "resources:gpu:2": "", "resources:gpu_memory:1": ""}],
            ),
            expect_equal(
                "forwarded large tests carry cpu as test_resources",
                dx_test_forward_kwargs({"size": "large", "tags": ["a"]}),
                {"size": "large", "tags": ["a"], "test_resources": ["resources:cpu:2"]},
            ),
            expect_equal(
                "nested Bazel tests keep 2 cpus and 1408 MB through the test wrapper",
                dx_test_forward_kwargs({"size": "large", "tags": NESTED_BAZEL_TAGS})["test_resources"],
                ["resources:cpu:2", "resources:memory:1408", "resources:nested_bazel:1"],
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
                "a large nested Bazel test stops after a moderate timeout, an enormous one after its own, and a given timeout wins",
                [nested_bazel_timeout("large"), nested_bazel_timeout("enormous"), nested_bazel_timeout("large", "long")],
                ["moderate", None, "long"],
            ),
            expect_equal(
                "quality tiers are ordered by cost",
                [
                    cheaper + " costs more than " + dearer
                    for (cheaper, dearer) in _TIER_PAIRS
                    for resource in ["cpu", "memory"]
                    if _tier_resources([cheaper])[resource] > _tier_resources([dearer])[resource]
                ],
                [],
            ),
            expect_equal(
                "quality actions take the costliest tier in either order",
                [
                    pair
                    for pair in _TIER_PAIRS
                    for tiers in [pair, reversed(pair)]
                    if _tier_resources(tiers) != _tier_resources([pair[1]])
                ],
                [],
            ),
            expect_equal(
                "a heavy and a light quality action fit the smallest CI budget together",
                _tier_resources(["heavy"])["memory"] + _tier_resources(["light"])["memory"] <= _SMALLEST_CI_BUDGET_MB,
                True,
            ),
            expect_equal(
                "no action reserves more than the smallest CI budget on any host",
                [
                    name + "/" + host
                    for name, resources in ({tier: dx_quality_resource_set([tier]) for tier in DX_QUALITY_TIERS} | {"bundler": dx_bundler_resources, "syntax": dx_syntax_resources}).items()
                    for host in ["linux", "osx", "windows"]
                    if resources(host, 0)["memory"] > _SMALLEST_CI_BUDGET_MB
                ],
                [],
            ),
            expect_equal(
                "quality actions with no launched tool are light",
                _tier_resources([]),
                _tier_resources(["light"]),
            ),
        ],
    )
