"""Real-result cases for prose and document tools."""

load(":real_result_case_kinds.bzl", "split_case", "split_clean_case")

visibility("private")

DOCS_CASES = [
    {
        "name": "real_result_vale_asciidoc_dirty",
        "target": "//core/quality/testdata/prose_dirty:asciidoc",
        "config": "default",
        "tool": "vale",
        "capability": "lint",
        "class": "asciidoc",
        "contains": ["dirty.adoc", "Remove 'TODO' markers"],
        "absent": ["Fatal error"],
    },
    {
        "name": "real_result_docstrfmt_rst_dirty",
        "target": "//core/quality/testdata/prose_dirty:rst",
        "config": "default",
        "tool": "docstrfmt",
        "capability": "format",
        "class": "rst",
        "contains": ["dirty.rst"],
        "absent": ["Fatal error"],
    },
    split_case("asciidoctor", "lint", "asciidoc", "clean", "//core/quality/tests/fixtures/consumer_policy:clean_asciidoc", "core/quality/tests/fixtures/consumer_policy/asciidoc_module/guide.adoc", "section title out of sequence", config = "default"),
    split_case("asciidoctor", "lint", "asciidoc", "dirty", "//core/quality/testdata/prose_dirty:asciidoc", "core/quality/testdata/prose_dirty/dirty.adoc", "section title out of sequence", config = "default"),
    split_case("lychee", "lint", "markdown", "android_readme_clean", "//android:markdown_files", "android/README.md", "File not found", config = "default"),
    split_case("lychee", "lint", "asciidoc", "asciidoc_dirty", "//asciidoc/tests/conformance:tools_dirty", "asciidoc/tests/conformance/tools_dirty.adoc", "file:///dx-missing/page.html", config = "default"),
    split_case("lychee", "lint", "markdown", "deploy_readme_clean", "//deploy:markdown_files", "deploy/README.md", "File not found", config = "default"),
    split_case("lychee", "lint", "rst", "rst_dirty", "//rst/tests/conformance:tools_dirty", "rst/tests/conformance/tools_dirty.rst", "file:///dx-missing/page.html", config = "default"),
    split_case("lychee", "lint", "html", "html_site_root_clean", "//core/quality/testdata/html_links:site_root", "core/quality/testdata/html_links/site/index.html", "style.css", config = "default"),
    split_case("lychee", "lint", "html", "html_root_dir_clean", "//core/quality/testdata/html_links:root_dir", "core/quality/testdata/html_links/site/index.html", "style.css", config = "default"),
    split_case("lychee", "lint", "html", "html_no_root", "//core/quality/testdata/html_links:no_root", "core/quality/testdata/html_links/site/index.html", "/style.css: not checked", config = "default"),
    split_case("lychee", "lint", "html", "html_dirty", "//core/quality/testdata/html_links:broken", "core/quality/testdata/html_links/broken.html", "gone.html", config = "default"),
    split_case("lychee", "lint", "mdx", "mdx_clean", "//core/quality/testdata/mdx_links:site_root", "core/quality/testdata/mdx_links/site/guide.mdx", "notes.txt", config = "default"),
    split_case("lychee", "lint", "mdx", "mdx_no_root", "//core/quality/testdata/mdx_links:no_root", "core/quality/testdata/mdx_links/site/guide.mdx", "/notes.txt: not checked", config = "default"),
    split_clean_case("typstyle", "typst", "//core/quality/tests/fixtures/consumer_policy:clean_typst", ["main.typ", "helpers.typ"]),
    split_case("tinymist", "lint", "typst", "clean", "//core/quality/testdata/split_sources:typst_clean", "core/quality/testdata/split_sources/clean.typ", "unknown_name", config = "default"),
    split_case("tinymist", "lint", "typst", "dirty", "//core/quality/testdata/split_sources:typst_dirty", "core/quality/testdata/split_sources/dirty.typ", "unknown_name", config = "default"),
    split_case("tinymist", "lint", "typst", "today_clean", "//core/quality/testdata/split_sources:typst_today", "core/quality/testdata/split_sources/today.typ", "assertion failed", config = "default"),
    split_case("latexindent", "format", "latex", "clean", "//core/quality/testdata/split_sources:latex_clean", "core/quality/testdata/split_sources/clean.tex", "file is not formatted", config = "default"),
    split_case("latexindent", "format", "latex", "unformatted", "//core/quality/testdata/split_sources:latex_unformatted", "core/quality/testdata/split_sources/unformatted.tex", "file is not formatted", config = "default"),
    split_case("chktex", "lint", "latex", "clean", "//core/quality/testdata/split_sources:latex_clean", "core/quality/testdata/split_sources/clean.tex", "Non-breaking space", config = "default"),
    split_case("chktex", "lint", "latex", "dirty", "//core/quality/testdata/split_sources:latex_dirty", "core/quality/testdata/split_sources/dirty.tex", "Non-breaking space", config = "default"),
    split_case("djlint", "lint", "html_template", "clean", "//core/quality/testdata/split_sources:html_template_clean", "core/quality/testdata/split_sources/clean.jinja", "H013", config = "default"),
    split_case("djlint", "lint", "html_template", "dirty", "//core/quality/testdata/split_sources:html_template_dirty", "core/quality/testdata/split_sources/dirty.jinja", "H013", config = "default"),
    split_case("djlint", "format", "html_template", "unformatted", "//core/quality/testdata/split_sources:html_template_unformatted", "core/quality/testdata/split_sources/unformatted.jinja", "file is not formatted", config = "default"),
    split_case("vale", "lint", "markdown", "markdown_marker", "//core/quality/testdata/file_libraries:markdown_marker", "core/quality/testdata/file_libraries/marker.md", "Remove the 'TODO' marker", config = "default"),
    split_case("markdown_check", "lint", "markdown", "clean", "//core/quality/testdata:fixture_real_markdown", "core/quality/testdata/real_clean.md", "multiple H1 headings", config = "default"),
    split_case("markdown_check", "lint", "markdown", "dirty", "//core/quality/testdata:fixture_real_markdown_dirty", "core/quality/testdata/real_dirty.md", "multiple H1 headings", config = "default"),
]
