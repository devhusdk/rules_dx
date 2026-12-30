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
_NO_TOKENIZATION = "no_copts_tokenization"
_UNKNOWN = "\0"
_MAX_NESTING = 10

def _value(name, variables):
    """Returns the value of a make variable, or _UNKNOWN for a path function and for a name without a value."""
    for _ in range(_MAX_NESTING):
        value = variables.get(name, _UNKNOWN)
        if not (value.startswith("$(") and value.endswith(")")):
            return value
        name = value[2:-1]
    return _UNKNOWN

def _expand(text, variables):
    """Returns text with its make variables expanded like rules_cc does, but never fails."""
    parts = []
    for part in text.split("$$"):
        pieces = part.split("$(")
        out = pieces[0]
        for piece in pieces[1:]:
            name, end, rest = piece.partition(")")
            out += _value(name, variables) + rest if end else "$(" + piece
        parts.append(out)
    return "$".join(parts)

def _closes_quotes(text):
    """Returns whether text has no open quote and no backslash at its end, which cc_helper.tokenize fails on."""
    quote = ""
    escaped = False
    for c in text.elems():
        if escaped:
            escaped = False
        elif c == "\\" and quote != "'":
            escaped = True
        elif quote:
            quote = "" if c == quote else quote
        elif c in "'\"":
            quote = c
    return not quote and not escaped

def _warning_flags(copts, variables, tokenize):
    """Returns the warning flags among copts. It skips what it can't read, because the cc rule itself reports a mistake in its copts."""
    flags = []
    for copt in copts:
        text = _expand(copt, variables)
        if not tokenize and not (copt.startswith("$(") and copt.endswith(")")):
            flags.append(text)
        elif _closes_quotes(text):
            cc_helper.tokenize(flags, text)
    return [
        flag
        for previous, flag in zip([""] + flags, flags)
        if flag.startswith(_WARNING_PREFIXES) and not flag.startswith(_FORWARDING_PREFIXES) and
           _UNKNOWN not in flag and not _forwards_next(previous)
    ]

def _forwards_next(flag):
    """Returns whether flag, such as -Xclang, hands the flag after it to another tool."""
    return flag.startswith("-X") and "=" not in flag

def _warning_copts_impl(ctx):
    cc_toolchain = find_cc_toolchain(ctx)
    features = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc_toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    variables = ctx.var | cc_helper.get_toolchain_global_make_variables(cc_toolchain, features) | cc_helper.get_cc_flags_make_variable(ctx, features, cc_toolchain)
    tokenize = _NO_TOKENIZATION not in ctx.features and not cc_common.is_enabled(feature_configuration = features, feature_name = _NO_TOKENIZATION)
    copts, conlyopts, cxxopts = [
        _warning_flags(flags, variables, tokenize)
        for flags in [ctx.attr.copts, ctx.attr.conlyopts, ctx.attr.cxxopts]
    ]
    return [
        platform_common.TemplateVariableInfo({"DX_WARNING_COPTS": " ".join([shell.quote(flag) for flag in copts])}),
        CcTargetWarningsInfo(c = copts + conlyopts, cpp = copts + cxxopts),
    ]

_warning_copts = rule(
    implementation = _warning_copts_impl,
    doc = "Supplies the warning flags of copts as the make variable DX_WARNING_COPTS, and those of all three attributes as CcTargetWarningsInfo. A rule sees which branch of a select() applies.",
    attrs = CC_TOOLCHAIN_ATTRS | {
        "conlyopts": attr.string_list(doc = "The conlyopts of the target."),
        "copts": attr.string_list(doc = "The copts of the target."),
        "cxxopts": attr.string_list(doc = "The cxxopts of the target."),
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
        conlyopts = kwargs.get("conlyopts"),
        copts = kwargs.get("copts"),
        cxxopts = kwargs.get("cxxopts"),
        features = kwargs.get("features"),
        tags = ["manual"],
        testonly = testonly,
        toolchains = toolchains,
        visibility = ["//visibility:private"],
    )
    return kwargs | {"toolchains": toolchains + [":" + target]}
