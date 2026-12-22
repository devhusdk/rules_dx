"""Builds a target in the optimized compilation mode."""

visibility("private")

def _opt_impl(_settings, _attr):
    return {
        "//command_line_option:compilation_mode": "opt",
        "//command_line_option:strip": "sometimes",
    }

_opt = transition(
    implementation = _opt_impl,
    inputs = [],
    outputs = [
        "//command_line_option:compilation_mode",
        "//command_line_option:strip",
    ],
)

def _opt_files_impl(ctx):
    return [DefaultInfo(files = depset(transitive = [target[DefaultInfo].files for target in ctx.attr.targets]))]

opt_files = rule(
    implementation = _opt_files_impl,
    doc = "Carries the files of targets built under -c opt with the default --strip.",
    attrs = {"targets": attr.label_list(mandatory = True, cfg = _opt, doc = "Targets to build under -c opt.")},
)
