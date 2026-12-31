"""The Jest config of one target, which wraps the config of the project."""

load("@aspect_rules_js//js:providers.bzl", "JsInfo")
load("@bazel_lib//lib:copy_to_bin.bzl", "COPY_FILE_TO_BIN_TOOLCHAINS", "copy_file_to_bin_action")
load("@bazel_skylib//lib:paths.bzl", "paths")
load("//core:resources.bzl", "dx_without_resource_tags")
load("//core:wrapper.bzl", "dx_upstream_tags")

visibility(["//javascript/...", "//typescript/..."])

def _short_package(label):
    return paths.join("..", label.repo_name, label.package) if label.repo_name else label.package

def _jest_config_impl(ctx):
    package = _short_package(ctx.label)
    config = copy_file_to_bin_action(ctx, ctx.file.config) if ctx.file.config else None
    in_package = config and ctx.attr.config.label.repo_name == ctx.label.repo_name and ctx.attr.config.label.package == ctx.label.package
    out = ctx.actions.declare_file(ctx.label.name + ".mjs")
    ctx.actions.expand_template(
        output = out,
        substitutions = {'"{{SETTINGS}}"': json.encode(json.encode({
            "config": config.short_path if config else None,
            "reporter": ctx.file._reporter.short_path,
            "rootDir": paths.dirname(config.short_path) if in_package else package,
        }))},
        template = ctx.file._template,
    )
    runfiles = ctx.runfiles([ctx.file._reporter] + ([config] if config else []))
    if ctx.attr.config:
        runfiles = runfiles.merge(ctx.attr.config[DefaultInfo].default_runfiles)
    providers = [DefaultInfo(files = depset([out]), runfiles = runfiles)]
    if ctx.attr.config and JsInfo in ctx.attr.config:
        providers.append(ctx.attr.config[JsInfo])
    return providers

_jest_config = rule(
    implementation = _jest_config_impl,
    doc = "Writes a Jest config that adds the test file names and the reporter of dx to the config of the project.",
    attrs = {
        "config": attr.label(
            doc = "The Jest config of the project.",
            allow_single_file = [".js", ".cjs", ".mjs", ".json"],
        ),
        "_reporter": attr.label(default = "//javascript/private:jest_reporter.cjs", allow_single_file = True),
        "_template": attr.label(default = "//javascript/private:jest_config.mjs", allow_single_file = True),
    },
    toolchains = COPY_FILE_TO_BIN_TOOLCHAINS,
)

def javascript_jest_config(name, config, tags = None):
    """Declares the Jest config of one test and returns its label."""
    target = name + "_dx_jest_config"
    _jest_config(
        name = target,
        testonly = True,
        config = config,
        tags = dx_upstream_tags(dx_without_resource_tags(tags)),
        visibility = ["//visibility:private"],
    )
    return ":" + target
