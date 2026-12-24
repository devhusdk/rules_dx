"""Provides the Go standard library archives that a cgo target links."""

load("@rules_go//go:def.bzl", "go_context")

visibility("private")

def _impl(ctx):
    stdlib = go_context(ctx).stdlib
    return [
        DefaultInfo(files = stdlib.libs, runfiles = ctx.runfiles(transitive_files = stdlib.libs)),
        OutputGroupInfo(
            cache = stdlib.cache_dir,
            package_list = depset([stdlib._list_json]),
        ),
    ]

go_stdlib_archives = rule(
    implementation = _impl,
    attrs = {"_go_context_data": attr.label(default = "@rules_go//:go_context_data")},
    doc = "Returns the directory of standard library archives of the target configuration, and its package list and cache as output groups.",
    toolchains = ["@rules_go//go:toolchain"],
)
