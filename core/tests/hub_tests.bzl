"""Unit tests for the hub BUILD text helpers."""

load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

visibility("private")

def hub_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "select lists each branch, then the default",
                render_select([(":linux", "@a//:tool"), (":macos", "@b//:tool")], default = ":unsupported"),
                'select({\n        ":linux": "@a//:tool",\n        ":macos": "@b//:tool",\n        "//conditions:default": ":unsupported",\n    })',
            ),
            expect_equal(
                "select values may be lists",
                render_select([(":arm64", [":vcruntime_arm64"])], default = [":vcruntime_x64"]),
                'select({\n        ":arm64": [":vcruntime_arm64"],\n        "//conditions:default": [":vcruntime_x64"],\n    })',
            ),
            expect_equal(
                "select without a default carries the no_match_error",
                render_select([(":linux", "@a//:tool")], no_match_error = 'no "tool" here'),
                'select({\n        ":linux": "@a//:tool",\n    }, no_match_error = "no \\"tool\\" here")',
            ),
            expect_equal(
                "config settings render in order, separated by a blank line",
                render_config_settings({
                    "linux_x86_64": ["@platforms//os:linux", "@platforms//cpu:x86_64"],
                    "macos_arm64": ["@platforms//os:macos", "@platforms//cpu:arm64"],
                }),
                "\n".join([
                    "config_setting(",
                    '    name = "linux_x86_64",',
                    "    constraint_values = [",
                    '        "@platforms//os:linux",',
                    '        "@platforms//cpu:x86_64",',
                    "    ],",
                    ")",
                    "",
                    "config_setting(",
                    '    name = "macos_arm64",',
                    "    constraint_values = [",
                    '        "@platforms//os:macos",',
                    '        "@platforms//cpu:arm64",',
                    "    ],",
                    ")",
                ]),
            ),
            expect_equal(
                "a config setting can be public",
                render_config_settings({"windows_arm64": ["@platforms//os:windows"]}, visibility = ["//visibility:public"]),
                'config_setting(\n    name = "windows_arm64",\n    constraint_values = [\n        "@platforms//os:windows",\n    ],\n    visibility = ["//visibility:public"],\n)',
            ),
            expect_equal("no settings render nothing", render_config_settings({}), ""),
        ],
    )
