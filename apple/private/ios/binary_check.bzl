"""The check that an iOS program is built for its platform and its oldest OS version."""

load("//apple/private/bundle:defs.bzl", "XCODE_CHECK_ATTRS", "resolved_xcode", "run_cell_check")
load("//core/exec:binary_check.bzl", "BINARY_CHECK_TOOLCHAIN_TYPE")
load(":cell.bzl", "ios_platform")
load(":validate.bzl", "IOS_PLATFORMS", "ios_platform_errors")

visibility("private")

def _ios_binary_check_impl(ctx):
    name = ctx.attr.platform
    errors = ios_platform_errors("ios_binary", [name])
    if errors:
        fail("; ".join(errors))
    platform = IOS_PLATFORMS[name]
    xcode_config, xcode = resolved_xcode(ctx, "ios_binary", "program")
    dx = ctx.attr._dx[DefaultInfo].files_to_run

    def _check(actions, report, binary):
        run_cell_check(
            actions,
            dx,
            report,
            "ios_binary",
            name,
            platform.sdk,
            platform.mach_o_platform,
            platform.arch,
            ios_platform(platform),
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
    attrs = {name: value for name, value in XCODE_CHECK_ATTRS.items() if name != "_xcode_license"} | {
        "platform": attr.string(
            doc = "The iOS platform this build targets.",
            mandatory = True,
        ),
    },
    fragments = ["apple"],
)
