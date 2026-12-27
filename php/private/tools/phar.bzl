"""The php_phar_tool rule: one pinned phar on the pinned PHP, as one executable."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS")
load("//core:rlocation.bzl", "runfiles_path")
load("//php/private:php.bzl", "rf", "write_launcher")
load("//php/private/toolchain:php.bzl", "TOOLCHAIN_TYPE")

visibility("private")

def _php_phar_tool_impl(ctx):
    php = ctx.toolchains[TOOLCHAIN_TYPE].php
    phar = ctx.file.phar
    launcher, runfiles = write_launcher(ctx, php, ctx.attr.ini, [rf(runfiles_path(ctx.workspace_name, phar.short_path))])
    return [DefaultInfo(
        executable = launcher,
        files = depset([launcher]),
        runfiles = runfiles.merge(ctx.runfiles(files = [phar], transitive_files = php.files)),
    )]

php_phar_tool = rule(
    implementation = _php_phar_tool_impl,
    doc = "Runs one pinned phar on the pinned PHP.",
    executable = True,
    attrs = NATIVE_LAUNCHER_ATTRS | {
        "ini": attr.string_dict(doc = "php.ini settings passed as -d flags."),
        "phar": attr.label(mandatory = True, allow_single_file = [".phar"], doc = "The phar PHP runs."),
    },
    toolchains = [TOOLCHAIN_TYPE],
)
