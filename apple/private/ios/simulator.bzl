"""Simulator launchers that never run at build time, and the simulator runtime a test machine declares."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//apple/private/bundle:validate.bzl", "bundle_id_errors")
load("//apple/private/xcode:launcher.bzl", "APPLE_OPS_LAUNCHER_ATTRS", "apple_ops_launcher")
load("//apple/private/xcode:license.bzl", "XCODE_LICENSE_ATTR")
load("//apple/private/xcode:version.bzl", "xcode_transition")

visibility(["//apple", "//apple/private/toolchain", "//apple/tests"])

DECLARED_SIMULATOR_DEVICE = "iPhone 16"

def simulator_errors(simulator):
    """Returns one error string when the simulator is missing or spans lines."""
    if simulator == "":
        return ["apple_simulator: simulator names the target simulator by name or UDID"]
    if "\n" in simulator or "\r" in simulator:
        return ["apple_simulator: simulator must be one line"]
    return []

def _built_app(app):
    bundles = [
        file
        for file in app[DefaultInfo].files.to_list()
        if file.extension in ["ipa", "app"]
    ]
    if len(bundles) != 1:
        fail("apple_simulator: '{}' built {} .ipa or .app outputs, want exactly one".format(app.label, len(bundles)))
    return bundles[0]

def _simctl_impl(ctx):
    failures = simulator_errors(ctx.attr.simulator)
    if ctx.attr.check_bundle_id:
        failures.extend(bundle_id_errors("apple_simulator", ctx.attr.bundle_id))
    if len(failures) > 0:
        fail("; ".join(failures))
    args = ["simctl", ctx.attr.op]
    env = ["env_default=DX_SIMCTL_DEVICE\t" + ctx.attr.simulator]
    if ctx.attr.bundle_id:
        env.append("env=DX_SIMCTL_BUNDLE_ID\t" + ctx.attr.bundle_id)
    if ctx.attr.app:
        args.append(_built_app(ctx.attr.app))
    return apple_ops_launcher(ctx, args, env)

_simctl = rule(
    implementation = _simctl_impl,
    doc = "A launcher that runs one simctl operation on one simulator.",
    cfg = xcode_transition,
    attrs = {
        "app": attr.label(
            doc = "App target whose single built ipa or app output is installed.",
        ),
        "bundle_id": attr.string(
            doc = "Bundle identifier of the app on the simulator, validated when requested.",
            default = "",
        ),
        "check_bundle_id": attr.bool(
            doc = "Whether to validate bundle_id as a reverse DNS identifier.",
            default = False,
        ),
        "op": attr.string(
            doc = "The simctl operation: boot, install or launch.",
            mandatory = True,
            values = ["boot", "install", "launch"],
        ),
        "simulator": attr.string(
            doc = "Name or UDID of the simulator to target.",
            mandatory = True,
        ),
    } | APPLE_OPS_LAUNCHER_ATTRS,
    executable = True,
    fragments = ["apple"],
)

def apple_simulator_boot(name, simulator = "", visibility = None):
    """Declares an explicit launcher that boots one simulator and waits for it."""
    _simctl(
        name = name,
        op = "boot",
        simulator = simulator,
        tags = ["manual"],
        visibility = visibility,
    )

def apple_simulator_install(name, app, simulator = "", visibility = None):
    """Declares an explicit launcher that installs one built app on one simulator."""
    _simctl(
        name = name,
        app = app,
        op = "install",
        simulator = simulator,
        tags = ["manual"],
        visibility = visibility,
    )

def apple_simulator_launch(name, bundle_id, simulator = "", visibility = None):
    """Declares an explicit launcher that starts one installed app on one simulator."""
    _simctl(
        name = name,
        bundle_id = bundle_id,
        check_bundle_id = True,
        op = "launch",
        simulator = simulator,
        tags = ["manual"],
        visibility = visibility,
    )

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
