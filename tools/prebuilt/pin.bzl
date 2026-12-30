"""The tests that a prebuilt recipe still builds what cli/prebuilt/prebuilt.json pins."""

load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_key.bzl", "exe_name", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path")

visibility("private")

def pinned_file(prebuilt, name, platform):
    """Returns struct(fingerprint, key, sha256) of the file prebuilt, the decoded prebuilt.json, pins for the tool or archive name on platform, each "" when it is not pinned; key is the inputs_sha256 of an archive and "" for a tool."""
    entry = prebuilt.get(name, {})
    return struct(
        fingerprint = entry.get("fingerprint", {}).get(platform, ""),
        key = entry.get("inputs_sha256", ""),
        sha256 = entry.get("sha256", {}).get(platform, ""),
    )

def _check_test(ctx, files, env):
    executable = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = executable, target_file = ctx.executable._check, is_executable = True)
    return [
        DefaultInfo(
            executable = executable,
            runfiles = ctx.runfiles(files = files).merge(ctx.attr._check[0][DefaultInfo].default_runfiles),
        ),
        RunEnvironmentInfo(env | {
            "DX_PIN_BUILT_KEY": ctx.attr.key,
            "DX_PIN_KEY": ctx.attr.pinned_key,
            "DX_PIN_NAME": ctx.attr.pin_name,
            "DX_PIN_PLATFORM": ctx.attr.platform,
            "DX_PIN_RECIPE": str(ctx.attr.recipe.label).removeprefix("@@"),
            "DX_PIN_SHA256": ctx.attr.pinned_sha256,
            "DX_PIN_UNPUBLISHED_ISSUE": str(ctx.attr.unpublished_issue),
        }),
    ]

def _pin_impl(ctx):
    return _check_test(ctx, [ctx.file.fingerprint], {
        "DX_PIN_FINGERPRINT": ctx.attr.pinned_fingerprint,
        "DX_PIN_FINGERPRINT_FILE": rlocation_path(ctx, ctx.file.fingerprint),
    })

def _bytes_impl(ctx):
    shipped = [f for f in ctx.files.recipe if f.basename == ctx.attr.asset]
    if len(shipped) != 1:
        fail("{} must build one file named {}, not {}".format(ctx.attr.recipe.label, ctx.attr.asset, shipped))
    return _check_test(ctx, ctx.files.recipe, {"DX_PIN_FILE": rlocation_path(ctx, shipped[0])})

_ATTRS = {
    "key": attr.string(doc = "Key of the inputs an archive is built from now."),
    "pin_name": attr.string(mandatory = True, doc = "Tool or archive the pin is for."),
    "pinned_key": attr.string(doc = "The inputs_sha256 the pin of an archive names."),
    "pinned_sha256": attr.string(mandatory = True, doc = "The sha256 the pin names, or \"\" without a pin, which fails the test."),
    "platform": attr.string(mandatory = True, doc = "Platform key the pin is for."),
    "recipe": attr.label(mandatory = True, doc = "Recipe that builds the shipped file and its sidecars."),
    "unpublished_issue": attr.int(doc = "The issue prebuilt.json names for a file not published yet, or 0. A test without a pin passes with one."),
    "_check": attr.label(
        default = ":pin_check",
        executable = True,
        cfg = no_coverage_transition,
        doc = "Compares what the recipe builds, or its fingerprint, with the pin.",
    ),
    "_windows_os": windows_os_attr(),
}

prebuilt_pin_test = rule(
    implementation = _pin_impl,
    doc = "Fails when the fingerprint of the recipe's build is not the pinned one, or nothing is pinned. Builds none of the recipe.",
    test = True,
    attrs = _ATTRS | {
        "fingerprint": attr.label(mandatory = True, allow_single_file = True, doc = "Fingerprint of the build inputs of the shipped file."),
        "pinned_fingerprint": attr.string(mandatory = True, doc = "The fingerprint the pin names, or \"\" without one, which fails the test."),
    },
)

prebuilt_bytes_test = rule(
    implementation = _bytes_impl,
    doc = "Fails when the file recipe builds, in the configuration that ships it, is not the pinned one, or nothing is pinned.",
    test = True,
    attrs = _ATTRS | {
        "asset": attr.string(mandatory = True, doc = "Name of the recipe's shipped file."),
    },
)
