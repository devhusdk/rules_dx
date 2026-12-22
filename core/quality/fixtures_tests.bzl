"""Unit tests for source-fixture shape."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":fixtures.bzl", "converter_attrs", "fixture_class_error", "markdown_sibling_error")

visibility(["//core/quality/tests"])

def _sibling(short_path, is_source = True):
    return struct(short_path = short_path, is_source = is_source)

def fixtures_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "every taxonomy file class has a fixture attribute or an exemption",
                fixture_class_error(),
                "",
            ),
            expect_equal(
                "markdown_sibling_error rejects siblings without markdown sources",
                markdown_sibling_error(
                    "//q:corpus_markdown",
                    [_sibling("q/doc.proto"), _sibling("q/ir/src/lib.rs")],
                    [],
                ),
                "real_source_target (//q:corpus_markdown): markdown_siblings " +
                "needs markdown_srcs; siblings are link targets for checked " +
                "markdown, never sources",
            ),
            expect_equal(
                "markdown_sibling_error accepts siblings beside markdown sources",
                markdown_sibling_error(
                    "//q:corpus_markdown",
                    [_sibling("q/README.md")],
                    ["README.md"],
                ),
                "",
            ),
            expect_equal(
                "markdown_sibling_error rejects generated siblings",
                markdown_sibling_error(
                    "//q:corpus_markdown",
                    [_sibling("q/README.md"), _sibling("q/matrix.md", is_source = False)],
                    ["README.md"],
                ),
                "real_source_target (//q:corpus_markdown): markdown_siblings " +
                "holds generated files, which are missing when the source is " +
                "read on GitHub; link to the page's site URL instead of " +
                "q/matrix.md",
            ),
            expect_equal(
                "markdown_sibling_error accepts markdown sources alone",
                markdown_sibling_error("//q:corpus_markdown", [], ["README.md"]),
                "",
            ),
            expect_equal(
                "markdown_sibling_error accepts a target with neither",
                markdown_sibling_error("//q:corpus_starlark", [], []),
                "",
            ),
            expect_equal(
                "converter_attrs adds no converter without rst or asciidoc sources",
                converter_attrs({"rust_srcs": ["lib.rs"]}),
                {},
            ),
            expect_equal(
                "converter_attrs adds rst2html for rst sources",
                converter_attrs({"rst_srcs": ["a.rst"]}).keys(),
                ["rst2html"],
            ),
            expect_equal(
                "converter_attrs adds asciidoctor for asciidoc sources",
                converter_attrs({"asciidoc_srcs": ["a.adoc"]}).keys(),
                ["asciidoctor"],
            ),
            expect_equal(
                "converter_attrs honours a converter turned off",
                converter_attrs({"rst_converter": False, "rst_srcs": ["a.rst"]}),
                {},
            ),
            expect_equal(
                "converter_attrs adds a converter for selected sources",
                converter_attrs({"rst_srcs": select({"//conditions:default": []})}).keys(),
                ["rst2html"],
            ),
        ],
    )
