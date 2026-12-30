"""The rule that puts the CMake of the build on the PATH of a gem install."""

load("@rules_foreign_cc//toolchains/native_tools:native_tools_toolchain.bzl", "tool_targets")

visibility("public")

_CMAKE = "@rules_dx//cmake:toolchain_type"

def _cmake_gems_impl(ctx):
    cmake = ctx.toolchains[_CMAKE].data
    script = ctx.actions.declare_file(ctx.label.name + ".rb")
    settings = {"cmake": cmake.path, "path": script.path}
    ctx.actions.expand_template(
        template = ctx.file._template,
        output = script,
        substitutions = {"{settings}": repr(settings).replace("\": ", "\" => ")},
    )
    return [DefaultInfo(
        files = depset([script]),
        runfiles = ctx.runfiles(transitive_files = depset(transitive = [target[DefaultInfo].files for target in tool_targets(cmake)])),
    )]

cmake_gems = rule(
    implementation = _cmake_gems_impl,
    doc = "Writes the Ruby file that `rb_bundle_install` preloads so that a gem with a CMake extension builds with the CMake of the build.",
    attrs = {
        "_template": attr.label(default = ":cmake_gems_settings.rb.tpl", allow_single_file = True),
    },
    toolchains = [_CMAKE],
)
