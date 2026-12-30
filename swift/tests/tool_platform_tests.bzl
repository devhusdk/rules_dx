"""Analysis test that a swift_binary run as a tool builds for a platform it lists, and else for the Swift one."""

load("//core:platform_key.bzl", "except_on")
load("//core/testing:defs.bzl", "starlark_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")
load("//swift:defs.bzl", "swift_binary")

visibility("private")

_PLATFORMS = ["//tools/platforms:linux_arm64", "//tools/platforms:linux_x86_64"]

_ProgramInfo = provider(doc = "How the wrapped program is built.", fields = {"swift_platform": "Whether it builds for the glibc of the Swift platform."})

def _program_aspect_impl(_target, ctx):
    upstream = getattr(ctx.rule.attr, "upstream", None)
    if upstream:
        return [(upstream[0] if type(upstream) == "list" else upstream)[_ProgramInfo]]
    return [_ProgramInfo(swift_platform = ctx.target_platform_has_constraint(ctx.attr._glibc[platform_common.ConstraintValueInfo]))]

_program_aspect = aspect(
    implementation = _program_aspect_impl,
    attr_aspects = ["upstream"],
    attrs = {"_glibc": attr.label(default = "@llvm//constraints/libc:gnu.2.35")},
)

def _subject_impl(ctx):
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {"swift_platform": str(ctx.attr.tool[_ProgramInfo].swift_platform)}),
    ]

_subject = rule(
    implementation = _subject_impl,
    doc = "Reports how the tool is built.",
    attrs = {
        "tool": attr.label(cfg = "exec", mandatory = True, aspects = [_program_aspect], doc = "Tool to report."),
    },
)

def swift_tool_platform_test(name, size):
    """Declares tests of the platform of a swift_binary that is run as a tool."""
    for suffix, platforms, expected in [("default", None, True), ("listed", _PLATFORMS, False)]:
        subject = name + "_" + suffix
        program = subject + "_program"
        swift_binary(
            name = program,
            platforms = platforms,
            tags = ["manual"],
            testonly = True,
        )
        _subject(name = subject, tool = ":" + program, tags = ["manual"], testonly = True)
        starlark_test(
            name = name if platforms == None else subject + "_test",
            size = size,
            mode = "analysis",
            subjects = [":" + subject],
            expected_observations = "subject //{}:{}\nfield swift_platform={}".format(native.package_name(), subject, expected),
            # Why: only a Linux Swift platform has a glibc, and no Swift toolchain on a Windows host targets the listed Linux platforms.
            target_compatible_with = ["@platforms//os:linux"] if platforms == None else except_on(["@platforms//os:windows"]),
        )
