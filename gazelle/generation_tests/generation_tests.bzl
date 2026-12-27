"""Tests of the file targets that testdata_files declares."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//gazelle:generation.bzl", "testdata_files")

visibility("private")

def _declared(prefix):
    """Returns the sources of each target whose name starts with prefix, keyed by the rest of the name."""
    return {
        name.removeprefix(prefix): sorted([src.removeprefix(":") for src in rule["srcs"]])
        for name, rule in native.existing_rules().items()
        if name.startswith(prefix) and "srcs" in rule
    }

def testdata_files_test(name):
    """Tests which target holds each file of testdata."""
    files = name + "_files"
    testdata_files(
        name = files,
        broken = ["testdata/broken.json"],
        by_content = {"shell": ["testdata/run"]},
        dir = "testdata",
    )
    starlark_test(
        name = name,
        checks = [
            expect_equal(
                "each file has the target of its kind, and lock files and files of no kind have none",
                _declared(files + "_"),
                {
                    "broken": ["testdata/broken.json"],
                    "html_template": ["testdata/mail.html.j2"],
                    "json": ["testdata/sub/clean.json"],
                    "programs": ["testdata/sub/main.go"],
                    "shell": ["testdata/run"],
                    "yaml": ["testdata/clean.yaml"],
                },
            ),
            expect_equal(
                "no check reads a broken file",
                sorted(native.existing_rule(files + "_broken")["tags"]),
                ["negative-fixture", "no-format", "no-lint", "no-typecheck"],
            ),
            expect_equal(
                "no check reads a program that Gazelle takes as input",
                sorted(native.existing_rule(files + "_programs")["tags"]),
                ["negative-fixture", "no-format", "no-lint", "no-typecheck"],
            ),
        ],
        mode = "unit",
    )
