"""Analysis tests that Cabal builds on Linux, and on macOS with the LLVM toolchain, hand the C toolchain's flags to GHC, hsc2hs and Cabal's own C checks."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_actions_test", "platform_target_test")

visibility("private")

_CC_WRAPPER = "@rules_haskell//haskell:cc_wrapper"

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
    for flag in ["--ghc-option=-opta", "--ghc-option=-optc", "--ghc-option=-optl", "--ghc-option=-optlm--target=", "--hsc2hs-option=--cflag=", "--hsc2hs-option=--lflag="]:
        asserts.true(env, flag + _TRIPLE in args, "want %s%s in %s" % (flag, _TRIPLE, args))

def _library_impl(env, actions):
    args = _extra_args(env, actions)
    for flag in ["--ghc-option=-opta", "--ghc-option=-optc", "--ghc-option=-optl"]:
        asserts.true(env, flag + _TRIPLE in args, "want %s%s in %s" % (flag, _TRIPLE, args))
    resource_dirs = ["--gcc-option=" + arg.removeprefix("--ghc-option=-optc") for arg in args if arg.startswith("--ghc-option=-optc-resource-dir=")]
    asserts.equals(env, 1, len(resource_dirs))
    asserts.equals(env, resource_dirs, [arg for arg in args if arg.startswith("--gcc-option=")])
    for flag in ["-no-pie", "-pie", "-static", "-static-pie"]:
        asserts.false(env, "--ghc-option=-optl" + flag in args, "want no %s for the shared library in %s" % (flag, args))

def _suffixes(args, prefix):
    return [arg.removeprefix(prefix) for arg in args if arg.startswith(prefix)]

def _macos_llvm_impl(env, actions):
    args = _extra_args(env, actions)
    compile_flags = _suffixes(args, "--ghc-option=-optc")
    asserts.true(env, "-isysroot" in compile_flags, "want the SDK in %s" % compile_flags)
    asserts.equals(env, compile_flags + ["-fuse-ld=lld"], _suffixes(args, "--gcc-option="))
    link_flags = _suffixes(args, "--hsc2hs-option=--lflag=")
    asserts.true(env, "-isysroot" in link_flags, "want the SDK in %s" % link_flags)
    merge_flags = _suffixes(args, "--ghc-option=-optlm")
    for flag in ["--target=", "-mmacosx-version-min="]:
        asserts.equals(env, 1, len(_suffixes(merge_flags, flag)))
    cc_args = _wrapper_args(env, actions)["toolchain_info"]["ghc_cc_args"]
    asserts.equals(env, "$CC", cc_args[cc_args.index("-pgmlm") + 1])
    cabal = [a for a in actions if a.mnemonic == "HaskellCabalLibrary"][0]
    asserts.equals(env, "14.0", cabal.env.get("MACOSX_DEPLOYMENT_TARGET"))

def _llvm_backend_impl(env, actions):
    args = _extra_args(env, actions)
    asserts.true(env, "--ghc-option=-fllvm" in args, "want the LLVM backend in %s" % args)
    cabal = [a for a in actions if a.mnemonic == "HaskellCabalLibrary"][0]
    inputs = [f.path for f in cabal.inputs.to_list()]
    for flag, tool in {"-pgmlc=": "llc", "-pgmlo=": "opt"}.items():
        paths = _suffixes(args, "--ghc-option=" + flag)
        asserts.equals(env, [tool], [path.split("/")[-1] for path in paths])
        asserts.true(env, paths[0] in inputs, "want %s in the inputs" % paths[0])
    asserts.equals(env, [_wrapper_args(env, actions)["toolchain_info"]["cc"]], _suffixes(args, "--ghc-option=-pgmlas="))
    asserts.equals(env, _suffixes(args, "--hsc2hs-option=--cflag="), _suffixes(args, "--ghc-option=-optlas"))

def _has_zig(target):
    return "zig" in [f.basename for f in target[DefaultInfo].default_runfiles.files.to_list()]

def _merges_with_zig_impl(env, target):
    asserts.true(env, _has_zig(target), "want Zig in the runfiles of the C compiler wrapper")

def _merges_without_zig_impl(env, target):
    asserts.false(env, _has_zig(target), "want no Zig in the runfiles of the C compiler wrapper")

_MACOS_LLVM = {
    "//command_line_option:host_platform": str(Label("//tools/platforms:macos_arm64")),
    "//command_line_option:macos_minimum_os": "14.0",
    "//command_line_option:platforms": [str(Label("//tools/platforms:macos_arm64"))],
    str(Label("//cc/private/toolchain:macos_llvm")): True,
}

_llvm_backend_test = platform_actions_test(
    _llvm_backend_impl,
    config_settings = {
        "//command_line_option:host_platform": str(Label("//tools/platforms:macos_arm64")),
        "//command_line_option:platforms": [str(Label("//tools/platforms:linux_arm64"))],
    },
    cross_tests = True,
)

_macos_llvm_test = platform_actions_test(_macos_llvm_impl, config_settings = _MACOS_LLVM, cross_tests = True)

_merges_with_zig_test = platform_target_test(_merges_with_zig_impl, config_settings = _MACOS_LLVM, cross_tests = True)

_merges_without_zig_test = platform_target_test(_merges_without_zig_impl)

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
    """Declares tests that a musl Cabal binary and library get the musl compile and link flags and only the binary gets the flags of an executable, that a macOS library built with LLVM gets the SDK everywhere and Zig as its object merger, and that a Linux arm64 library built on macOS compiles through llc and opt."""
    _binary_test(name = name + "_binary", size = "small", target_compatible_with = cross_tests_compatible_with("linux_x86_64"), target_under_test = binary)
    _library_test(name = name + "_library", size = "small", target_compatible_with = cross_tests_compatible_with("linux_x86_64"), target_under_test = library)
    _macos_llvm_test(name = name + "_macos_llvm", size = "small", target_compatible_with = cross_tests_compatible_with("macos_arm64"), target_under_test = library)
    _llvm_backend_test(name = name + "_llvm_backend", size = "small", target_compatible_with = cross_tests_compatible_with("macos_arm64"), target_under_test = library)
    _merges_with_zig_test(name = name + "_macos_llvm_zig", size = "small", target_compatible_with = cross_tests_compatible_with("macos_arm64"), target_under_test = _CC_WRAPPER)
    _merges_without_zig_test(name = name + "_no_zig", size = "small", target_under_test = _CC_WRAPPER)
