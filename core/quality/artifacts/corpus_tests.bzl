"""Coverage proofs for the owned generated metadata corpus."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//core/quality/testdata:all_languages.bzl", "real_format_aspect", "real_lint_aspect")

visibility(["//core/quality/artifacts/tests"])

def _corpus_coverage_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    direct_sources = target[QualitySourcesInfo].direct_sources
    asserts.true(
        env,
        "starlark" in direct_sources,
        "corpus target publishes no starlark sources",
    )
    covered = sorted([f.short_path for f in direct_sources["starlark"].to_list()])
    asserts.equals(
        env,
        covered,
        sorted([
            f.short_path
            for f in ctx.files.owned
            if f.basename == "BUILD.bazel" or f.extension == "bzl"
        ]),
        "quality source set must hold every owned Starlark file",
    )
    return analysistest.end(env)

_corpus_coverage_test = analysistest.make(
    _corpus_coverage_impl,
    extra_target_under_test_aspects = [
        real_format_aspect,
        real_lint_aspect,
    ],
    attrs = {
        "owned": attr.label_list(allow_files = True),
    },
)

def corpus_coverage_test(name, subject, owned, **kwargs):
    """Instantiates the proof that the subject checks every Starlark file in owned."""
    kwargs.setdefault("size", "small")
    _corpus_coverage_test(
        name = name,
        owned = owned,
        target_under_test = subject,
        **kwargs
    )
