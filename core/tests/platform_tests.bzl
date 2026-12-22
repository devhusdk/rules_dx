"""Analysis tests proving the shared platform probe."""

load("//core:platform.bzl", "host_build")
load("//core/exec:defs.bzl", "EXEC_CONSTRAINTS")
load("//core/modules:platforms.bzl", "OS_CONSTRAINTS", "PLATFORMS")
load("//core/private:platform_constraints.bzl", "PLATFORM_CONSTRAINTS", "cell_constraints", "spelled_key")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//tools/platforms:defs.bzl", "HOST_PLATFORM")
load(":platform_subject.bzl", "platform_subject", "platforms_subject")

def platform_probe_tests(name):
    platform_subject(
        name = name + "_arm64_subject",
        platform = "//tools/platforms:linux_arm64",
    )
    platform_subject(
        name = name + "_amd64_subject",
        platform = "//tools/platforms:linux_x86_64",
    )
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [":" + name + "_arm64_subject", ":" + name + "_amd64_subject"],
        expected_observations = """subject //core/tests:{n}_amd64_subject
field cpu=x86_64
field os=linux
aspect_field aspect_seen=True
aspect_field field_count=2
aspect_field has_subject=True
aspect_field subject_label=//core/tests:{n}_amd64_subject
aspect_field transitive_count=0
subject //core/tests:{n}_arm64_subject
field cpu=aarch64
field os=linux
aspect_field aspect_seen=True
aspect_field field_count=2
aspect_field has_subject=True
aspect_field subject_label=//core/tests:{n}_arm64_subject
aspect_field transitive_count=0""".format(n = name),
    )

def platforms_transition_tests(name):
    platforms_subject(
        name = name + "_split_subject",
        platforms = [str(Label("//tools/platforms:linux_arm64")), str(Label("//tools/platforms:linux_x86_64"))],
    )
    platforms_subject(
        name = name + "_one_subject",
        platforms = [str(Label("//tools/platforms:linux_arm64"))],
    )
    starlark_test(
        name = name,
        size = "small",
        mode = "analysis",
        subjects = [":" + name + "_split_subject", ":" + name + "_one_subject"],
        expected_observations = """subject //core/tests:{n}_one_subject
field configurations=linux_aarch64
aspect_field aspect_seen=True
aspect_field field_count=1
aspect_field has_subject=True
aspect_field subject_label=//core/tests:{n}_one_subject
aspect_field transitive_count=0
subject //core/tests:{n}_split_subject
field configurations=linux_aarch64,linux_x86_64
aspect_field aspect_seen=True
aspect_field field_count=1
aspect_field has_subject=True
aspect_field subject_label=//core/tests:{n}_split_subject
aspect_field transitive_count=0""".format(n = name),
    )

_PLATFORMS_ALIASES = ["@platforms//cpu:arm", "@platforms//cpu:arm64", "@platforms//os:macos"]

def platform_constraints_tests(name):
    """Checks the constraint tables against platforms/platforms.json and for @platforms aliases."""
    spelled = {key: spelled_key(key) for key in PLATFORMS}
    tables = {
        "EXEC_CONSTRAINTS": EXEC_CONSTRAINTS,
        "OS_CONSTRAINTS": OS_CONSTRAINTS,
        "PLATFORM_CONSTRAINTS": PLATFORM_CONSTRAINTS,
        "PLATFORMS": {key: platform["constraints"] for key, platform in PLATFORMS.items()},
    }
    starlark_test(
        name = name,
        size = "small",
        mode = "unit",
        checks = [
            expect_equal("same platforms", sorted(PLATFORM_CONSTRAINTS.keys()), sorted(spelled.values())),
        ] + [
            expect_equal(key + " constraints", cell_constraints(key), PLATFORMS[key]["constraints"])
            for key in sorted(PLATFORMS)
        ] + [
            expect_equal(key + " aarch64 spelling", PLATFORM_CONSTRAINTS[spelled[key]], PLATFORMS[key]["constraints"])
            for key in sorted(PLATFORMS)
        ] + [
            expect_equal(
                table + " names no @platforms alias",
                sorted([key for key, constraints in entries.items() for label in constraints if label in _PLATFORMS_ALIASES]),
                [],
            )
            for table, entries in sorted(tables.items())
        ],
    )

_BAZEL_HOST = Label("@bazel_tools//tools:host_platform")

_PLATFORMS_HOST = Label("@platforms//host")

_PRESET_HOST = Label("//tools/platforms:host_platform")

_WINDOWS_MSVC_HOST = Label("//tools/platforms:windows_msvc_host")

_LINUX_ARM64 = Label("//tools/platforms:linux_arm64")

_HOST_BUILD_CASES = [
    ("empty --platforms", [], _PRESET_HOST, True),
    ("the preset host_platform alias, resolved in --platforms", [HOST_PLATFORM], _PRESET_HOST, True),
    ("the bazel_tools host_platform, resolved in --platforms", [_PLATFORMS_HOST], _BAZEL_HOST, True),
    ("@platforms//host under the preset host_platform", [_PLATFORMS_HOST], _PRESET_HOST, False),
    ("windows_msvc_host as --host_platform", [_WINDOWS_MSVC_HOST], _WINDOWS_MSVC_HOST, True),
    ("windows_msvc_host under another --host_platform", [_WINDOWS_MSVC_HOST], _BAZEL_HOST, False),
    ("an explicit target platform", [_LINUX_ARM64], _PRESET_HOST, False),
    ("an explicit target platform under windows_msvc_host", [_LINUX_ARM64], _WINDOWS_MSVC_HOST, False),
    ("multiple platforms", [HOST_PLATFORM, _LINUX_ARM64], _PRESET_HOST, False),
]

def host_build_tests(name):
    """Checks host_build for every form of --platforms and --host_platform Bazel passes a transition."""
    starlark_test(
        name = name,
        size = "small",
        mode = "unit",
        checks = [
            expect_equal(case, host_build({"//command_line_option:host_platform": host, "//command_line_option:platforms": platforms}), expected)
            for case, platforms, host, expected in _HOST_BUILD_CASES
        ],
    )
