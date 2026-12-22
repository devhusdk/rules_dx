"""Provides the Go standard library archives that a cgo target links."""

load("@rules_go//go:def.bzl", "go_context")

visibility("private")

def _impl(ctx):
    libs = go_context(ctx).stdlib.libs
    return DefaultInfo(files = libs, runfiles = ctx.runfiles(transitive_files = libs))

go_stdlib_archives = rule(
    implementation = _impl,
    attrs = {"_go_context_data": attr.label(default = "@rules_go//:go_context_data")},
    doc = "Returns the directory of standard library archives of the target configuration.",
    toolchains = ["@rules_go//go:toolchain"],
)
