"""Builds the subject of an analysis test for one platform without moving the test itself."""

load("//core:platform.bzl", "platform_transition")

visibility(["//core/..."])

def platform_subject_rule(aspects = [], providers = []):
    """Returns a rule that builds its target for its platform and forwards the listed providers.

    Args:
      aspects: Aspects applied to the target.
      providers: Providers of the target the rule forwards.

    Returns:
      The rule.
    """

    def _impl(ctx):
        target = ctx.attr.target[0]
        return [DefaultInfo(files = target[DefaultInfo].files)] + [target[provider] for provider in providers if provider in target]

    return rule(
        implementation = _impl,
        doc = "Builds the target for one platform.",
        attrs = {
            "platform": attr.label(doc = "Platform the target is built for.", mandatory = True, providers = [platform_common.PlatformInfo]),
            "target": attr.label(doc = "Target built for the platform.", mandatory = True, cfg = platform_transition, aspects = aspects),
        },
    )
