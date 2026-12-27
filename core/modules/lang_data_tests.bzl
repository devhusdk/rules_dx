"""Unit tests for the data of @dx_langs."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":lang_data.bzl", "cc_langs", "core_families", "core_families_error", "lock_files", "names_error", "starlark_langs", "with_defaults")

visibility("private")

_ROW = {"bzl": "core/quality:families/core.bzl", "classes": ["x"], "family": "x"}

def _rows_error(*rows):
    return core_families_error({"quality": rows})

def lang_data_tests(name):
    """Declares the unit tests of lang_data.bzl."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "a_manifest_without_an_exception_gets_the_defaults",
                with_defaults({
                    "docs": {},
                    "name": "qt",
                    "quality": {"capabilities": ["lint"], "family": "qml", "file_extensions": [".qml"]},
                }),
                {
                    "docs": {"aspects": ["real_qt_docs_aspect"]},
                    "name": "qt",
                    "quality": {
                        "aspects": {"lint": ["real_qml_lint_aspect"]},
                        "classes": ["qml"],
                        "family": "qml",
                        "file_extensions": [".qml"],
                    },
                },
            ),
            expect_equal(
                "a_manifest_keeps_its_exceptions",
                with_defaults({
                    "docs": {"aspects": []},
                    "name": "cc",
                    "quality": {
                        "aspects": {"lint": ["real_c_lint_aspect"]},
                        "capabilities": ["format", "lint"],
                        "classes": [],
                        "file_extensions": [".c", ".m"],
                    },
                }),
                {
                    "docs": {"aspects": []},
                    "name": "cc",
                    "quality": {
                        "aspects": {"format": ["real_cc_format_aspect"], "lint": ["real_c_lint_aspect"]},
                        "classes": [],
                        "file_extensions": [".c", ".m"],
                    },
                },
            ),
            expect_equal("a_manifest_without_quality_or_docs_is_kept", with_defaults({"name": "bare"}), {"name": "bare"}),
            expect_equal("two_names_differ", names_error({"a": {"name": "a"}, "b": {"name": "b"}}), ""),
            expect_equal("a_name_used_twice", names_error({"a": {"name": "py"}, "b": {"name": "py"}}), "lang.json name py is used twice"),
            expect_equal(
                "langs_are_keyed_by_name_with_the_keys_starlark_reads",
                starlark_langs({"dir": {"$schema": "s", "depcheck": "python", "name": "py", "platforms": ["linux_x86_64"], "rule_files": ["@r//:py.bzl"], "title": "Py"}}),
                {"py": {"platforms": ["linux_x86_64"], "rule_files": ["@r//:py.bzl"], "title": "Py"}},
            ),
            expect_equal(
                "a_language_needs_cc_only_when_its_manifest_says_so",
                cc_langs({"dir": {"name": "c", "setup": {"cc_toolchains": True}}, "go": {"name": "go", "setup": {}}, "java": {"name": "java"}}),
                {"c": True, "go": False, "java": False},
            ),
            expect_equal(
                "lock_files_come_from_hubs_and_both_lock_keys",
                lock_files({
                    "bare": {"name": "bare"},
                    "ml": {
                        "lockfiles": ["uv.lock"],
                        "name": "ml",
                        "setup": {"hubs": [{"lock": "ml.lock.json", "state": "*.ml.locked"}, {"lock": None, "state": None}]},
                        "unmanaged_lockfiles": {"old.lock": "pip"},
                        "unmanaged_manifests": {"old.json": "pip"},
                    },
                    "py": {"lockfiles": ["uv.lock"], "name": "py", "setup": {"hubs": [{"lock": "req.txt"}]}},
                }),
                ["*.ml.locked", "ml.lock.json", "old.lock", "req.txt", "uv.lock"],
            ),
            expect_equal(
                "core_families_keep_the_quality_file_classes_reasons_and_file_marks",
                core_families({"quality": [
                    _ROW | {"aspects": {"lint": ["real_lint_aspect"]}, "file_extensions": [".yml"], "file_names": ["y"]},
                    {"bzl": "b", "classes": ["toml"], "family": "toml", "no_linter": "why"},
                    {"aspects": {"lint": ["real_lint_aspect"]}, "bzl": "b", "file_names": ["x"]},
                ]}),
                {"toml": {"bzl": "b", "classes": ["toml"], "no_linter": "why"}, "x": {"bzl": "core/quality:families/core.bzl", "classes": ["x"], "file_extensions": [".yml"], "file_names": ["y"]}},
            ),
            expect_equal("a_core_family", _rows_error(_ROW), ""),
            expect_equal("a_core_family_without_classes", _rows_error({"bzl": "b", "family": "x"}), "core_aspects family x needs classes"),
            expect_equal("a_core_family_listed_twice", _rows_error(_ROW, _ROW), "core_aspects family x is listed twice"),
            expect_equal("a_core_row_without_aspects", _rows_error({"bzl": "b"}), "core_aspects row b names no family or aspects"),
            expect_equal(
                "a_core_row_without_file_marks",
                _rows_error({"aspects": {"lint": ["real_x_lint_aspect"]}, "bzl": "b", "file_names": []}),
                "core_aspects row b names no family or file marks",
            ),
        ],
    )
