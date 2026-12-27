"""Checks the runtime identifier each .NET binary builds for."""

load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetBinaryInfo")
load("//core:platform.bzl", "PLATFORM_LABELS", "platforms_transition")
load("//core/modules:versions.bzl", "DOTNET_FRAMEWORK")
load("//core/testing:defs.bzl", "starlark_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")

visibility(["//csharp/tests/conformance", "//fsharp/tests/conformance"])

_RidInfo = provider(
    doc = "Runtime identifier of one .NET binary.",
    fields = {"rid": "Runtime identifier of the binary's runtime pack."},
)

def _rid_aspect_impl(target, ctx):
    if DotnetBinaryInfo in target:
        return [_RidInfo(rid = target[DotnetBinaryInfo].runtime_pack_info.runtime_identifier)]
    return [ctx.rule.attr.upstream[_RidInfo]]

_rid_aspect = aspect(
    implementation = _rid_aspect_impl,
    doc = "Reads the runtime identifier of the upstream binary behind a wrapper.",
    attr_aspects = ["upstream"],
)

def _rid_subject_impl(ctx):
    return [
        DefaultInfo(files = depset()),
        DxSubjectInfo(fields = {binary.label.name: binary[_RidInfo].rid for binary in ctx.attr.binaries}),
    ]

_rid_subject = rule(
    implementation = _rid_subject_impl,
    doc = "Reports the runtime identifier of each binary.",
    attrs = {"binaries": attr.label_list(aspects = [_rid_aspect], doc = "C# or F# binaries to read.")},
)

def _upstream_rid_subject_impl(ctx):
    return [
        DefaultInfo(files = depset()),
        DxSubjectInfo(fields = {name: ctx.split_attr.binary[str(PLATFORM_LABELS[name])][_RidInfo].rid for name in _RIDS}),
    ]

_upstream_rid_subject = rule(
    implementation = _upstream_rid_subject_impl,
    doc = "Reports the runtime identifier a rules_dotnet binary takes on each platform.",
    attrs = {
        "binary": attr.label(
            aspects = [_rid_aspect],
            cfg = platforms_transition(),
            doc = "rules_dotnet binary to read.",
            mandatory = True,
        ),
        "platforms": attr.string_list(doc = "Platforms to build the binary for.", mandatory = True),
    },
)

_RIDS = {
    "linux_arm64": "linux-arm64",
    "macos_arm64": "osx-arm64",
}

def rid_tests(name, binary, upstream_binary, **kwargs):
    """Checks that a binary rule and the rules_dotnet rule it wraps build for the runtime identifier of their platforms; at least one platform differs from the host."""
    for platform in _RIDS:
        binary(name = platform, platforms = [platform], tags = ["manual"], **kwargs)
    upstream_binary(
        name = name + "_upstream_binary",
        tags = ["manual"],
        target_frameworks = [DOTNET_FRAMEWORK],
        **kwargs,
    )
    _rid_subject(
        name = name + "_subject",
        binaries = [":" + platform for platform in _RIDS],
        tags = ["manual"],
    )
    _upstream_rid_subject(
        name = name + "_upstream_subject",
        binary = ":" + name + "_upstream_binary",
        platforms = [str(PLATFORM_LABELS[platform]) for platform in _RIDS],
        tags = ["manual"],
    )
    subjects = ["//{}:{}{}".format(native.package_name(), name, suffix) for suffix in ["_subject", "_upstream_subject"]]
    starlark_test(
        name = name,
        size = "small",
        mode = "analysis",
        subjects = subjects,
        expected_observations = "\n".join([
            line
            for subject in subjects
            for line in ["subject " + subject] + ["field {}={}".format(platform, _RIDS[platform]) for platform in sorted(_RIDS)]
        ]),
    )
