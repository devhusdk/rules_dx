"""Analysis subjects observing the real typecheck and Rust lint dx_results."""

load("//core:canonical.bzl", "strip_canonical")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load(
    "//core/quality/testdata:all_languages.bzl",
    "real_erlang_typecheck_aspect",
    "real_go_typecheck_aspect",
    "real_js_typecheck_aspect",
    "real_julia_typecheck_aspect",
    "real_lua_typecheck_aspect",
    "real_php_typecheck_aspect",
    "real_python_typecheck_aspect",
    "real_ruby_typecheck_aspect",
    "real_rust_lint_aspect",
    "real_rust_typecheck_aspect",
    "real_typecheck_aspect",
)
load("//core/testing:providers.bzl", "DxSubjectInfo")

visibility("private")

def _label_text(label):
    return strip_canonical(str(label))

def _real_typecheck_subject_impl(ctx):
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
            "label": _label_text(ctx.attr.target.label),
        }),
    ]

def _subject_rule(aspects):
    return rule(
        implementation = _real_typecheck_subject_impl,
        attrs = {
            "target": attr.label(
                aspects = aspects,
                mandatory = True,
            ),
        },
    )

real_typecheck_subject = _subject_rule([real_typecheck_aspect, real_rust_typecheck_aspect, real_erlang_typecheck_aspect, real_go_typecheck_aspect, real_js_typecheck_aspect, real_php_typecheck_aspect, real_python_typecheck_aspect, real_julia_typecheck_aspect, real_lua_typecheck_aspect, real_ruby_typecheck_aspect])

real_rust_lint_subject = _subject_rule([real_rust_lint_aspect])
