"""Tests that a target without the setup one of its tools needs still builds its checks and names what they skip."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")
load("//core/testing:test_configs.bzl", "TEST_CONFIGS")
load(":all_languages.bzl", "real_cc_lint_aspect", "real_cc_typecheck_aspect", "real_fortran_lint_aspect", "real_fortran_typecheck_aspect", "real_haskell_lint_aspect", "real_haskell_typecheck_aspect", "real_js_typecheck_aspect", "real_kubernetes_lint_aspect", "real_lint_aspect", "real_pkl_lint_aspect", "real_vale_lint_aspect", "real_yaml_format_aspect", "real_zig_typecheck_aspect")
load(":request_args.bzl", "quality_requests")

visibility("private")

def _note_lines(target):
    """Returns the lines of the notes the target writes, and of the notes that an action copies when the chart is rendered."""
    skips = target[OutputGroupInfo].dx_skips.to_list() if hasattr(target[OutputGroupInfo], "dx_skips") else []
    written = {f: action.content for action in target.actions if action.content != None for f in action.outputs.to_list()}
    copied = [f for action in target.actions if action.content == None and any([f in skips for f in action.outputs.to_list()]) for f in action.inputs.to_list()]
    return [line for f in skips + copied if f in written for line in written[f].splitlines()]

def _setup_impl(env, target):
    notes = _note_lines(target)
    asserts.equals(env, env.ctx.attr.skipped, [note.split(": skipped, ")[0] for note in notes])
    for note in notes:
        asserts.true(env, env.ctx.attr.fix in note, "%s does not name %s" % (note, env.ctx.attr.fix))
    checked = [
        path
        for request in quality_requests(target.actions)
        for stage in request.doc["stages"]
        if stage["tool"] == env.ctx.attr.tool
        for path in stage["sources"]
    ]
    asserts.equals(env, env.ctx.attr.checked, checked)

def _setup_test(aspect, flags):
    return target_test(
        _setup_impl,
        attrs = {
            "checked": attr.string_list(doc = "The files the tool still checks."),
            "fix": attr.string(doc = "The rule each note tells the user to add."),
            "skipped": attr.string_list(doc = "The start of each note: the tool and the files it skips."),
            "tool": attr.string(doc = "The tool whose files are compared.", mandatory = True),
        },
        config_settings = {str(Label(flag)): value for flag, value in flags.items()},
        extra_target_under_test_aspects = [aspect],
    )

_flang_setup_test = _setup_test(real_fortran_typecheck_aspect, TEST_CONFIGS["default"])
_fortitude_setup_test = _setup_test(real_fortran_lint_aspect, TEST_CONFIGS["default"])
_ghc_setup_test = _setup_test(real_haskell_typecheck_aspect, TEST_CONFIGS["default"])
_tsc_setup_test = _setup_test(real_js_typecheck_aspect, TEST_CONFIGS["default"])
_weeder_setup_test = _setup_test(real_haskell_lint_aspect, TEST_CONFIGS["default"])
_zig_setup_test = _setup_test(real_zig_typecheck_aspect, TEST_CONFIGS["default"])
_kubernetes_setup_test = _setup_test(real_kubernetes_lint_aspect, TEST_CONFIGS["default"])
_clang_syntax_setup_test = _setup_test(real_cc_typecheck_aspect, TEST_CONFIGS["default"])
_clang_tidy_setup_test = _setup_test(real_cc_lint_aspect, TEST_CONFIGS["default"])
_clang_tidy_msvc_setup_test = _setup_test(real_cc_lint_aspect, TEST_CONFIGS["default_msvc"])
_lychee_setup_test = _setup_test(real_lint_aspect, TEST_CONFIGS["default"])
_nvcc_setup_test = _setup_test(real_cc_typecheck_aspect, TEST_CONFIGS["default"])
_nvcc_msvc_setup_test = _setup_test(real_cc_typecheck_aspect, TEST_CONFIGS["default_msvc"])
_pkl_lsp_off_test = _setup_test(real_pkl_lint_aspect, TEST_CONFIGS["default"] | {"//config:tool_pkl_lsp": str(Label("//config:off_tool"))})
_yamlfmt_setup_test = _setup_test(real_yaml_format_aspect, TEST_CONFIGS["default"])
_vale_setup_test = _setup_test(real_vale_lint_aspect, {"//config:workspace": str(Label(":vale_policy"))})

_CHART = ["helm/tests/fixtures/dirty/" + name for name in ["Chart.yaml", "templates/configmap.yaml", "values.yaml"]]
_MANIFEST = "kubernetes/tests/fixtures/manifests/dirty.yaml"
_JSON_MANIFEST = "kubernetes/tests/fixtures/manifests/app.json"

_KUBERNETES_CASES = {
    "chart_with_schemas": dict(target = "//helm/tests/fixtures/dirty", tool = "helm", checked = _CHART),
    "chart_without_schemas": dict(target = "//helm/tests/fixtures/dirty:dirty_without_schemas", tool = "helm", checked = _CHART, skipped = ["kubeconform on " + " ".join(_CHART)], fix = "kubernetes_schemas("),
    "helm_files_without_chart": dict(target = ":helm_files_without_chart", tool = "helm", skipped = ["helm on " + " ".join(_CHART), "trivy_config on " + " ".join(_CHART)], fix = "helm_library"),
    "helm_files_beside_manifest": dict(target = ":helm_files_beside_manifest", tool = "trivy_config", checked = [_MANIFEST], skipped = ["helm on " + " ".join(_CHART), "trivy_config on " + " ".join(_CHART)], fix = "helm_library"),
    "manifest_with_schemas": dict(target = "//kubernetes/tests:dirty", tool = "kubeconform", checked = [_MANIFEST]),
    "manifest_without_schemas": dict(target = "//kubernetes/tests:dirty_without_schemas", tool = "kubeconform", skipped = ["kubeconform on " + _MANIFEST], fix = "kubernetes_schemas("),
}

_YAMLFMT_CASES = {
    "json_manifest": dict(target = "//kubernetes/tests:json_manifest", tool = "yamlfmt", skipped = ["yamlfmt on " + _JSON_MANIFEST], fix = "YAML only"),
    "json_manifest_beside_yaml": dict(target = "//kubernetes/tests:json_manifest_beside_yaml", tool = "yamlfmt", checked = [_MANIFEST], skipped = ["yamlfmt on " + _JSON_MANIFEST], fix = "YAML only"),
}

_TEXTUAL_CC = "core/quality/testdata/clang_syntax/textual.inl"

_INCLUDES = ["core/quality/testdata/clang_syntax/" + name for name in ["includes.cc", "includes.h"]]
_INCLUDED = " on core/quality/testdata/clang_syntax/doubled.inl core/quality/testdata/clang_syntax/tripled.inc"
_TEXTUAL_HEADER = " on core/quality/testdata/clang_syntax/dep.h"

_CLANG_SYNTAX_CASES = {
    "clang_syntax_included": dict(target = "//core/quality/testdata/clang_syntax:includes", tool = "clang_syntax", checked = _INCLUDES, skipped = ["clang_syntax" + _INCLUDED], fix = "does not compile by itself"),
    "clang_syntax_only_textual_hdrs": dict(target = "//core/quality/testdata/clang_syntax:only_textual_hdrs", tool = "clang_syntax", skipped = ["clang_syntax" + _TEXTUAL_HEADER], fix = "does not compile by itself"),
    "clang_syntax_textual_only": dict(target = "//core/quality/testdata/clang_syntax:textual_only", tool = "clang_syntax", skipped = ["clang_syntax on " + _TEXTUAL_CC], fix = "include as text"),
}

_CLANG_TIDY_CASES = {
    "clang_tidy_included": dict(target = "//core/quality/testdata/clang_syntax:includes", tool = "clang_tidy", checked = _INCLUDES, skipped = ["clang_tidy" + _INCLUDED], fix = "does not compile by itself"),
    "clang_tidy_only_textual_hdrs": dict(target = "//core/quality/testdata/clang_syntax:only_textual_hdrs", tool = "clang_tidy", skipped = ["clang_tidy" + _TEXTUAL_HEADER], fix = "does not compile by itself"),
    "clang_tidy_textual_only": dict(target = "//core/quality/testdata/clang_syntax:textual_only", tool = "clang_tidy", skipped = ["clang_tidy on " + _TEXTUAL_CC], fix = "include as text"),
}

_CUDA_TIDY_CASES = {
    "clang_tidy_cuda_msvc_flag": dict(target = "//core/quality/testdata/nvcc_syntax:msvc_flag", tool = "clang_tidy", skipped = ["clang_tidy on core/quality/testdata/nvcc_syntax/clean.cu"], fix = "MSVC host compiler"),
}

# Why: MSVC is a host compiler on Windows only.
_CUDA_TIDY_MSVC_CASES = {
    # Why: MSVC is a host compiler on Windows only.
    "msvc_clang_tidy_cuda": dict(target = "//core/quality/testdata/nvcc_syntax:clean", tool = "clang_tidy", skipped = ["clang_tidy on core/quality/testdata/nvcc_syntax/clean.cu core/quality/testdata/nvcc_syntax/clean.cuh"], fix = "MSVC host compiler", target_compatible_with = ["@platforms//os:windows"]),
    # Why: MSVC is a host compiler on Windows only.
    "msvc_clang_tidy_cuda_with_only_headers": dict(target = "//core/quality/testdata/nvcc_syntax:dep", tool = "clang_tidy", skipped = ["clang_tidy on core/quality/testdata/nvcc_syntax/dep.cuh core/quality/testdata/nvcc_syntax/host_only.cuh"], fix = "MSVC host compiler", target_compatible_with = ["@platforms//os:windows"]),
}

_WEB_APP_PAGE = "javascript/tests/fixtures/web_app/index.html"

_LYCHEE_CASES = {
    "asciidoc_without_links": dict(target = ":fixture_real_asciidoc_no_converter", tool = "lychee", skipped = ["lychee on core/quality/testdata/real_clean.adoc"], fix = "asciidoc_library"),
    "page_in_html_library": dict(target = "//core/quality/testdata/html_links:no_root", tool = "lychee", checked = ["core/quality/testdata/html_links/site/about/index.html", "core/quality/testdata/html_links/site/index.html"]),
    "page_in_web_app": dict(target = "//javascript/tests/fixtures/web_app:app", tool = "lychee", skipped = ["lychee on " + _WEB_APP_PAGE], fix = "html_library"),
    "rst_without_links": dict(target = ":fixture_real_rst_no_converter", tool = "lychee", skipped = ["lychee on core/quality/testdata/real_clean.rst"], fix = "rst_library"),
}

_NVCC_CASES = {
    "cuda_with_compile_command": dict(target = "//core/quality/testdata/nvcc_syntax:clean", tool = "nvcc_syntax", checked = ["core/quality/testdata/nvcc_syntax/" + name for name in ["clean.cu", "clean.cuh"]]),
    "cuda_with_only_headers": dict(target = "//core/quality/testdata/nvcc_syntax:dep", tool = "nvcc_syntax", skipped = ["nvcc_syntax on core/quality/testdata/nvcc_syntax/dep.cuh core/quality/testdata/nvcc_syntax/host_only.cuh"], fix = "compiles no CUDA source"),
    "cuda_with_empty_source": dict(target = "//core/quality/testdata/nvcc_syntax:empty_source", tool = "nvcc_syntax", skipped = ["nvcc_syntax on core/quality/testdata/nvcc_syntax/dep.cuh"], fix = "compiles no CUDA source"),
    "cuda_with_options_file": dict(target = "//core/quality/testdata/nvcc_syntax:options_file", tool = "nvcc_syntax", skipped = ["nvcc_syntax on core/quality/testdata/nvcc_syntax/clean.cu"], fix = "--options-file=nvcc.opts"),
}

# Why: MSVC is a host compiler on Windows only.
_NVCC_MSVC_CASES = {
    "msvc_" + case: attrs | {"target_compatible_with": ["@platforms//os:windows"]}
    for case, attrs in _NVCC_CASES.items()
}

_PKL_LSP_OFF_CASES = {
    "pkl_lsp_off": dict(target = "//core/quality/testdata/pkl_dirty:unused", tool = "pkl_lsp", skipped = ["pkl_lsp"], fix = "dx.tools"),
}

_ASCIIDOC = "vale on core/quality/testdata/real_clean.adoc"

_VALE_CASES = {
    "asciidoc_without_converter": dict(target = ":fixture_real_asciidoc_no_converter", tool = "vale", skipped = [_ASCIIDOC], fix = "asciidoc_library"),
    "markdown_beside_asciidoc": dict(target = ":fixture_real_markdown_asciidoc_no_converter", tool = "vale", checked = ["core/quality/testdata/real_clean.md"], skipped = [_ASCIIDOC], fix = "asciidoc_library"),
    "rst_without_converter": dict(target = ":fixture_real_rst_no_converter", tool = "vale", skipped = ["vale on core/quality/testdata/real_clean.rst"], fix = "rst_library"),
}

_SOURCE_ATTRS = "core/quality/testdata/source_attrs/"

def _source_attr(tool, target, checked, skipped = None, fix = "does not compile by itself"):
    """Returns the case of a file that the target lists in another attribute than srcs."""
    return dict(
        target = "//core/quality/testdata/source_attrs:" + target,
        tool = tool,
        checked = [_SOURCE_ATTRS + name for name in checked],
        skipped = ["%s on %s%s" % (tool, _SOURCE_ATTRS, skipped)] if skipped else [],
        fix = fix,
    )

_SOURCE_ATTR_CASES = [
    (_clang_syntax_setup_test, {
        "clang_syntax_linkstamp": _source_attr("clang_syntax", "stamped", ["stamped.cc", "stamped.h"], "stamp.cc", "when a binary is linked"),
        "clang_syntax_swift_hdrs": _source_attr("clang_syntax", "counter", ["counter.h"]),
    }),
    (_clang_tidy_setup_test, {"clang_tidy_linkstamp": _source_attr("clang_tidy", "stamped", ["stamped.cc", "stamped.h"], "stamp.cc", "when a binary is linked")}),
    (_flang_setup_test, {"flang_hdrs": _source_attr("flang", "limits", ["limits.F90"], "limits.inc")}),
    (_fortitude_setup_test, {"fortitude_hdrs": _source_attr("fortitude", "limits", ["limits.F90"], "limits.inc")}),
    (_ghc_setup_test, {"ghc_extra_srcs": _source_attr("ghc", "table", ["Table.hs"], "Rows.hs")}),
    (_tsc_setup_test, {
        "tsc_declaration_srcs": _source_attr("tsc", "shape", ["shape.d.ts"]),
        "tsc_framework_types": _source_attr("tsc", "page", ["page.d.ts", "page.mdx"]),
        "tsc_types": _source_attr("tsc", "area", ["area.d.ts", "area.js"]),
    }),
    (_weeder_setup_test, {"weeder_extra_srcs": _source_attr("weeder", "table", ["Table.hs"], "Rows.hs")}),
    (_zig_setup_test, {
        "zig_extra_srcs": _source_attr("zig", "embedded_test", ["embedded.zig"], "embedded_part.zig"),
        "zig_test_runner": _source_attr("zig", "runner_test", ["runner.zig", "runner_test.zig"]),
    }),
]

def setup_skip_notes_tests(name, **kwargs):
    """Declares one test per target that has or lacks the setup of its tool."""
    tests = []
    for rule, cases in [(_clang_syntax_setup_test, _CLANG_SYNTAX_CASES), (_clang_tidy_setup_test, _CLANG_TIDY_CASES | _CUDA_TIDY_CASES), (_clang_tidy_msvc_setup_test, _CUDA_TIDY_MSVC_CASES), (_kubernetes_setup_test, _KUBERNETES_CASES), (_lychee_setup_test, _LYCHEE_CASES), (_nvcc_setup_test, _NVCC_CASES), (_nvcc_msvc_setup_test, _NVCC_MSVC_CASES), (_pkl_lsp_off_test, _PKL_LSP_OFF_CASES), (_vale_setup_test, _VALE_CASES), (_yamlfmt_setup_test, _YAMLFMT_CASES)] + _SOURCE_ATTR_CASES:
        for case, attrs in cases.items():
            tests.append(name + "_" + case)
            rule(
                name = tests[-1],
                checked = attrs.get("checked", []),
                fix = attrs.get("fix", ""),
                skipped = attrs.get("skipped", []),
                target_compatible_with = attrs.get("target_compatible_with", []),
                target_under_test = attrs["target"],
                tool = attrs["tool"],
                **kwargs,
            )
    native.test_suite(name = name, tests = tests)
