"""Puts the `lib` folders of a Ruby program on its load path."""

load("@bazel_skylib//lib:shell.bzl", "shell")
load("@rules_ruby//ruby/private:providers.bzl", "RubyFilesInfo")
load("//core:platform_key.bzl", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path")

visibility(["//ruby/..."])

_TOOLCHAIN_TYPE = "@rules_ruby//ruby:toolchain_type"

def ruby_lib_dirs(paths):
    """Returns the last lib folder above each .rb file, once each, in the order of paths."""
    dirs = {}
    for path in paths:
        before, lib, _ = ("/" + path).rpartition("/lib/")
        if lib and path.endswith(".rb"):
            dirs[(before + "/lib")[1:]] = None
    return dirs.keys()

def _rubylib(ctx, files):
    """Returns the RUBYLIB line of the launcher, in the language of its script: the value it has there, then the lib folders."""
    if target_is_windows(ctx):
        return ";".join(["!RUBYLIB!"] + ["!CD!/" + path for path in ruby_lib_dirs([file.short_path for file in files])])
    dirs = ruby_lib_dirs([rlocation_path(ctx, file) for file in files])
    return ":".join(['"$RUBYLIB"'] + ['"$RUNFILES_DIR"/' + shell.quote(path) for path in dirs])

def _ruby_load_path_toolchain_impl(ctx):
    toolchain = ctx.attr.ruby[platform_common.ToolchainInfo] if ctx.attr.ruby else ctx.toolchains[_TOOLCHAIN_TYPE]
    fields = {field: getattr(toolchain, field) for field in dir(toolchain)}
    files = list(ctx.files.srcs)
    for dep in ctx.attr.deps:
        files.extend(dep[RubyFilesInfo].transitive_srcs.to_list())
    fields["env"] = toolchain.env | {"RUBYLIB": _rubylib(ctx, files)}
    return [platform_common.ToolchainInfo(**fields)]

ruby_load_path_toolchain = rule(
    implementation = _ruby_load_path_toolchain_impl,
    doc = "The Ruby toolchain of one program. Its env, which rules_ruby writes into the launcher, adds the lib folders of srcs and then of deps to RUBYLIB.",
    attrs = {
        "deps": attr.label_list(providers = [RubyFilesInfo], doc = "The deps of the program."),
        "ruby": attr.label(providers = [platform_common.ToolchainInfo], doc = "The Ruby toolchain the program names, instead of the registered one."),
        "srcs": attr.label_list(allow_files = True, doc = "The srcs of the program."),
        "_windows_os": windows_os_attr(),
    },
    toolchains = [_TOOLCHAIN_TYPE],
)
