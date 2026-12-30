"""Repeats the warning flags of a target's copts after the warnings dx adds for C or C++ alone."""

visibility(["//cc/private", "//cc/tests"])

WARNING_COPTS = "$(DX_WARNING_COPTS)"

_CLANG_CL_PREFIX = "/clang:"

_OTHER_FLAGS = ("-WX", "-WL", "-W0", "-W1", "-W2", "-W3", "-W4", "-Wa,", "-Wl,", "-Wp,", "-Wv:")

def warning_flags(copts, variables, prefix = ""):
    """Returns the -W warning flags of copts with their make variables expanded and prefix before each."""
    flags = []
    for copt in copts:
        for name, value in variables.items():
            copt = copt.replace("$(%s)" % name, value)
        for flag in copt.split(" "):
            flag = flag.removeprefix(_CLANG_CL_PREFIX)
            if flag.startswith("-W") and not flag.startswith(_OTHER_FLAGS):
                flags.append(prefix + flag)
    return flags

def _warning_copts_impl(ctx):
    flags = warning_flags(ctx.attr.copts, ctx.var, ctx.attr.prefix)
    return [platform_common.TemplateVariableInfo({"DX_WARNING_COPTS": " ".join(flags)})]

_warning_copts = rule(
    implementation = _warning_copts_impl,
    doc = "Supplies the warning flags of copts as the make variable DX_WARNING_COPTS. A rule sees which branch of a select() applies.",
    attrs = {
        "copts": attr.string_list(doc = "The copts of the target."),
        "prefix": attr.string(doc = "Text before each flag."),
    },
)

def warning_copts(name, copts, toolchains, testonly):
    """Declares the target whose make variable WARNING_COPTS names."""
    _warning_copts(
        name = name,
        copts = copts,
        # Why: clang-cl applies /clang: flags after all others, and its default warnings are spelled that way.
        prefix = select({
            Label("@rules_cc//cc/compiler:clang-cl"): _CLANG_CL_PREFIX,
            "//conditions:default": "",
        }),
        tags = ["manual"],
        testonly = testonly,
        toolchains = toolchains,
    )
