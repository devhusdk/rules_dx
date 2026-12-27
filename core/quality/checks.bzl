"""Rules that run the quality checks of one target, for the languages to declare next to it."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core:platform.bzl", "check_platform_transition")
load("//core/quality:real_core.bzl", "DxCheckToolsInfo", "real_make_bundle_aspect", "real_member_of_classes", "real_merged_output_groups")
load("//core/quality:sources.bzl", "single_target")

visibility(["//core/...", "//deploy/...", "//tools/coverage/..."] + ["//" + lang + "/..." for lang in LANGS])

_KINDS = ["format", "lint", "typecheck"]

def dx_check_aspect(kind, members, specs):
    """Builds the aspect that runs one kind of check with the tools of the members, and fails for a tool they lack. specs, the source specs of the checked rules, leaves out each tool that runs on none of their classes, so a check neither fetches nor builds it."""
    classes = [spec[0] for spec in specs]
    return real_make_bundle_aspect(kind, [real_member_of_classes(member, kind, classes) for member in members], require_tools = True)

def dx_check_aspects(members, classes):
    """Builds the check aspect of each kind, format, lint and typecheck in that order, with the tools of the members that run on one of the file classes."""
    specs = [(class_id,) for class_id in classes]
    return [dx_check_aspect(kind, members, specs) for kind in _KINDS]

def _check_impl(ctx):
    target = single_target(ctx.attr._target)
    checked = [target[OutputGroupInfo]] if OutputGroupInfo in target else []
    tools = [target[DxCheckToolsInfo]] if DxCheckToolsInfo in target else []
    return [DefaultInfo(), OutputGroupInfo(**real_merged_output_groups(checked))] + tools

def _check_initializer(target, **kwargs):
    return kwargs | {"target": str(native.package_relative_label(target)).removeprefix("@@")}

def _moved_check_initializer(**kwargs):
    """Drops the limits of the owner, which only check_platform_transition reads: a limit named twice on a platform that the target leaves is an error."""
    return _check_initializer(**kwargs) | {"owner_compatible_with": None}

def _checked_target(target):
    """Returns the target of a check for its private attribute, which passes no validations on, so a check builds only its results."""
    return Label("@@" + target)

def dx_check_rule(kind, check_aspect, target_cfg = None, extra_attrs = {}):
    """Makes the rule whose targets give the results of check_aspect on another target, which target_cfg, a transition, configures from extra_attrs. By default a Mac checks an iOS-only target for the iOS simulator."""
    return rule(
        implementation = _check_impl,
        initializer = _moved_check_initializer if target_cfg else _check_initializer,
        doc = "Gives the " + kind + " results of a target. Building it runs nothing; its output groups hold the results.",
        attrs = extra_attrs | {
            "owner": attr.string(doc = "The name of the target, in this package, that dx reports the results under.", mandatory = True),
            "owner_compatible_with": attr.label_list(doc = "The target_compatible_with of the owner."),
            "target": attr.string(doc = "The label of the target to check.", mandatory = True),
            "_target": attr.label(aspects = [check_aspect], cfg = target_cfg or check_platform_transition, default = _checked_target),
        },
    )

def dx_check_rules(check_aspects, target_cfg = None):
    """Makes the check rule of each aspect that dx_check_aspects built, in the same order. target_cfg is the one of dx_check_rule."""
    return [dx_check_rule(kind, check_aspect, target_cfg) for kind, check_aspect in zip(_KINDS, check_aspects)]
