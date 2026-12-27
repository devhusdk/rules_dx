"""C and C++ libraries that another build system builds."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_foreign_cc//foreign_cc:providers.bzl", "ForeignCcDepsInfo")
load("//core:platform_key.bzl", "on_os")
load("//core:wrapper.bzl", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_wrap")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "named_source_class_error")

visibility([
    "//cmake/private",
    "//core/foreign_cc/tests",
    "//make/private",
])

_LLVM_AR = Label("@llvm//tools:llvm-ar")

_LLVM_RC = Label("@llvm//tools:llvm-rc")

MACOS_AR = "$(execpath %s)" % _LLVM_AR

WINDOWS_RC = "$(execpath %s)" % _LLVM_RC

def foreign_library_rule(class_id):
    """Creates the public rule of the libraries that one build system builds, which also owns its build files."""

    def _validate(ctx):
        for f in ctx.files.srcs:
            error = named_source_class_error(class_id, f.basename)
            if error != "":
                fail("%s_library %s: %s" % (class_id, ctx.label, error))

    return dx_library_forward_rule(
        dx_language_spec(what = class_id + "_library", quality_specs = [(class_id,)], allow_files = True, validate = _validate),
        dx_forward_spec(
            provides = [CcInfo, DefaultInfo, ForeignCcDepsInfo, QualitySourcesInfo],
            required_providers = [(CcInfo, "CcInfo"), (ForeignCcDepsInfo, "ForeignCcDepsInfo")],
            upstream_providers = [[CcInfo, ForeignCcDepsInfo]],
            runtime = "besteffort",
        ),
    )

def foreign_library_error(rule_name, name, kwargs):
    """Returns why a target without lib_source cannot have the attributes in kwargs, or None."""
    outputs = [key for key in kwargs if key.startswith("out_")]
    if not outputs:
        return None
    return "%s(name = %r): %s names a file that the build makes, so also set lib_source to the filegroup of the project's source files" % (rule_name, name, outputs[0])

def foreign_library(name, build_rule, forward_rule, checks, srcs = None, build_data = None, **kwargs):
    """Builds lib_source with build_rule and declares the public target under name. srcs are the build files to check, and checks their check rules."""
    dx_wrap(
        name = name,
        upstream_rule = build_rule,
        forward_rule = forward_rule,
        quality_srcs = srcs or [],
        checks = checks if srcs else None,
        build_data = (build_data or []) + on_os([], macos = [_LLVM_AR], windows = [_LLVM_RC]),
        **({"lib_name": name} | kwargs),
    )
