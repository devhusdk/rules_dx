"""The generated main and package list of a dart_fuzz_test."""

load("@rules_dart//dart:providers.bzl", "DartInfo")

visibility(["//dart/private"])

def _rlocation(ctx, path):
    if path.startswith("../"):
        return path[3:]
    return ctx.workspace_name + "/" + path if path else ctx.workspace_name

def _relative(ctx, file):
    directory = ctx.label.package + "/" if ctx.label.package else ""
    if not file.short_path.startswith(directory):
        fail("%s: the harness %s must be in this package" % (ctx.label, file.short_path))
    return file.short_path[len(directory):]

def _dart_fuzz_harness_impl(ctx):
    driver = [ctx.attr._driver[DartInfo], ctx.attr._fuzz[DartInfo]]
    deps = [dep[DartInfo] for dep in ctx.attr.deps]
    packages = {}
    for info, instrument in [(dep, True) for dep in deps] + [(info, False) for info in driver]:
        for package in info.transitive_packages.to_list():
            if package.package_name not in packages:
                packages[package.package_name] = {
                    "instrument": instrument and not package.package_root.startswith("../"),
                    "languageVersion": package.language_version,
                    "name": package.package_name,
                    "root": _rlocation(ctx, package.package_root),
                }
            elif not instrument:
                packages[package.package_name]["instrument"] = False
    config = ctx.outputs.config
    ctx.actions.write(config, json.encode({
        "dart": _rlocation(ctx, ctx.executable._dart.short_path),
        "engine": _rlocation(ctx, ctx.file._engine.short_path),
        "harness": _rlocation(ctx, ctx.file.harness.short_path),
        "packages": packages.values(),
    }))
    ctx.actions.write(ctx.outputs.main, "\n".join([
        "import 'dart:typed_data';",
        "",
        "import 'package:dx_fuzz_driver/dx_fuzz_driver.dart' as driver;",
        "",
        "import '%s' as harness;" % _relative(ctx, ctx.file.harness),
        "",
        "const void Function(Uint8List) fuzzTarget = harness.fuzzTarget;",
        "",
        "Future<void> main(List<String> args) =>",
        "    driver.main(<String>['%s', ...args]);" % _rlocation(ctx, config.short_path),
        "",
    ]))
    runfiles = ctx.runfiles(
        files = [config, ctx.file.harness, ctx.file._engine],
        transitive_files = depset(transitive = [info.transitive_srcs for info in deps + driver]),
    ).merge(ctx.attr._dart[DefaultInfo].default_runfiles)
    return [DefaultInfo(files = depset([config]), runfiles = runfiles)]

dart_fuzz_harness = rule(
    implementation = _dart_fuzz_harness_impl,
    doc = "Writes the main that fuzzes harness and the packages it instruments.",
    attrs = {
        "config": attr.output(doc = "The generated package list.", mandatory = True),
        "deps": attr.label_list(doc = "The packages the harness imports.", providers = [DartInfo]),
        "harness": attr.label(doc = "The file that declares fuzzTarget.", allow_single_file = [".dart"], mandatory = True),
        "main": attr.output(doc = "The generated main.", mandatory = True),
        "_dart": attr.label(default = Label("//dart/private/tools:dart"), executable = True, cfg = "target"),
        "_driver": attr.label(default = Label("//dart/private/fuzz:driver"), providers = [DartInfo]),
        "_fuzz": attr.label(default = Label("@dx_dart_fuzz_deps//:fuzz"), providers = [DartInfo]),
        "_engine": attr.label(default = Label("//dart/private/fuzz:engine"), allow_single_file = True),
    },
)

def _dart_fuzz_sources_impl(ctx):
    resources = {
        resource.basename: resource
        for resource in ctx.attr.package[DartInfo].transitive_resources.to_list() + ctx.attr.package[DartInfo].transitive_srcs.to_list()
        if "/lib/src/" in resource.path
    }
    for out in ctx.outputs.outs:
        if out.basename not in resources:
            fail("%s ships no %s" % (ctx.attr.package.label, out.basename))
        ctx.actions.symlink(output = out, target_file = resources[out.basename])
    return [DefaultInfo(files = depset(ctx.outputs.outs))]

dart_fuzz_sources = rule(
    implementation = _dart_fuzz_sources_impl,
    doc = "Takes files of package:fuzz that it offers no library or target for.",
    attrs = {
        "outs": attr.output_list(doc = "Where to put the files, matched by file name.", mandatory = True),
        "package": attr.label(doc = "The fuzz package.", providers = [DartInfo], mandatory = True),
    },
)
