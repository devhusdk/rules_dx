"""Unit plus execution tests for docs site execution."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load(":render.bzl", "mdbook_chapters_error", "mdbook_index", "mdbook_index_text", "mdbook_manifest", "mdbook_page", "mdbook_page_list", "mdbook_route_error", "mdbook_section", "mdbook_summary_text")
load(":site.bzl", "site_api_name", "site_records_name", "site_summary_name")
load(":user/book.bzl", "USER_BOOK")

visibility("private")

_BOOK = [
    mdbook_index("rules_dx", "Intro."),
    mdbook_section("Quickstart"),
    mdbook_page("One", "docs/README.md", "//docs:README.md"),
    mdbook_section("CI"),
    mdbook_page("Two", "docs/github-ci.md", "//docs:github-ci.md"),
]

def _scope_tools_check(env, target):
    tools = target[OutputGroupInfo].dx_docs_tool_files.to_list()
    writers = [action.mnemonic for action in target.actions if action.outputs.to_list() == tools]
    asserts.equals(env, ["DxDocsMdbook"], writers, "mdBook is a file of the build, not a link into the repository Bazel may delete")

scope_tools_test = target_test(_scope_tools_check)

def site_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "the user book opens with the generated index page",
                USER_BOOK[0].kind,
                "index",
            ),
            expect_equal(
                "the user book routes every chapter to a Markdown page",
                mdbook_page_list(USER_BOOK)[0],
                [chapter.route for chapter in USER_BOOK if chapter.kind != "section"],
            ),
            expect_equal(
                "chapters route to Markdown pages and the index has no source",
                list(mdbook_page_list(_BOOK)),
                [
                    ["README.md", "docs/README.md", "docs/github-ci.md"],
                    [None, "//docs:README.md", "//docs:github-ci.md"],
                ],
            ),
            expect_equal(
                "each route maps to the one file its page names",
                mdbook_manifest(
                    ["README.md", "docs/README.md"],
                    [("//s:book_index.md", ["s/book_index.md"]), ("//docs:README.md", ["docs/README.md"])],
                ),
                ("README.md\ts/book_index.md\ndocs/README.md\tdocs/README.md\n", []),
            ),
            expect_equal(
                "a page that is not exactly one file is rejected instead of shifting later routes",
                mdbook_manifest(
                    ["a.md", "b.md", "c.md"],
                    [("//docs:two", ["docs/x.md", "docs/y.md"]), ("//docs:none", []), ("//docs:c.md", ["docs/c.md"])],
                ),
                (
                    "c.md\tdocs/c.md\n",
                    [
                        "docs_site: page //docs:two for route 'a.md' must be one file, not 2",
                        "docs_site: page //docs:none for route 'b.md' must be one file, not 0",
                    ],
                ),
            ),
            expect_equal(
                "routes and pages must pair up",
                mdbook_manifest(["a.md", "b.md"], [("//docs:a.md", ["docs/a.md"])]),
                ("", ["docs_site: 2 routes for 1 pages"]),
            ),
            expect_equal(
                "the generated summary opens every sidebar section",
                mdbook_summary_text(_BOOK),
                "# Summary\n\n- [rules_dx](README.md)\n# Quickstart\n- [One](docs/README.md)\n# CI\n- [Two](docs/github-ci.md)\n",
            ),
            expect_equal(
                "a nested page is indented under the previous top-level page",
                mdbook_summary_text([
                    mdbook_index("rules_dx", "Intro."),
                    mdbook_section("Commands"),
                    mdbook_page("Overview", "docs/README.md", "//docs:README.md"),
                    mdbook_page("One", "docs/one.md", "//docs:one.md", nested = True),
                    mdbook_page("Two", "docs/two.md", "//docs:two.md", nested = True),
                    mdbook_page("After", "docs/after.md", "//docs:after.md"),
                ]),
                "# Summary\n\n- [rules_dx](README.md)\n# Commands\n- [Overview](docs/README.md)\n    - [One](docs/one.md)\n    - [Two](docs/two.md)\n- [After](docs/after.md)\n",
            ),
            expect_equal(
                "the generated landing page names every top-level page of each section",
                mdbook_index_text(_BOOK + [
                    mdbook_page("Child", "docs/child.md", "//docs:child.md", nested = True),
                    mdbook_page("Three", "docs/three.md", "//docs:three.md"),
                ]),
                "# rules_dx\n\nIntro.\n\n- **Quickstart:** [One](docs/README.md)\n- **CI:** [Two](docs/github-ci.md), [Three](docs/three.md)\n",
            ),
            expect_equal(
                "an API title closes the summary with its own part",
                [
                    mdbook_summary_text(_BOOK).endswith("# API Reference\n"),
                    mdbook_summary_text(_BOOK, "API Reference").split("\n")[-3:],
                ],
                [
                    False,
                    ["- [Two](docs/github-ci.md)", "# API Reference", ""],
                ],
            ),
            expect_equal(
                "an API title adds the API index to the landing page",
                [
                    "(api.md)" in mdbook_index_text(_BOOK),
                    mdbook_index_text(_BOOK, "API Reference").split("\n")[-3:],
                ],
                [
                    False,
                    ["- **CI:** [Two](docs/github-ci.md)", "- [API Reference](api.md)", ""],
                ],
            ),
            expect_equal(
                "the user book has no invalid chapter",
                mdbook_chapters_error(USER_BOOK),
                [],
            ),
            expect_equal(
                "an empty book is rejected",
                mdbook_chapters_error([]),
                ["docs_site: the book has no chapters"],
            ),
            expect_equal(
                "a book must open with the index chapter",
                mdbook_chapters_error([
                    mdbook_page("Guide", "guide.md", "//docs:README.md"),
                ]),
                [
                    "docs_site: the book must open with the generated index chapter",
                    "docs_site: the book has no sidebar sections",
                ],
            ),
            expect_equal(
                "a repeated route is rejected",
                mdbook_chapters_error([
                    mdbook_index("rules_dx", "Intro."),
                    mdbook_section("Quickstart"),
                    mdbook_page("One", "docs/README.md", "//docs:README.md"),
                    mdbook_page("Two", "docs/README.md", "//docs:github-ci.md"),
                ]),
                ["docs_site: route 'docs/README.md' is declared twice, by One and Two"],
            ),
            expect_equal(
                "a nested page needs a top-level page before it in its own section",
                mdbook_chapters_error([
                    mdbook_index("rules_dx", "Intro."),
                    mdbook_page("Before", "docs/before.md", "//docs:before.md", nested = True),
                    mdbook_section("Start"),
                    mdbook_page("One", "docs/one.md", "//docs:one.md"),
                    mdbook_page("Child", "docs/child.md", "//docs:child.md", nested = True),
                    mdbook_section("Commands"),
                    mdbook_page("Orphan", "docs/orphan.md", "//docs:orphan.md", nested = True),
                ]),
                [
                    "docs_site: nested route 'docs/before.md' has no top-level page before it in its section",
                    "docs_site: nested route 'docs/orphan.md' has no top-level page before it in its section",
                ],
            ),
            expect_equal(
                "a section without a page is rejected",
                mdbook_chapters_error([
                    mdbook_index("rules_dx", "Intro."),
                    mdbook_section("Quickstart"),
                    mdbook_section("CI"),
                    mdbook_page("One", "docs/README.md", "//docs:README.md"),
                ]),
                ["docs_site: sidebar section 'Quickstart' holds no page"],
            ),
            expect_equal(
                "a trailing section without a page is rejected",
                mdbook_chapters_error([
                    mdbook_index("rules_dx", "Intro."),
                    mdbook_section("Quickstart"),
                    mdbook_page("One", "docs/README.md", "//docs:README.md"),
                    mdbook_section("Empty"),
                ]),
                ["docs_site: sidebar section 'Empty' holds no page"],
            ),
            expect_equal(
                "a book opening with a section must still open with the index",
                mdbook_chapters_error([
                    mdbook_section("Quickstart"),
                    mdbook_page("One", "docs/README.md", "//docs:README.md"),
                ]),
                ["docs_site: the book must open with the generated index chapter"],
            ),
            expect_equal(
                "routes must be relative Markdown pages inside the book",
                [
                    mdbook_route_error("docs/README.md"),
                    mdbook_route_error("guide.txt"),
                    mdbook_route_error("/docs/README.md"),
                    mdbook_route_error("docs\\README.md"),
                    mdbook_route_error("../escape.md"),
                    mdbook_route_error("docs//README.md"),
                    mdbook_route_error(""),
                ],
                [
                    "",
                    "docs_site: route 'guide.txt' is not a Markdown page",
                    "docs_site: route '/docs/README.md' is not a relative clean path",
                    "docs_site: route 'docs\\README.md' is not a relative clean path",
                    "docs_site: route '../escape.md' has an empty or relative segment",
                    "docs_site: route 'docs//README.md' has an empty or relative segment",
                    "docs_site: a source route is empty",
                ],
            ),
            expect_equal(
                "aggregate outputs name SUMMARY plus API plus records",
                [site_summary_name("demo"), site_api_name("demo"), site_records_name("demo")],
                ["demo_SUMMARY.md", "demo_api.md", "demo_search_records.json"],
            ),
        ],
    )

def site_file_tests(name, summary, api, records):
    starlark_test(
        name = name,
        mode = "execution",
        file_checks = {
            summary: "- [API](api.md)\n    - [docs_fixture::Circle](api/rust/docs_fixture/Circle.md)\n",
            api: "# API Reference\n\n## Rust crate `docs_fixture`\n",
            records: "\"title\": \"docs_fixture::add\"",
        },
    )

def site_user_file_tests(name, summary, index):
    starlark_test(
        name = name,
        mode = "execution",
        file_checks = {
            summary: "# API reference\n",
            index: "# rules_dx\n- [API reference](api.md)\n",
        },
    )
