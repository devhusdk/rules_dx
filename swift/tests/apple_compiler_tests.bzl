"""Analysis tests of the Swift compiler that macOS and iOS builds run."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_actions_test", "platform_target_test")

visibility(["//swift/tests/..."])

_USR = Label("@dx_swift_macos_aarch64//:files").repo_root + "/usr/"

def _xcode_swift(action):
    """Returns the arguments that name the Swift toolchain of Xcode, other than its macros."""
    return [arg for arg in action.argv if "XcodeDefault.xctoolchain" in arg and not arg.endswith("/swift-plugin-server")]

def _apple_compiler_check(env, actions):
    compiles = [action for action in actions if action.mnemonic == "SwiftCompile"]
    asserts.true(env, compiles, "no SwiftCompile action")
    for action in compiles:
        asserts.equals(env, _USR + "bin/swiftc", action.argv[1], "the compiler SwiftCompile runs")
        asserts.true(env, _USR + "bin/swiftc" in [file.path for file in action.inputs.to_list()], "SwiftCompile does not take the compiler as an input")
        asserts.equals(env, _USR + "lib/swift", action.argv[action.argv.index("-resource-dir") + 1] if "-resource-dir" in action.argv else None, "the resource directory of SwiftCompile")
        asserts.equals(env, [], _xcode_swift(action), "arguments of SwiftCompile that name the Swift of Xcode")

def _macos_test_check(env, actions):
    _apple_compiler_check(env, actions)
    testing = _USR + "lib/swift/macosx/testing"
    for action in actions:
        if action.mnemonic == "SwiftCompile":
            asserts.true(env, "-I" + testing in action.argv, "SwiftCompile does not find the pinned Swift Testing")
    links = [action for action in actions if action.mnemonic == "CppLink"]
    asserts.true(env, links, "no CppLink action")
    for action in links:
        asserts.equals(env, [], [flag for flag in ["-L" + testing, "-L" + _USR + "lib/swift/macosx", "-Wl,-rpath,@loader_path/../Frameworks"] if flag not in action.argv], "flags the link lacks")
        asserts.equals(env, [], _xcode_swift(action), "arguments of CppLink that name the Swift of Xcode")

def _macos_tools_check(env, target):
    runfiles = [file.path for file in target[DefaultInfo].files.to_list() + target[DefaultInfo].default_runfiles.files.to_list()]
    asserts.equals(env, [], [tool for tool in ["llvm-cov", "swift"] if _USR + "bin/" + tool not in runfiles], "pinned tools the macOS launchers lack")

def _apple_test(check, platform, exec_platform = "macos_arm64", make = platform_actions_test):
    return make(
        check,
        config_settings = {
            "//command_line_option:extra_execution_platforms": [str(Label("//tools/platforms:" + exec_platform))],
            "//command_line_option:platforms": [str(platform)],
            "//command_line_option:xcode_version_config": str(Label("//apple/private/provisioning:managed_xcodes")),
        },
        cross_tests = True,
    )

_macos_test = _apple_test(_macos_test_check, Label("//tools/platforms:macos_arm64"))

_ios_test = _apple_test(_apple_compiler_check, Label("@apple_support//platforms:ios_arm64"))

_ios_intel_test = _apple_test(_apple_compiler_check, Label("@apple_support//platforms:ios_arm64"), exec_platform = "macos_x86_64")

_macos_tools_test = _apple_test(_macos_tools_check, Label("//tools/platforms:macos_arm64"), make = platform_target_test)

_macos_intel_tools_test = _apple_test(_macos_tools_check, Label("//tools/platforms:macos_x86_64"), exec_platform = "macos_x86_64", make = platform_target_test)

def swift_apple_compiler_tests(name, library, test):
    """Asserts the iOS build of a swift_library, the macOS build of a swift_test and the macOS launchers run the pinned tools, the iOS build and the launchers also on an Intel Mac, on macOS or under --//config:cross_tests."""
    compatible_with = cross_tests_compatible_with(host = "macos_arm64")
    intel_compatible_with = cross_tests_compatible_with(host = "macos_x86_64")
    _ios_test(
        name = name + "_ios",
        size = "small",
        target_compatible_with = compatible_with,
        target_under_test = library,
    )
    _ios_intel_test(
        name = name + "_ios_intel",
        size = "small",
        target_compatible_with = intel_compatible_with,
        target_under_test = library,
    )
    _macos_test(
        name = name + "_macos",
        size = "small",
        target_compatible_with = compatible_with,
        target_under_test = test,
    )
    native.filegroup(
        name = name + "_tools",
        testonly = True,
        srcs = [
            "//swift/private/tools:llvm_cov",
            "//swift/private/tools:swift",
        ],
        tags = ["manual"],
    )
    _macos_tools_test(
        name = name + "_macos_tools",
        size = "small",
        target_compatible_with = compatible_with,
        target_under_test = name + "_tools",
    )
    _macos_intel_tools_test(
        name = name + "_macos_intel_tools",
        size = "small",
        target_compatible_with = intel_compatible_with,
        target_under_test = name + "_tools",
    )
    native.test_suite(name = name, tests = [name + suffix for suffix in ["_ios", "_ios_intel", "_macos", "_macos_tools", "_macos_intel_tools"]])
