"""The test that a prebuilt recipe builds the file cli/prebuilt/prebuilt.json pins."""

load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_key.bzl", "exe_name", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path")

visibility("private")

def pinned_file(prebuilt, name, platform):
    """Returns struct(key, sha256) of the file prebuilt, the decoded prebuilt.json, pins for the tool or archive name on platform, or None; key is "" for a tool."""
    entry = prebuilt.get(name, {})
    sha256 = entry.get("sha256", {}).get(platform)
    return struct(key = entry.get("key", ""), sha256 = sha256) if sha256 else None

def _impl(ctx):
    shipped = [f for f in ctx.files.recipe if f.basename == ctx.attr.asset]
    if len(shipped) != 1:
        fail("{} must build one file named {}, not {}".format(ctx.attr.recipe.label, ctx.attr.asset, shipped))
    executable = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = executable, target_file = ctx.executable._check, is_executable = True)
    return [
        DefaultInfo(
            executable = executable,
            runfiles = ctx.runfiles(files = ctx.files.recipe).merge(ctx.attr._check[0][DefaultInfo].default_runfiles),
        ),
        RunEnvironmentInfo({
            "DX_PIN_BUILT_KEY": ctx.attr.key,
            "DX_PIN_FILE": rlocation_path(ctx, shipped[0]),
            "DX_PIN_KEY": ctx.attr.pinned_key,
            "DX_PIN_SHA256": ctx.attr.pinned_sha256,
        }),
    ]

prebuilt_pin_test = rule(
    implementation = _impl,
    doc = "Fails when the file recipe builds, in the configuration that ships it, is not the pinned one.",
    test = True,
    attrs = {
        "asset": attr.string(mandatory = True, doc = "Name of the recipe's shipped file."),
        "key": attr.string(doc = "Key of the inputs an archive is built from now."),
        "pinned_key": attr.string(doc = "Key the pin of an archive names."),
        "pinned_sha256": attr.string(mandatory = True, doc = "The sha256 the pin names."),
        "recipe": attr.label(mandatory = True, doc = "Recipe that builds the shipped file and its sidecars."),
        "_check": attr.label(
            default = ":pin_check",
            executable = True,
            cfg = no_coverage_transition,
            doc = "Compares the shipped file with the pin.",
        ),
        "_windows_os": windows_os_attr(),
    },
)
