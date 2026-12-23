"""Analysis tests that Linux Cabal builds hand the C toolchain's flags to GHC, hsc2hs and Cabal's own C checks."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_actions_test")

visibility("private")

_TRIPLE = "x86_64-linux-musl"

def _wrapper_args(env, actions):
    writes = [a for a in actions if a.mnemonic == "FileWrite" and a.outputs.to_list()[0].basename.endswith("_cabal_wrapper_args.json")]
    asserts.equals(env, 1, len(writes))
    return json.decode(writes[0].content)

def _extra_args(env, actions):
    return _wrapper_args(env, actions)["extra_args"]

def _setup_cc_impl(env, actions):
    cabal = [a for a in actions if a.mnemonic == "HaskellCabalLibrary"][0]
    asserts.equals(env, cabal.env["CC_WRAPPER_CC_PATH"], _wrapper_args(env, actions)["toolchain_info"]["setup_cc"])

def _setup_deps_cc_impl(env, actions):
    toolchain_info = _wrapper_args(env, actions)["toolchain_info"]
    asserts.equals(env, toolchain_info["cc"], toolchain_info["setup_cc"])

def _binary_impl(env, actions):
    args = _extra_args(env, actions)
    for flag in ["--ghc-option=-optc", "--ghc-option=-optl", "--ghc-option=-optlm--target=", "--hsc2hs-option=--cflag=", "--hsc2hs-option=--lflag="]:
        asserts.true(env, flag + _TRIPLE in args, "want %s%s in %s" % (flag, _TRIPLE, args))

def _library_impl(env, actions):
    args = _extra_args(env, actions)
    asserts.true(env, "--ghc-option=-optc" + _TRIPLE in args, "want the compile flags in %s" % args)
    resource_dirs = ["--gcc-option=" + arg.removeprefix("--ghc-option=-optc") for arg in args if arg.startswith("--ghc-option=-optc-resource-dir=")]
    asserts.equals(env, 1, len(resource_dirs))
    asserts.equals(env, resource_dirs, [arg for arg in args if arg.startswith("--gcc-option=")])
    asserts.false(env, "--ghc-option=-optl" + _TRIPLE in args, "want no executable link flags for the shared library in %s" % args)

_CONFIG = {
    "//command_line_option:platforms": [str(Label("//tools/platforms:linux_x86_64_musl"))],
}

_binary_test = platform_actions_test(_binary_impl, config_settings = _CONFIG, cross_tests = True)

_library_test = platform_actions_test(_library_impl, config_settings = _CONFIG, cross_tests = True)

_setup_cc_test = platform_actions_test(_setup_cc_impl)

_setup_deps_cc_test = platform_actions_test(_setup_deps_cc_impl)

def haskell_cabal_setup_cc_tests(name, library, setup_deps_library, **kwargs):
    """Declares tests that Setup.hs runs with the C compiler itself, and with the compiler wrapper when it has dependencies."""
    _setup_cc_test(name = name + "_plain", size = "small", target_under_test = library, **kwargs)
    _setup_deps_cc_test(name = name + "_setup_deps", size = "small", target_under_test = setup_deps_library, **kwargs)

def haskell_cabal_cc_flags_tests(name, binary, library):
    """Declares tests that a musl Cabal binary and library get the musl compile flags and only the binary gets the link flags."""
    _binary_test(name = name + "_binary", size = "small", target_compatible_with = cross_tests_compatible_with("linux_x86_64"), target_under_test = binary)
    _library_test(name = name + "_library", size = "small", target_compatible_with = cross_tests_compatible_with("linux_x86_64"), target_under_test = library)
