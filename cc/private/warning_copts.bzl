"""Finds the warning flags a C or C++ target sets, apart from the warnings dx adds."""

load("@bazel_skylib//lib:shell.bzl", "shell")
load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_ATTRS", "find_cc_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_helper.bzl", "cc_helper")

visibility("//cc/private")

WARNING_COPTS = "$(DX_WARNING_COPTS)"

CcTargetWarningsInfo = provider(
    doc = "The warning flags a C or C++ target sets, in the order rules_cc applies them.",
    fields = {
        "c": "list of string: the flags for C, from copts and conlyopts.",
        "cpp": "list of string: the flags for C++, from copts and cxxopts.",
    },
)

_WARNING_PREFIXES = ("-W", "/clang:-W")
_FORWARDING_PREFIXES = ("-Wa,", "-Wl,", "-Wp,", "/clang:-Wa,", "/clang:-Wl,", "/clang:-Wp,")

def _warning_copts_impl(ctx):
    cc_toolchain = find_cc_toolchain(ctx)
    features = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc_toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    variables = cc_helper.get_toolchain_global_make_variables(cc_toolchain, features) | cc_helper.get_cc_flags_make_variable(ctx, features, cc_toolchain)
    copts, conlyopts, cxxopts = [
        [
            flag
            for flag in cc_helper.get_copts(ctx, features, variables, attr = name)
            if flag.startswith(_WARNING_PREFIXES) and not flag.startswith(_FORWARDING_PREFIXES)
        ]
        for name in ["copts", "conlyopts", "cxxopts"]
    ]
    return [
        platform_common.TemplateVariableInfo({"DX_WARNING_COPTS": " ".join([shell.quote(flag) for flag in copts])}),
        CcTargetWarningsInfo(c = copts + conlyopts, cpp = copts + cxxopts),
    ]

_warning_copts = rule(
    implementation = _warning_copts_impl,
    doc = "Supplies the warning flags of copts as the make variable DX_WARNING_COPTS, and those of all three attributes as CcTargetWarningsInfo. A rule sees which branch of a select() applies.",
    attrs = CC_TOOLCHAIN_ATTRS | {
        "additional_compiler_inputs": attr.label_list(allow_files = True, doc = "Files whose path copts can name."),
        "conlyopts": attr.string_list(doc = "The conlyopts of the target."),
        "copts": attr.string_list(doc = "The copts of the target."),
        "cxxopts": attr.string_list(doc = "The cxxopts of the target."),
        "data": attr.label_list(allow_files = True, doc = "Targets whose path copts can name."),
    },
    fragments = ["cpp"],
    toolchains = use_cc_toolchain(),
)

def warning_copts(name, kwargs, testonly):
    """Declares the target that supplies WARNING_COPTS for the cc rule kwargs and returns kwargs that use it."""
    target = name + "_upstream_warning_copts"
    toolchains = kwargs.get("toolchains") or []
    _warning_copts(
        name = target,
        additional_compiler_inputs = kwargs.get("additional_compiler_inputs"),
        conlyopts = kwargs.get("conlyopts"),
        copts = kwargs.get("copts"),
        cxxopts = kwargs.get("cxxopts"),
        data = kwargs.get("data"),
        features = kwargs.get("features"),
        tags = ["manual"],
        testonly = testonly,
        toolchains = toolchains,
        visibility = ["//visibility:private"],
    )
    return kwargs | {"toolchains": toolchains + [":" + target]}
