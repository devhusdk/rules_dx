"""Shared main inference tests."""

load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates", "dx_main_rejection", "dx_srcs_rejection", "dx_srcs_with")
load("//core:fuzz.bzl", "dx_fuzz_attr_rejection", "dx_fuzz_kind_rejection")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//java/private:jazzer.bzl", "jazzer_target_class_rejection")

visibility("private")

def _checks():
    candidates = dx_main_candidates("x/tool", ".dart", ["bin"])
    return [
        expect_equal("candidates use the name stem then each dir", candidates, ["tool.dart", "bin/tool.dart"]),
        expect_equal("no dirs gives the stem only", dx_main_candidates("tool", ".pl"), ["tool.pl"]),
        expect_equal("explicit main wins", dx_infer_main("k", "tool", "m.dart", ["tool.dart"], candidates), "m.dart"),
        expect_equal("inferred by name", dx_infer_main("k", "tool", None, ["tool.dart", "x.dart"], candidates), "tool.dart"),
        expect_equal("inferred by dir", dx_infer_main("k", "tool", None, ["bin/tool.dart", "x.dart"], candidates), "bin/tool.dart"),
        expect_equal("inferred from the single src", dx_infer_main("k", "tool", None, ["other.dart"], candidates), "other.dart"),
        expect_equal("inferred with a leading colon", dx_infer_main("k", "tool", None, [":tool.dart", "x.dart"], candidates), ":tool.dart"),
        expect_equal("inferred with a leading colon by dir", dx_infer_main("k", "tool", None, [":bin/tool.dart", "x.dart"], candidates), ":bin/tool.dart"),
        expect_equal("inferred from srcs only with a leading colon", dx_infer_main("k", "b", None, [":b.mts", "util.ts"], ["b.ts", "b.mts"], srcs_only = True), ":b.mts"),
        expect_equal("inferred below any directory", dx_infer_main("k", "tool", None, ["sub/tool.dart", "x.dart"], candidates), "sub/tool.dart"),
        expect_equal("a name that only ends alike is no match", dx_infer_main("k", "tool", None, ["mytool.dart", "sub/tool.dart"], candidates), "sub/tool.dart"),
        expect_equal("the package's own file wins over one below a directory", dx_infer_main("k", "tool", None, ["sub/tool.dart", "tool.dart"], candidates), "tool.dart"),
        expect_equal("a file on disk wins over one below a directory", dx_infer_main("k", "x", None, ["sub/entry_tests.bzl", "x.bzl"], ["entry_tests.bzl"]), "entry_tests.bzl"),
        expect_equal("inferred from a Label", str(dx_infer_main("k", "x", None, [Label(":entry_tests.bzl"), "x.bzl"], ["entry_tests.bzl"], srcs_only = True)), str(Label(":entry_tests.bzl"))),
        expect_equal("inferred from a label of another package", dx_infer_main("k", "tool", None, ["//other:tool.dart", "x.dart"], candidates), "//other:tool.dart"),
        expect_equal("own_files skips a label of another package", dx_infer_main("k", "tool", None, ["//other:tool.dart", "@repo//other:sub/tool.dart", "sub/tool.dart"], candidates, own_files = True), "sub/tool.dart"),
        expect_equal("a file on disk outside srcs is found", dx_infer_main("k", "x", None, ["other.dart"], ["entry_tests.bzl"]), "entry_tests.bzl"),
        expect_equal("srcs_only skips a file on disk outside srcs", dx_infer_main("k", "x", None, ["other.dart"], ["entry_tests.bzl"], srcs_only = True), "other.dart"),
        expect_equal("select srcs fall back to the file on disk", dx_infer_main("k", "x", None, select({"//conditions:default": ["other.dart"]}), ["entry_tests.bzl"]), "entry_tests.bzl"),
        expect_equal("a missing main names the target and what to add", dx_main_rejection("k", "x/tool", candidates), "k //core/tests:x/tool has no main; add tool.dart or bin/tool.dart or set main."),
        expect_equal("no srcs is rejected with the target", dx_srcs_rejection("k", "tool", None), "k //core/tests:tool needs srcs."),
        expect_equal("empty srcs are rejected with the target", dx_srcs_rejection("k", "tool", []), "k //core/tests:tool needs srcs."),
        expect_equal(
            "the Go and Elixir tests, fuzz tests and benches name themselves",
            [dx_srcs_rejection(kind, "t", None) for kind in ["go_test", "go_fuzz_test", "go_bench", "elixir_test", "elixir_bench"]],
            [
                "go_test //core/tests:t needs srcs.",
                "go_fuzz_test //core/tests:t needs srcs.",
                "go_bench //core/tests:t needs srcs.",
                "elixir_test //core/tests:t needs srcs.",
                "elixir_bench //core/tests:t needs srcs.",
            ],
        ),
        expect_equal(
            "a fuzz target cannot be a test rule",
            [dx_fuzz_kind_rejection("t", kind) for kind in ["_go_fuzz_forward_test", "alias", "_go_test_program_forward"]],
            ["t: a fuzz target cannot be a test rule, or `bazel test` would run it. Declare it with an executable rule.", None, None],
        ),
        expect_equal(
            "a fuzz target takes no test attributes",
            [dx_fuzz_attr_rejection("t", attrs) for attrs in [{"size": "small"}, {"shard_count": 2, "timeout": "long"}, {"env": {}}]],
            [
                "t: a fuzz target is not a test, so it takes no size. Remove it.",
                "t: a fuzz target is not a test, so it takes no shard_count, timeout. Remove them.",
                None,
            ],
        ),
        expect_equal("a Java fuzz test without a class is rejected with the target", jazzer_target_class_rejection("java_fuzz_test", "t", "pkg"), "java_fuzz_test //pkg:t needs target_class."),
        expect_equal("srcs are accepted", dx_srcs_rejection("k", "tool", ["a.dart"]), None),
        expect_equal("select srcs are accepted", dx_srcs_rejection("k", "tool", select({"//conditions:default": []})), None),
        expect_equal("main is owned first and once", dx_entry_quality_srcs("a.pl", ["b.pl", "a.pl"]), ["a.pl", "b.pl"]),
        expect_equal("main with a colon is owned once", dx_entry_quality_srcs(":a.pl", ["b.pl", "a.pl"]), [":a.pl", "b.pl"]),
        expect_equal("external main is skipped", dx_entry_quality_srcs("@gems//:rspec", ["a.rb"]), ["a.rb"]),
        expect_equal("label main is skipped", dx_entry_quality_srcs("//pkg:runner", None), []),
        expect_equal("select main is skipped", dx_entry_quality_srcs(select({"//conditions:default": "a.rb"}), ["b.rb"]), ["b.rb"]),
        expect_equal("extra comes last without repeats", dx_entry_quality_srcs("a.php", ["b.php"], ["b.php", "c.php"]), ["a.php", "b.php", "c.php"]),
        expect_equal("extra with a select comes last", str(dx_entry_quality_srcs("a.zig", ["b.zig"], ["a.c"] + select({"//conditions:default": ["b.c"]}))), str(["a.zig", "b.zig"] + (["a.c"] + select({"//conditions:default": ["b.c"]})))),
        expect_equal("no main and no srcs is empty", dx_entry_quality_srcs(None, None), []),
        expect_equal("main is not added next to select srcs", str(dx_entry_quality_srcs("a.pl", select({"//conditions:default": ["a.pl"]}))), str(select({"//conditions:default": ["a.pl"]}))),
        expect_equal("extra is added to select srcs", str(dx_entry_quality_srcs(None, select({"//conditions:default": ["a.php"]}), ["b.php"])), str(select({"//conditions:default": ["a.php"]}) + ["b.php"])),
        expect_equal("a missing main is added to srcs", dx_srcs_with(["b.rb"], "a.rb"), ["b.rb", "a.rb"]),
        expect_equal("a listed main is not repeated", dx_srcs_with(["a.rb"], "a.rb"), ["a.rb"]),
        expect_equal("no srcs becomes the main", dx_srcs_with(None, "a.rb"), ["a.rb"]),
        expect_equal("select srcs keep their own main", str(dx_srcs_with(select({"//conditions:default": ["a.rb"]}), "a.rb")), str(select({"//conditions:default": ["a.rb"]}))),
    ]

entry_tests = load_tests(_checks)
