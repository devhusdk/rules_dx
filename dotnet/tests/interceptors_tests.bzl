"""Checks that a package's interceptors namespaces reach the targets that use it."""

load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetAssemblyCompileInfo")
load("@rules_dotnet//dotnet/private/rules/nuget:imports.bzl", "import_library")
load("//core/testing:defs.bzl", "starlark_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")

visibility("private")

_NAMESPACE = "Example.Generated"

def _interceptors_subject_impl(ctx):
    return [
        DefaultInfo(files = depset()),
        DxSubjectInfo(fields = {
            "package": ",".join(ctx.attr.package[DotnetAssemblyCompileInfo].interceptors_namespaces),
            "package_of_package": ",".join(ctx.attr.wrapper[DotnetAssemblyCompileInfo].transitive_interceptors_namespaces.to_list()),
        }),
    ]

_interceptors_subject = rule(
    implementation = _interceptors_subject_impl,
    doc = "Reports the interceptors namespaces a package and its user carry.",
    attrs = {
        "package": attr.label(mandatory = True, providers = [DotnetAssemblyCompileInfo], doc = "Package with a namespace."),
        "wrapper": attr.label(mandatory = True, providers = [DotnetAssemblyCompileInfo], doc = "Package that depends on it."),
    },
)

def interceptors_tests(name):
    """Checks the namespaces of a package and of a package that depends on it."""
    native.genrule(
        name = name + "_marker",
        outs = [_NAMESPACE],
        cmd = "touch $@",
        tags = ["manual"],
    )
    import_library(
        name = name + "_package",
        interceptors_namespaces = [":" + name + "_marker"],
        library_name = "Example",
        tags = ["manual"],
        version = "1.0.0",
    )
    import_library(
        name = name + "_wrapper",
        library_name = "Wrapper",
        tags = ["manual"],
        version = "1.0.0",
        deps = [":" + name + "_package"],
    )
    _interceptors_subject(
        name = name + "_subject",
        package = ":" + name + "_package",
        tags = ["manual"],
        wrapper = ":" + name + "_wrapper",
    )
    subject = "//{}:{}_subject".format(native.package_name(), name)
    starlark_test(
        name = name,
        size = "small",
        mode = "analysis",
        subjects = [subject],
        expected_observations = "\n".join([
            "subject " + subject,
            "field package=" + _NAMESPACE,
            "field package_of_package=" + _NAMESPACE,
        ]),
    )
