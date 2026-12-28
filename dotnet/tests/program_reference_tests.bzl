"""Checks what a .NET program that depends on another one runs with."""

load("//core/modules:versions.bzl", "DOTNET_FRAMEWORK")
load("//core/testing:defs.bzl", "starlark_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")

visibility(["//csharp/tests/conformance"])

def _program_subject_impl(ctx):
    runfiles = ctx.attr.binary[DefaultInfo].default_runfiles.files.to_list()
    environment = ctx.attr.binary[RunEnvironmentInfo].environment
    deps_json = ctx.attr.program.label.name + "_app.deps.json"
    return [
        DefaultInfo(files = depset()),
        DxSubjectInfo(fields = {
            "program_deps_json": str(any([file.basename == deps_json for file in runfiles])),
            "program_content_root": environment.get("ASPNETCORE_TEST_CONTENTROOT_" + ctx.attr.program.label.name.upper() + "_APP", ""),
        }),
    ]

_program_subject = rule(
    implementation = _program_subject_impl,
    doc = "Reports what a binary carries for a program in its deps.",
    attrs = {
        "binary": attr.label(doc = "rules_dotnet binary.", mandatory = True, providers = [RunEnvironmentInfo]),
        "program": attr.label(doc = "Program the binary depends on.", mandatory = True),
    },
)

def program_reference_tests(name, binary, upstream_binary, srcs):
    """Checks that a binary depending on a program can start it as WebApplicationFactory does."""
    binary(
        name = name + "_program",
        srcs = srcs,
        out = name + "_program_app",
        tags = ["manual"],
    )
    upstream_binary(
        name = name + "_binary",
        srcs = srcs,
        tags = ["manual"],
        target_frameworks = [DOTNET_FRAMEWORK],
        deps = [":" + name + "_program"],
    )
    _program_subject(
        name = name + "_subject",
        binary = ":" + name + "_binary",
        program = ":" + name + "_program",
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
            "field program_content_root=.",
            "field program_deps_json=True",
        ]),
    )
