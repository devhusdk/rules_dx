"""The check that an iOS program is built for its platform and its oldest OS version."""

load("//apple/private/bundle:defs.bzl", "resolved_xcode", "run_cell_check")
load("//core/exec:binary_check.bzl", "BINARY_CHECK_TOOLCHAIN_TYPE")
load(":cell.bzl", "CELL_ATTRS", "MACH_O_PLATFORMS", "ios_platform", "target_cell")
load(":validate.bzl", "ios_sdk_for")

visibility("private")

def _ios_binary_check_impl(ctx):
    cell = target_cell(ctx)
    environment = cell.split("/")[0]
    xcode_config, xcode = resolved_xcode(ctx, "ios_binary", "program")
    dx = ctx.attr._dx[DefaultInfo].files_to_run

    def _check(actions, report, binary):
        run_cell_check(
            actions,
            dx,
            report,
            "ios_binary",
            cell,
            ios_sdk_for(environment),
            MACH_O_PLATFORMS[environment],
            ios_platform(environment),
            apple_common.platform_type.ios,
            "AppleIosBinaryCheck",
            xcode_config,
            xcode,
            [binary],
            toolchain = BINARY_CHECK_TOOLCHAIN_TYPE,
        )

    return [platform_common.ToolchainInfo(check = _check)]

ios_binary_check = rule(
    implementation = _ios_binary_check_impl,
    doc = "Provides the check of the programs that a wrapper links for iOS.",
    attrs = {name: value for name, value in CELL_ATTRS.items() if name != "_xcode_license"},
    fragments = ["apple"],
)
