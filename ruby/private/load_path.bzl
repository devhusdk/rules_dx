"""Puts the `lib`, `spec` and `test` folders of a Ruby program on its load path."""

load("@bazel_skylib//lib:shell.bzl", "shell")
load("@rules_ruby//ruby/private:providers.bzl", "RubyFilesInfo")
load("//core:platform_key.bzl", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path")

visibility(["//ruby/..."])

_TOOLCHAIN_TYPE = "@rules_ruby//ruby:runtime_toolchain_type"

_TEST_FOLDERS = ["spec", "test"]

def ruby_load_dirs(paths):
    """Returns the last lib folder above each .rb file, then the first spec or test folder above each .rb file outside lib, once each, in the order of paths."""
    libs = {}
    tests = {}
    for path in paths:
        if not path.endswith(".rb"):
            continue
        before, lib, _ = ("/" + path).rpartition("/lib/")
        if lib:
            libs[(before + "/lib")[1:]] = None
            continue
        parts = path.split("/")[:-1]
        for index, part in enumerate(parts):
            if part in _TEST_FOLDERS:
                tests["/".join(parts[:index + 1])] = None
                break
    return libs.keys() + tests.keys()

def _rubylib(ctx, files, dirs):
    """Returns the RUBYLIB line of the launcher, in the language of its script: the value it has there, then the folders."""
    if target_is_windows(ctx):
        return ";".join(["!RUBYLIB!"] + ["!CD!/" + path for path in ruby_load_dirs([file.short_path for file in files])])
    return ":".join(['"$RUBYLIB"'] + ['"$RUNFILES_DIR"/' + shell.quote(path) for path in dirs])

def _ruby_load_path_toolchain_impl(ctx):
    toolchain = ctx.attr.ruby[platform_common.ToolchainInfo] if ctx.attr.ruby else ctx.toolchains[_TOOLCHAIN_TYPE]
    fields = {field: getattr(toolchain, field) for field in dir(toolchain)}
    files = list(ctx.files.srcs)
    for dep in ctx.attr.deps:
        files.extend(dep[RubyFilesInfo].transitive_srcs.to_list())
    dirs = ruby_load_dirs([rlocation_path(ctx, file) for file in files])
    fields["dx_load_dirs"] = dirs
    fields["env"] = toolchain.env | {"RUBYLIB": _rubylib(ctx, files, dirs)}
    return [platform_common.ToolchainInfo(**fields)]

ruby_load_path_toolchain = rule(
    implementation = _ruby_load_path_toolchain_impl,
    doc = "The Ruby toolchain of one program. Its env, which rules_ruby writes into the launcher, adds the lib, spec and test folders of srcs and then of deps to RUBYLIB.",
    attrs = {
        "deps": attr.label_list(providers = [RubyFilesInfo], doc = "The deps of the program."),
        "ruby": attr.label(providers = [platform_common.ToolchainInfo], doc = "The Ruby toolchain the program names, instead of the registered one."),
        "srcs": attr.label_list(allow_files = True, doc = "The srcs of the program."),
        "_windows_os": windows_os_attr(),
    },
    toolchains = [_TOOLCHAIN_TYPE],
)

_PROGRAM_SRC_NAMES = ["Gemfile", "Gemfile.lock"]

_PROGRAM_SRC_EXTS = ["rb", "gemspec"]

def _ruby_program_srcs_impl(ctx):
    files = depset([file for file in ctx.files.srcs if file.extension in _PROGRAM_SRC_EXTS or file.basename in _PROGRAM_SRC_NAMES])
    return [
        DefaultInfo(files = files),
        RubyFilesInfo(binary = None, transitive_data = depset(), transitive_deps = depset(), transitive_srcs = files),
    ]

ruby_program_srcs = rule(
    implementation = _ruby_program_srcs_impl,
    doc = "The Ruby files of the entries a macro cannot tell from a script without an extension, as a dep because rb_binary rejects a src that has none.",
    attrs = {"srcs": attr.label_list(allow_files = True, doc = "The entries without an extension.")},
    provides = [RubyFilesInfo],
)
