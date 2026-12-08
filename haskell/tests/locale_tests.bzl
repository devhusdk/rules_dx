"""Test that GHC compiles Unicode source with no host locale."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")

_HASKELL_TOOLCHAIN = Label("@rules_haskell//haskell:toolchain")

def _unicode_compile_impl(ctx):
    toolchain = ctx.toolchains[_HASKELL_TOOLCHAIN]
    out = ctx.actions.declare_directory(ctx.label.name + "_hi")
    ctx.actions.run(
        executable = toolchain.tools.ghc,
        arguments = ["-fno-code", "-fwrite-interface", "-hidir", out.path, "-outputdir", out.path, ctx.file.src.path],
        inputs = depset([ctx.file.src], transitive = [depset(toolchain.bindir), depset(toolchain.libdir)]),
        outputs = [out],
        env = {"LANG": toolchain.locale, "LOCPATH": "/dx-no-such-locale-dir"},
        mnemonic = "DxHaskellUnicode",
        toolchain = _HASKELL_TOOLCHAIN,
        progress_message = "Compiling Unicode source without a host locale",
    )
    return [DefaultInfo(files = depset([out]))]

_unicode_compile = rule(
    implementation = _unicode_compile_impl,
    attrs = {"src": attr.label(allow_single_file = [".hs"], mandatory = True)},
    toolchains = [_HASKELL_TOOLCHAIN],
)

def haskell_locale_test(name, src, size, target_compatible_with):
    """Builds src with the toolchain locale and a missing LOCPATH directory."""
    _unicode_compile(name = name + "_compile", src = src, tags = ["manual"], target_compatible_with = target_compatible_with)
    build_test(name = name, size = size, targets = [":" + name + "_compile"], target_compatible_with = target_compatible_with)
