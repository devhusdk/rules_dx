"""Rule factory for analysis subjects that observe the dx_results of chosen real aspects."""

load("//core:canonical.bzl", "strip_canonical")
load("//core/private/testing:providers.bzl", "DxSubjectInfo")
load("//core/quality:sources.bzl", "QualitySourcesInfo")

visibility(["//core/..."])

def _real_aspect_subject_impl(ctx):
    target = ctx.attr.target
    dx_files = []
    if OutputGroupInfo in target:
        groups = target[OutputGroupInfo]
        if "dx_results" in groups:
            dx_files = sorted(
                groups["dx_results"].to_list(),
                key = lambda f: f.basename,
            )
    basenames = [f.basename for f in dx_files]
    return [
        DefaultInfo(files = depset([])),
        OutputGroupInfo(dx_results = depset(dx_files)),
        DxSubjectInfo(fields = {
            "dx_count": str(len(basenames)),
            "dx_results": ",".join(basenames) if len(basenames) > 0 else "(none)",
            "has_quality_sources": str(QualitySourcesInfo in target),
            "label": strip_canonical(str(target.label)),
        }),
    ]

def real_subject_rule(aspects):
    """Returns a subject rule that applies aspects to its target and exposes their dx_results."""
    return rule(
        implementation = _real_aspect_subject_impl,
        attrs = {
            "target": attr.label(
                aspects = aspects,
                mandatory = True,
            ),
        },
    )
