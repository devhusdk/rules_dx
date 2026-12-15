"""Analysis tests that Linux Cabal builds hand the C toolchain's target flags to GHC and hsc2hs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_actions_test")

_TRIPLE = "x86_64-linux-musl"

def _extra_args(env, actions):
    writes = [a for a in actions if a.mnemonic == "FileWrite" and a.outputs.to_list()[0].basename.endswith("_cabal_wrapper_args.json")]
    asserts.equals(env, 1, len(writes))
    return json.decode(writes[0].content)["extra_args"] if writes else []

def _binary_impl(env, actions):
    args = _extra_args(env, actions)
    for flag in ["--ghc-option=-optc", "--ghc-option=-optl", "--hsc2hs-option=--cflag=", "--hsc2hs-option=--lflag="]:
        asserts.true(env, flag + _TRIPLE in args, "want %s%s in %s" % (flag, _TRIPLE, args))

def _library_impl(env, actions):
    args = _extra_args(env, actions)
    asserts.true(env, "--ghc-option=-optc" + _TRIPLE in args, "want the compile flags in %s" % args)
    asserts.false(env, "--ghc-option=-optl" + _TRIPLE in args, "want no executable link flags for the shared library in %s" % args)

_CONFIG = {
    "//command_line_option:extra_execution_platforms": [str(Label("//tools/platforms:linux_x86_64"))],
    "//command_line_option:platforms": [str(Label("//tools/platforms:linux_x86_64_musl"))],
}

_binary_test = platform_actions_test(_binary_impl, config_settings = _CONFIG, cross_tests = True)

_library_test = platform_actions_test(_library_impl, config_settings = _CONFIG, cross_tests = True)

def haskell_cabal_cc_flags_tests(name, binary, library):
    """Declares tests that a musl Cabal binary and library get the musl compile flags and only the binary gets the link flags."""
    _binary_test(name = name + "_binary", size = "small", target_compatible_with = cross_tests_compatible_with("linux_x86_64"), target_under_test = binary)
    _library_test(name = name + "_library", size = "small", target_compatible_with = cross_tests_compatible_with("linux_x86_64"), target_under_test = library)
