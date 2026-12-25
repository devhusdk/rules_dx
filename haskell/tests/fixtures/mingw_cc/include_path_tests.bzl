"""Analysis test that the GHC MinGW toolchain treats headers of external repositories as system headers."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_actions_test")

visibility("private")

_EXTERNAL = "+cc_parse_headers_external"

def _check(env, actions):
    compiles = [action for action in actions if action.mnemonic == "CppCompile"]
    asserts.true(env, len(compiles) > 0, "no compile action")
    for action in compiles:
        asserts.true(env, action.argv[0].endswith("mingw/bin/clang"), "compiler is not the MinGW one: " + action.argv[0])
        flags = {
            flag: True
            for flag, value in zip(action.argv, action.argv[1:])
            if value.endswith(_EXTERNAL)
        }
        asserts.equals(env, ["-isystem"], flags.keys(), "flags before the external include directories")

external_include_paths_test = platform_actions_test(
    _check,
    config_settings = {
        "//command_line_option:extra_toolchains": [str(Label("//haskell/tests/fixtures/mingw_cc:registered_toolchain"))],
        "//command_line_option:features": ["external_include_paths"],
    },
)
