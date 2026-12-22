"""Checks the runtime identifier each .NET binary builds for."""

load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetBinaryInfo")
load("//core/testing:defs.bzl", "starlark_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")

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

_RIDS = {
    "linux_arm64": "linux-arm64",
    "macos_arm64": "osx-arm64",
}

def rid_tests(name, binary, **kwargs):
    """Checks that a binary rule builds for the runtime identifier of its platforms; at least one platform differs from the host."""
    for platform in _RIDS:
        binary(name = platform, platforms = [platform], tags = ["manual"], **kwargs)
    _rid_subject(
        name = name + "_subject",
        binaries = [":" + platform for platform in _RIDS],
        tags = ["manual"],
    )
    subject = "//{}:{}_subject".format(native.package_name(), name)
    starlark_test(
        name = name,
        size = "small",
        mode = "analysis",
        subjects = [subject],
        expected_observations = "\n".join(
            ["subject " + subject] +
            ["field {}={}".format(platform, _RIDS[platform]) for platform in sorted(_RIDS)] +
            [
                "aspect_field aspect_seen=True",
                "aspect_field field_count={}".format(len(_RIDS)),
                "aspect_field has_subject=True",
                "aspect_field subject_label=" + subject,
                "aspect_field transitive_count=0",
            ],
        ),
    )
