"""Exposes the interface files of Haskell targets to a test."""

load("@rules_haskell//haskell:providers.bzl", "HaskellInfo")

visibility(["//haskell/tests/fixtures/runtime"])

def _haskell_interfaces_impl(ctx):
    files = depset(transitive = [target[HaskellInfo].interface_dirs for target in ctx.attr.targets])
    return [DefaultInfo(files = files, runfiles = ctx.runfiles(transitive_files = files))]

haskell_interfaces = rule(
    implementation = _haskell_interfaces_impl,
    doc = "Provides the interface files of the targets and of their dependencies.",
    attrs = {"targets": attr.label_list(mandatory = True, providers = [HaskellInfo])},
)
