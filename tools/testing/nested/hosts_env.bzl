"""Hands the host platforms and their constraints to the nested harness as a rustc env file."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")
load("//tools/platforms:defs.bzl", "WINDOWS_MSVC_HOST_CONSTRAINTS")

def _entry(name, constraints):
    return "{}={}".format(name, ",".join([str(Label(c)) for c in constraints]))

def _hosts_rustc_env_impl(ctx):
    entries = []
    for name in HOST_PLATFORMS:
        constraints = PLATFORMS[name]["constraints"]
        entries.append(_entry(name, constraints))
        if PLATFORMS[name]["os"] == "windows":
            entries.append(_entry(name + "_msvc", constraints + WINDOWS_MSVC_HOST_CONSTRAINTS))
    out = ctx.actions.declare_file(ctx.label.name + ".env")
    ctx.actions.write(out, "DX_NESTED_HOST_PLATFORMS={}\n".format(";".join(entries)))
    return [DefaultInfo(files = depset([out]))]

hosts_rustc_env = rule(
    implementation = _hosts_rustc_env_impl,
    doc = "Writes DX_NESTED_HOST_PLATFORMS, `name=constraint,...;...` for every host platform and its MSVC-ABI Windows variant.",
)
