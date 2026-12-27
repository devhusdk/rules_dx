"""Test that the global package database of GHC does not keep the order a file system listed it in."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")

visibility("private")

_HASKELL_TOOLCHAIN = Label("@rules_haskell//haskell:toolchain")

def _package_order_impl(ctx):
    toolchain = ctx.toolchains[_HASKELL_TOOLCHAIN]
    out = ctx.actions.declare_file(ctx.label.name + ".ids")
    ctx.actions.run_shell(
        arguments = [toolchain.tools.ghc_pkg.path, out.path],
        command = "set -euo pipefail; \"$1\" dump --global | sed -n 's/^id: *//p' >\"$2\"; test -s \"$2\"; LC_ALL=C sort -c -r \"$2\"",
        inputs = depset(transitive = [depset(toolchain.bindir), depset(toolchain.libdir)]),
        tools = [toolchain.tools.ghc_pkg],
        outputs = [out],
        mnemonic = "DxHaskellPackageOrder",
        toolchain = _HASKELL_TOOLCHAIN,
        progress_message = "Reading the order of the GHC package database",
    )
    return [DefaultInfo(files = depset([out]))]

_package_order = rule(
    implementation = _package_order_impl,
    toolchains = [_HASKELL_TOOLCHAIN],
)

def haskell_package_order_test(name, size, target_compatible_with):
    """Fails when the global package database is not listed in the order it was registered in."""
    _package_order(name = name + "_ids", tags = ["manual"], target_compatible_with = target_compatible_with)
    build_test(name = name, size = size, targets = [":" + name + "_ids"], target_compatible_with = target_compatible_with)
