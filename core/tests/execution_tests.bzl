"""Execution tests over runfiles fixtures."""

load("//core/testing:defs.bzl", "coverage_subject_settings", "expect_contains", "expect_equal", "expect_false", "expect_match", "expect_true", "starlark_test")

visibility("private")

def fixture_execution_tests(name):
    starlark_test(
        name = name,
        mode = "execution",
        checks = [
            expect_equal("record encoding is deterministic", expect_equal("x", 1, 2), "{\"actual\":1,\"expected\":2,\"kind\":\"equal\",\"name\":\"x\"}"),
            expect_equal("a passing membership record drops the haystack", expect_contains("x", "abc", "b"), "{\"kind\":\"contains\",\"name\":\"x\",\"needle\":\"b\",\"passed\":true}"),
            expect_equal("a failing membership record keeps the haystack", expect_contains("x", "abc", "z"), "{\"haystack\":\"abc\",\"kind\":\"contains\",\"name\":\"x\",\"needle\":\"z\",\"passed\":false}"),
            expect_equal("multiline value", "first\nsecond", "first\nsecond"),
            expect_equal("quoted value", "say \"hi\" `now` $HOME \\ done", "say \"hi\" `now` $HOME \\ done"),
            expect_equal("name with \"quotes\" and $dollar", 1, 1),
            expect_true("one equals one", 1 == 1),
            expect_false("one equals two", 1 == 2),
            expect_contains("string contains word", "hello world", "o w"),
            expect_contains("list contains element", [1, 2, 3], 2),
            expect_contains("dict contains key", {"a": 1}, "a"),
            expect_match("match substring", {"a": 1}, "a"),
            expect_equal("coverage settings keep features", "//command_line_option:features" in coverage_subject_settings(), False),
            expect_equal("coverage settings share one filter", coverage_subject_settings()["//command_line_option:instrumentation_filter"], "^//"),
            expect_equal("coverage settings turn coverage on", coverage_subject_settings()["//command_line_option:collect_code_coverage"], True),
        ],
        file_blocks = {
            ":answer_fixture.txt": ["answer=42\nnote \"quoted\" $HOME `tap` \\ done\n"],
        },
        file_checks = {
            ":answer_fixture.txt": "answer=42\nnote \"quoted\" $HOME `tap` \\ done",
            ":shape_fixture.txt": "shape=circle",
            ":spaced name.txt": "spaced needle here",
        },
    )
