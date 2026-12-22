"""Unit tests for the data of @dx_langs."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":lang_data.bzl", "core_families", "core_families_error", "names_error", "starlark_langs", "with_defaults")
load(":langs.bzl", "LANGS", _NON_LANGUAGES = "NON_LANGUAGES")
load(":languages.bzl", "LANGUAGES", "NON_LANGUAGES")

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
                    "docs": {"aspects": ["real_qt_docs_aspect"], "file_extensions": [".qml"]},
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
                    "docs": {"aspects": [], "file_extensions": [".c"]},
                    "name": "cc",
                    "quality": {
                        "aspects": {"lint": ["real_c_lint_aspect"]},
                        "capabilities": ["format", "lint"],
                        "classes": [],
                        "file_extensions": [".c", ".m"],
                    },
                }),
                {
                    "docs": {"aspects": [], "file_extensions": [".c"]},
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
                starlark_langs({"dir": {"$schema": "s", "depcheck": "python", "name": "py", "platforms": ["linux_x86_64"], "title": "Py"}}),
                {"py": {"platforms": ["linux_x86_64"], "title": "Py"}},
            ),
            expect_equal(
                "core_families_keep_classes_and_defaults",
                core_families({"quality": [
                    _ROW | {"aspects": {"lint": ["real_lint_aspect"]}, "file_extensions": [".yml"]},
                    {"bzl": "b", "classes": ["toml"], "defaults": {"lint": ["taplo"]}, "family": "toml"},
                    {"aspects": {"lint": ["real_lint_aspect"]}, "bzl": "b", "file_names": ["x"]},
                ]}),
                {"toml": {"classes": ["toml"], "defaults": {"lint": ["taplo"]}}, "x": {"classes": ["x"]}},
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
            expect_equal("the_repository_has_every_directory", [len(LANGS), len(_NON_LANGUAGES)], [len(LANGUAGES), len(NON_LANGUAGES)]),
        ],
    )
