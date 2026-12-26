"""A check target built for the Qt platform of the host, which a Qt library needs."""

load("//core/quality:real_core.bzl", "DxCheckToolsInfo")
load("//qt/private:platform.bzl", "QT_PLATFORM_TRANSITION")

visibility("private")

def _platform_check_impl(ctx):
    check = ctx.attr.check
    return [DefaultInfo(), check[OutputGroupInfo], check[DxCheckToolsInfo]]

platform_check = rule(
    implementation = _platform_check_impl,
    doc = "Forwards the results of a check target built for the Qt platform of the host.",
    cfg = QT_PLATFORM_TRANSITION,
    attrs = {
        "check": attr.label(doc = "The check target.", mandatory = True, providers = [DxCheckToolsInfo]),
    },
)
