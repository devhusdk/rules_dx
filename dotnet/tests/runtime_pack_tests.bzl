"""Checks which .NET binaries carry the runtime pack."""

load("@rules_dotnet//dotnet:defs.bzl", "publish_binary")
load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetBinaryInfo")
load("//core/modules:versions.bzl", "DOTNET_FRAMEWORK")
load("//core/testing:defs.bzl", "starlark_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")

visibility(["//csharp/tests/conformance"])

_RUNTIME_LIBRARY = "System.Private.CoreLib.dll"

def _runtime_subject_impl(ctx):
    return [
        DefaultInfo(files = depset()),
        DxSubjectInfo(fields = {
            "binary_takes_runtime": str(bool(ctx.attr.binary[DotnetBinaryInfo].runtime_pack_info.assembly_runtime_infos)),
            "framework_dependent_publish_ships_runtime": str(_ships_runtime(ctx.attr.framework_dependent)),
            "self_contained_publish_ships_runtime": str(_ships_runtime(ctx.attr.self_contained)),
        }),
    ]

def _ships_runtime(publish):
    return any([file.basename == _RUNTIME_LIBRARY for file in publish[DefaultInfo].files.to_list()])

_runtime_subject = rule(
    implementation = _runtime_subject_impl,
    doc = "Reports whether a binary and its publishes carry the .NET runtime.",
    attrs = {
        "binary": attr.label(doc = "rules_dotnet binary.", mandatory = True, providers = [DotnetBinaryInfo]),
        "framework_dependent": attr.label(doc = "Publish that runs on an installed .NET.", mandatory = True),
        "self_contained": attr.label(doc = "Publish that brings its own .NET.", mandatory = True),
    },
)

def runtime_pack_tests(name, upstream_binary, **kwargs):
    """Checks that only a publish shipping the .NET runtime takes the runtime pack."""
    upstream_binary(
        name = name + "_binary",
        tags = ["manual"],
        target_frameworks = [DOTNET_FRAMEWORK],
        **kwargs,
    )
    for publish, self_contained in [("_framework_dependent", False), ("_self_contained", True)]:
        publish_binary(
            name = name + publish,
            binary = ":" + name + "_binary",
            self_contained = self_contained,
            tags = ["manual"],
            target_framework = DOTNET_FRAMEWORK,
        )
    _runtime_subject(
        name = name + "_subject",
        binary = ":" + name + "_binary",
        framework_dependent = ":" + name + "_framework_dependent",
        self_contained = ":" + name + "_self_contained",
        tags = ["manual"],
    )
    subject = "//{}:{}_subject".format(native.package_name(), name)
    starlark_test(
        name = name,
        size = "small",
        mode = "analysis",
        subjects = [subject],
        expected_observations = "\n".join([
            "subject " + subject,
            "field binary_takes_runtime=False",
            "field framework_dependent_publish_ships_runtime=False",
            "field self_contained_publish_ships_runtime=True",
        ]),
    )
