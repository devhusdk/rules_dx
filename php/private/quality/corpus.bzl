"""Source corpus targets for the quality aspects."""

load("//core/quality:sources.bzl", "quality_sources_info")

visibility(["//php/private/coverage", "//php/private/tools", "//php/private/tools/lock", "//php/tests", "//php/tests/bench", "//php/tests/conformance", "//php/tests/fixtures/composer", "//php/tests/fixtures/hello", "//php/tests/fixtures/runfiles", "//php/tests/negative"])

_CLASSES = {
    "markdown": [".md"],
    "starlark": [".bzl", ".bazel"],
    "toml": [".toml"],
}

def _php_corpus_impl(ctx):
    classes = {class_id: getattr(ctx.files, class_id + "_srcs") for class_id in _CLASSES}
    return [
        DefaultInfo(files = depset(ctx.files.markdown_srcs + ctx.files.starlark_srcs + ctx.files.toml_srcs)),
        quality_sources_info(classes, str(ctx.label)),
    ]

php_corpus = rule(
    implementation = _php_corpus_impl,
    doc = "Carries php source files for the quality aspects.",
    attrs = {
        class_id + "_srcs": attr.label_list(allow_files = extensions, default = [])
        for class_id, extensions in _CLASSES.items()
    } | {"markdown_siblings": attr.label_list(allow_files = True, default = [])},
)
