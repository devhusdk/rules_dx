"""The relocatable OTP tree, its toolchain and the helpers that read it."""

load("//erlang/private:providers.bzl", "OtpInfo")

visibility("public")

_EXEC_TOOLCHAIN_TYPE = Label("//erlang:exec_toolchain_type")

def _dx_otp_impl(ctx):
    tree = depset(ctx.files.srcs + [ctx.file.root])
    return [
        DefaultInfo(files = tree),
        OtpInfo(
            version = ctx.attr.version,
            version_file = ctx.file.root,
            tree = tree,
        ),
    ]

dx_otp = rule(
    implementation = _dx_otp_impl,
    doc = "Exposes one in-tree OTP installation as OtpInfo.",
    attrs = {
        "root": attr.label(allow_single_file = True, mandatory = True, doc = "Version file at the OTP root."),
        "srcs": attr.label_list(allow_files = True, mandatory = True, doc = "Every file of the OTP tree."),
        "version": attr.string(mandatory = True, doc = "Exact OTP version."),
    },
    provides = [OtpInfo],
)

def _erlang_toolchain_impl(ctx):
    return [platform_common.ToolchainInfo(otpinfo = ctx.attr.otp[OtpInfo])]

erlang_toolchain = rule(
    implementation = _erlang_toolchain_impl,
    doc = "Offers one OTP installation as the Erlang toolchain.",
    attrs = {
        "otp": attr.label(mandatory = True, providers = [OtpInfo], doc = "The dx_otp target."),
    },
    provides = [platform_common.ToolchainInfo],
)

def otp_runfiles(ctx):
    """Returns the runfiles of the exec OTP tree."""
    otp = ctx.toolchains[_EXEC_TOOLCHAIN_TYPE].otpinfo
    return ctx.runfiles(transitive_files = depset([otp.version_file], transitive = [otp.tree]))
