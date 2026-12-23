"""The dart_config rule and the provider the Dart quality aspects read from it."""

load("@rules_dart//dart:providers.bzl", "DartInfo")
load("//core/quality:native_config.bzl", "NATIVE_CONFIG_ATTRS", "native_config_impl")

visibility(["//core/quality/testdata", "//dart/private/quality"])

DartConfigInfo = provider(
    doc = "Dart packages a dart_config pulls in for the analyzer.",
    fields = {
        "packages": "depset[DartPackageInfo]: packages of the config deps.",
        "resources": "depset[File]: non-Dart lib files of those packages.",
        "srcs": "depset[File]: Dart sources of those packages.",
    },
)

def _dart_config_impl(ctx):
    result = native_config_impl(ctx, "dart")
    infos = [dep[DartInfo] for dep in ctx.attr.deps]
    return result + [DartConfigInfo(
        packages = depset(transitive = [i.transitive_packages for i in infos]),
        resources = depset(transitive = [i.transitive_resources for i in infos]),
        srcs = depset(transitive = [i.transitive_srcs for i in infos]),
    )]

dart_config = rule(
    implementation = _dart_config_impl,
    doc = "Native config file for dart, with the packages its include: lines name.",
    attrs = NATIVE_CONFIG_ATTRS | {
        "deps": attr.label_list(
            doc = "Dart packages the config includes, for example @my_pub_deps//:lints.",
            providers = [DartInfo],
            default = [],
        ),
    },
)
