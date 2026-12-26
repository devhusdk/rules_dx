"""Rules that run the quality checks of one target, for the languages to declare next to it."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/quality:real_core.bzl", "DxCheckToolsInfo", "real_make_bundle_aspect", "real_merged_output_groups")

visibility(["//core/...", "//deploy/...", "//tools/coverage/..."] + ["//" + lang + "/..." for lang in LANGS])

def dx_check_aspect(kind, members):
    """Builds the aspect that runs one kind of check with the tools of the members, and fails for a tool they lack."""
    return real_make_bundle_aspect(kind, members, require_tools = True)

def _check_impl(ctx):
    target = ctx.attr._target
    checked = [target[OutputGroupInfo]] if OutputGroupInfo in target else []
    tools = [target[DxCheckToolsInfo]] if DxCheckToolsInfo in target else []
    return [DefaultInfo(), OutputGroupInfo(**real_merged_output_groups(checked))] + tools

def _check_initializer(target, **kwargs):
    return kwargs | {"target": str(native.package_relative_label(target)).removeprefix("@@")}

def _checked_target(target):
    """Returns the target of a check for its private attribute, which passes no validations on, so a check builds only its results."""
    return Label("@@" + target)

def dx_check_rule(kind, check_aspect):
    """Makes the rule whose targets give the results of check_aspect on another target."""
    return rule(
        implementation = _check_impl,
        initializer = _check_initializer,
        doc = "Gives the " + kind + " results of a target. Building it runs nothing; its output groups hold the results.",
        attrs = {
            "owner": attr.string(doc = "The name of the target, in this package, that dx reports the results under.", mandatory = True),
            "target": attr.string(doc = "The label of the target to check.", mandatory = True),
            "_target": attr.label(aspects = [check_aspect], default = _checked_target),
        },
    )
