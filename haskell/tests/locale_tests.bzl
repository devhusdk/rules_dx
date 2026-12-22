"""Test that GHC compiles Unicode source with no host locale."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//haskell/private/toolchain:transition.bzl", "GHC_MINGW_ATTRS", "ghc_mingw_on_windows", "ghc_mingw_transition")

visibility("private")

_HASKELL_TOOLCHAIN = Label("@rules_haskell//haskell:toolchain")

def _unicode_compile_impl(ctx):
    toolchain = ctx.toolchains[_HASKELL_TOOLCHAIN]
    out = ctx.actions.declare_directory(ctx.label.name + "_hi")
    cc_files = ctx.attr._cc_toolchain[0][cc_common.CcToolchainInfo].all_files
    ctx.actions.run(
        executable = toolchain.tools.ghc,
        arguments = ["-fno-code", "-fwrite-interface", "-hidir", out.path, "-outputdir", out.path, ctx.file.src.path],
        inputs = depset([ctx.file.src], transitive = [depset(toolchain.bindir), depset(toolchain.libdir), cc_files]),
        outputs = [out],
        env = {"LANG": toolchain.locale, "LOCPATH": "/dx-no-such-locale-dir"},
        mnemonic = "DxHaskellUnicode",
        toolchain = _HASKELL_TOOLCHAIN,
        progress_message = "Compiling Unicode source without a host locale",
    )
    return [DefaultInfo(files = depset([out]))]

_unicode_compile = rule(
    implementation = _unicode_compile_impl,
    attrs = GHC_MINGW_ATTRS | {
        "src": attr.label(allow_single_file = [".hs"], mandatory = True),
        "_cc_toolchain": attr.label(default = Label("@rules_cc//cc:current_cc_toolchain"), cfg = ghc_mingw_transition),
    },
    toolchains = [_HASKELL_TOOLCHAIN],
)

def haskell_locale_test(name, src, size, target_compatible_with):
    """Builds src with the toolchain locale and a missing LOCPATH directory."""
    _unicode_compile(name = name + "_compile", src = src, ghc_mingw = ghc_mingw_on_windows(), tags = ["manual"], target_compatible_with = target_compatible_with)
    build_test(name = name, size = size, targets = [":" + name + "_compile"], target_compatible_with = target_compatible_with)
