"""The kotlinc options of one Kotlin target."""

load("@rules_kotlin//kotlin/internal:opts.bzl", "KotlincOptions")

visibility("private")

def _kotlin_strict_options_impl(ctx):
    base = ctx.attr.base[KotlincOptions]
    fields = {field: getattr(base, field) for field in dir(base) if field not in ["to_json", "to_proto"]}
    fields["warn"] = base.warn or "error"
    fields["x_optin"] = list(base.x_optin) + [marker for marker in ctx.attr.opt_in if marker not in base.x_optin]
    return [KotlincOptions(**fields)]

kotlin_strict_options = rule(
    implementation = _kotlin_strict_options_impl,
    doc = "The kotlinc options of base with more opt-in markers, and with warnings as errors unless base sets warn.",
    attrs = {
        "base": attr.label(mandatory = True, providers = [KotlincOptions], doc = "The kt_kotlinc_options to start from."),
        "opt_in": attr.string_list(doc = "The markers to add."),
    },
    provides = [KotlincOptions],
)
