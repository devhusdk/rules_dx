"""The registered Go SDK's standard library package list, embedded by the Go Gazelle extension."""

visibility("private")

def _go_stdlib_packages_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.symlink(output = out, target_file = ctx.toolchains["@rules_go//go:toolchain"].sdk.package_list)
    return [DefaultInfo(files = depset([out]))]

go_stdlib_packages = rule(
    implementation = _go_stdlib_packages_impl,
    doc = "Links the Go SDK's package list, the import paths rules_go compiles as standard library, into this package as <name>.txt.",
    toolchains = ["@rules_go//go:toolchain"],
)
