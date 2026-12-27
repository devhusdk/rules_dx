"""The simulator runtime a test machine declares, and the simulator an app test runs on."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//apple/private/xcode:license.bzl", "XCODE_LICENSE_ATTR")
load("//apple/private/xcode:version.bzl", "xcode_transition")

visibility(["//apple", "//apple/private/toolchain", "//apple/tests"])

DECLARED_SIMULATOR_DEVICE = "iPhone 16"

_RUNTIME_ATTR = attr.label(
    default = Label("//apple:simulator_runtime"),
    doc = "The iOS simulator runtime flag.",
)

def _simulator_declared_flag_impl(ctx):
    declared = ctx.attr._runtime[BuildSettingInfo].value != ""
    return [config_common.FeatureFlagInfo(value = "true" if declared else "false")]

simulator_declared_flag = rule(
    implementation = _simulator_declared_flag_impl,
    doc = "Reports whether an iOS simulator runtime is declared. A config_setting alone cannot match every non-empty version.",
    attrs = {"_runtime": _RUNTIME_ATTR},
)

def _declared_simulator_impl(ctx):
    runtime = ctx.attr._runtime[BuildSettingInfo].value
    xcode = ctx.attr._xcode_config[apple_common.XcodeVersionConfig].xcode_version()
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, "runtime={}\nxcode={}\n".format(runtime, str(xcode) if xcode else ""))
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles(files = [out]))]

declared_simulator = rule(
    implementation = _declared_simulator_impl,
    doc = "Writes the declared iOS simulator runtime and the resolved Xcode version to a file.",
    cfg = xcode_transition,
    attrs = {
        "_runtime": _RUNTIME_ATTR,
        "_xcode_config": attr.label(
            default = configuration_field(
                name = "xcode_config_label",
                fragment = "apple",
            ),
        ),
        "_xcode_license": XCODE_LICENSE_ATTR,
    },
    fragments = ["apple"],
)

def test_simulator(name, device_type, os_version):
    """Declares the config_setting name and returns the hooks that give an app test its simulator. `claim` is the create hook when that is the simulator the machine declares, else None."""
    own = struct(
        claim = None,
        clean_up = Label("//apple/private/tools/ops:delete_test_simulator"),
        create = Label("//apple/private/tools/ops:create_test_simulator"),
    )
    if device_type != DECLARED_SIMULATOR_DEVICE or not os_version:
        return own

    # Why: a second booted simulator beside the declared one starves both, and its boot counts as test time.
    native.config_setting(
        name = name,
        flag_values = {Label("//apple:simulator_runtime"): os_version},
        visibility = ["//visibility:private"],
    )

    claim = Label("//apple/private/tools/ops:claim_test_simulator")

    def on_declared(value, default):
        return select({":" + name: value, "//conditions:default": default})

    return struct(
        claim = on_declared(claim, own.claim),
        clean_up = on_declared(Label("//apple/private/tools/ops:release_test_simulator"), own.clean_up),
        create = on_declared(claim, own.create),
    )
