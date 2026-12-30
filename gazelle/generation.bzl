"""The generation test every Gazelle language package declares, and the file targets of its testdata."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@dx_langs//:langs.bzl", "LANGS", "LOCK_FILES")
load("@gazelle//:def.bzl", "gazelle_generation_test")
load(
    "//core:defs.bzl",
    "css_library",
    "cue_library",
    "gherkin_library",
    "go_module_library",
    "graphql_library",
    "html_library",
    "html_template_library",
    "json_library",
    "jsonnet_library",
    "jupyter_library",
    "latex_library",
    "markdown_library",
    "nix_library",
    "pkl_library",
    "shell_library",
    "starlark_library",
    "toml_library",
    "typst_library",
    "xml_library",
    "yaml_library",
)
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:wrapper.bzl", "dx_symlink_default_info")
load("//core/quality:source_libraries.bzl", "HTML_TEMPLATE_ENGINES", "LEFTOVER_NAMES", "SOURCE_EXTENSIONS")
load("//dockerfile:defs.bzl", "dockerfile_library")
load("//elixir:defs.bzl", "elixir_library")
load("//go:defs.bzl", "go_test")
load("//powershell:defs.bzl", "powershell_source_library")
load(":languages.bzl", "GAZELLE_LANGUAGES")

visibility(["//gazelle/..."])

_INVARIANTS_TEST = """package invariants_test

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/invariants"
)

func TestInvariants(t *testing.T) {
	invariants.Check(t, "%s", []string{%s})
}
"""

def _gazelle_without_coverage_impl(ctx):
    return [dx_symlink_default_info(ctx, "gazelle_without_coverage")]

gazelle_without_coverage = rule(
    implementation = _gazelle_without_coverage_impl,
    doc = "Runs a Gazelle binary built without coverage: a Go program with coverage warns on stderr when no test collects it, and the generation tests compare stderr.",
    executable = True,
    attrs = {
        "upstream": attr.label(doc = "The Gazelle binary.", cfg = no_coverage_transition, executable = True, mandatory = True),
    },
)

_LIBRARIES = {
    "css": css_library,
    "cue": cue_library,
    "dockerfile": dockerfile_library,
    "elixir": elixir_library,
    "gherkin": gherkin_library,
    "go_module": go_module_library,
    "graphql": graphql_library,
    "html": html_library,
    "html_template": html_template_library,
    "json": json_library,
    "jsonnet": jsonnet_library,
    "jupyter": jupyter_library,
    "latex": latex_library,
    "markdown": markdown_library,
    "nix": nix_library,
    "pkl": pkl_library,
    "powershell": powershell_source_library,
    "shell": shell_library,
    "starlark": starlark_library,
    "toml": toml_library,
    "typst": typst_library,
    "xml": xml_library,
    "yaml": yaml_library,
}

_SCHEMA_KINDS = ["json", "yaml"]

_UNCHECKED_TAGS = ["negative-fixture", "no-format", "no-lint", "no-typecheck"]

def _suffixes(extensions):
    return {"names": [], "suffixes": ["." + extension for extension in extensions]}

_KINDS = LEFTOVER_NAMES | {
    family: _suffixes(SOURCE_EXTENSIONS[family])
    for family in ["cue", "gherkin", "jsonnet", "jupyter", "latex", "nix", "pkl", "typst"]
} | {
    "dockerfile": {"names": ["Containerfile", "Dockerfile"], "suffixes": [".Containerfile", ".Dockerfile", ".containerfile", ".dockerfile"]},
    "html_template": _suffixes(
        [extension for extension in SOURCE_EXTENSIONS["html_template"] if extension not in HTML_TEMPLATE_ENGINES and "." + extension not in LEFTOVER_NAMES["html"]["suffixes"]] +
        [page.removeprefix(".") + "." + engine for page in LEFTOVER_NAMES["html"]["suffixes"] for engine in HTML_TEMPLATE_ENGINES],
    ),
    "xml": _suffixes(SOURCE_EXTENSIONS["xml"]),
    "yaml": _suffixes(SOURCE_EXTENSIONS["yaml"]),
}

_LANGUAGES = [lang["quality"] for lang in LANGS.values() if lang.get("quality")]

_PROGRAMS = {
    "names": [name for quality in _LANGUAGES for name in quality.get("file_names") or []],
    "suffixes": [suffix for quality in _LANGUAGES for suffix in quality.get("file_extensions") or []],
}

def _has_kind(file, names):
    basename = file.rpartition("/")[2]
    return basename in names["names"] or basename not in names["suffixes"] and basename.endswith(tuple(names["suffixes"]))

def testdata_files(name, dir, broken = [], by_content = {}, schemas = []):
    """Declares a file library, name + "_" + kind, for each kind of file below dir, except lock files. broken lists the files whose fault a test needs, which no check reads; by_content maps a kind to the files that only their content shows to be of that kind; schemas lists the JSON Schemas that JSON and YAML files name. A filegroup, name + "_programs", holds the source files of the other languages: they are input for Gazelle that names packages and modules the repository does not have, so no check reads them."""
    listed = {file: True for files in [broken] + by_content.values() for file in files}
    files = native.glob([dir + "/**"], exclude = [dir + "/**/" + lock for lock in LOCK_FILES] + listed.keys())
    for kind, names in _KINDS.items():
        srcs = sorted([file for file in files if _has_kind(file, names)] + by_content.get(kind, []))
        if srcs:
            _LIBRARIES[kind](name = name + "_" + kind, srcs = srcs, **({"schemas": schemas} if schemas and kind in _SCHEMA_KINDS else {}))
    kinds = _KINDS.values()
    programs = [file for file in files if _has_kind(file, _PROGRAMS) and not any([_has_kind(file, names) for names in kinds])]
    if programs:
        native.filegroup(name = name + "_programs", srcs = programs, tags = _UNCHECKED_TAGS)
    if broken:
        native.filegroup(name = name + "_broken", srcs = broken, tags = _UNCHECKED_TAGS)

def language_generation_test(name, size = "small", testdata_visibility = None, broken = [], by_content = {}, schemas = []):
    """Declares the generation_testdata filegroup with the file libraries of testdata, the test that runs the repository's Gazelle binary on it, and, for a language, invariants_test, which edits, damages, deletes and renames the files of each case."""
    native.filegroup(
        name = "generation_testdata",
        srcs = native.glob(["testdata/**"]),
        visibility = testdata_visibility,
    )
    testdata_files(
        name = "testdata_files",
        broken = broken,
        by_content = by_content,
        dir = "testdata",
        schemas = schemas,
    )
    gazelle_generation_test(
        name = name,
        size = size,
        gazelle_binary = "//gazelle:gazelle_without_coverage",
        tags = ["no-coverage"],
        test_data = [":generation_testdata"],
    )
    language = native.package_name().rpartition("/")[2]
    if language in GAZELLE_LANGUAGES:
        write_file(
            name = "invariants_test_go",
            out = "generated_invariants_test.go",
            content = [_INVARIANTS_TEST % (language, ", ".join(['"%s"' % known for known in GAZELLE_LANGUAGES]))],
        )
        go_test(
            name = "invariants_test",
            size = "large",
            srcs = [":invariants_test_go"],
            data = [
                ":generation_testdata",
                "//gazelle:gazelle_without_coverage",
                "//gazelle/invariants:expected_failures.json",
            ],
            env = {"GAZELLE": "$(rlocationpath //gazelle:gazelle_without_coverage)"},
            tags = ["no-coverage"],
            deps = ["//gazelle/invariants"],
        )

def _second_run_testdata_impl(ctx):
    golden = {src.dirname: True for src in ctx.files.srcs if src.basename == "BUILD.out"}
    package = ctx.label.package + "/"
    copies = []
    for src in ctx.files.srcs:
        if src.basename == "BUILD.in" and src.dirname in golden:
            continue
        names = ["BUILD.in", "BUILD.out"] if src.basename == "BUILD.out" else [src.basename]
        for name in names:
            path = src.short_path.removeprefix(package).removesuffix(src.basename) + name
            copy = ctx.actions.declare_file(ctx.label.name + "/" + path)
            ctx.actions.symlink(output = copy, target_file = src)
            copies.append(copy)
    return [DefaultInfo(files = depset(copies))]

_second_run_testdata = rule(
    implementation = _second_run_testdata_impl,
    doc = "Copies golden cases so that each starts from the BUILD files the first run leaves.",
    attrs = {"srcs": attr.label_list(allow_files = True, mandatory = True)},
)

def second_run_test(name, testdata, size = "small", env = {}):
    """Declares the test that a second Gazelle run changes nothing in any golden case of testdata."""
    _second_run_testdata(
        name = name + "_testdata",
        srcs = [testdata],
        testonly = True,
    )
    gazelle_generation_test(
        name = name,
        size = size,
        env = env,
        gazelle_binary = "//gazelle:gazelle_without_coverage",
        tags = ["no-coverage"],
        test_data = [":" + name + "_testdata"],
    )
