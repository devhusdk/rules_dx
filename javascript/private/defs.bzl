"""Minimal JavaScript wrappers."""

load("@aspect_rules_jest//jest:defs.bzl", _jest_test = "jest_test")
load("@aspect_rules_js//js:defs.bzl", _js_binary = "js_binary", _js_library = "js_library", _js_test = "js_test")
load("@aspect_rules_js//js:providers.bzl", _JsInfo = "JsInfo", _js_info = "js_info")
load("@jq.bzl//jq:jq.bzl", "jq")
load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates", "dx_require_plain_list")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:node_test.bzl", "ROOT_NODE_MODULES", "node_fixed_runner_rejection", "node_jest_upstream_attrs", "node_test_forward_rule", "node_test_inputs", "node_test_runner_rejection", "node_test_wrap_args", "node_vitest_upstream_attrs")
load("//core:wasm_bindgen_info.bzl", "DxWasmBindgenInfo")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_list", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:coverage_sources.bzl", "library_coverage_info")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "SCHEMAS_ATTRS")
load("//core/testing:providers.bzl", "display_label")
load("//javascript/private:browser.bzl", "browser_test")
load("//javascript/private:drivers.bzl", "javascript_driver")
load("//javascript/private:jest.bzl", "javascript_jest_config")
load("//javascript/private:source_specs.bzl", "JS_LIBRARY_SOURCE_SPECS", "JS_SOURCE_EXTS", "JS_SOURCE_SPECS", "TS_SOURCE_SPECS")
load("//javascript/private/quality:checks.bzl", "JAVASCRIPT_CHECKS", "javascript_checks")
load("//tools/docs/javascript:aspect.bzl", "JAVASCRIPT_DOCS_ATTRS", "javascript_library_docs")

visibility(["//..."])

_DX_JS_LIBRARY_PROVIDES = [
    _JsInfo,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_JS_ENTRY_EXTS = [".js", ".mjs", ".cjs"]

_JS_LIBRARY_EXTS = JS_SOURCE_EXTS + [".css", ".scss", ".less", ".html", ".graphql", ".gql", ".json", ".json5", ".jsonc"]

_JAVASCRIPT = dx_language_spec(what = "javascript_*", quality_specs = JS_LIBRARY_SOURCE_SPECS, allow_files = _JS_LIBRARY_EXTS)

TYPES_ATTR = {"types": attr.label_list(
    doc = "TypeScript declarations of the sources.",
    allow_files = True,
)}

def _javascript_library_coverage(ctx, _upstream):
    return library_coverage_info(ctx, JS_SOURCE_EXTS)

_javascript_library_forward = dx_library_forward_rule(
    dx_language_spec(what = "javascript_*", quality_specs = JS_LIBRARY_SOURCE_SPECS + TS_SOURCE_SPECS, allow_files = _JS_LIBRARY_EXTS),
    dx_forward_spec(
        provides = _DX_JS_LIBRARY_PROVIDES,
        required_providers = [(_JsInfo, "JsInfo")],
        upstream_providers = [[_JsInfo]],
        extra_attrs = SCHEMAS_ATTRS | JAVASCRIPT_DOCS_ATTRS | TYPES_ATTR,
        extra_quality_attrs = TYPES_ATTR.keys(),
        extra_providers = _javascript_library_coverage,
    ),
)

_javascript_binary_forward = dx_executable_forward_rule(
    _JAVASCRIPT,
    "executable",
    dx_forward_spec(
        upstream_providers = [[DefaultInfo]],
        extra_attrs = SCHEMAS_ATTRS,
    ),
)

def javascript_library_types(srcs, types):
    """Returns the types of a js_library with the JavaScript files of srcs added, so tsc can read a file that a TypeScript target imports."""
    types = types or []
    if type(srcs) != "list":
        return types
    listed = types if type(types) == "list" else []
    return types + [src for src in srcs if type(src) == "string" and src.endswith(tuple(JS_SOURCE_EXTS)) and src not in listed]

def _javascript_wrap_library(name, srcs, visibility = None, schemas = None, types = None, **kwargs):
    dx_wrap(name, _js_library, _javascript_library_forward, srcs, visibility = visibility, checks = javascript_checks(srcs, types), outputs = {"docs": javascript_library_docs}, extra_forward_kwargs = {"schemas": schemas, "types": types}, upstream_kwargs = kwargs | {"types": javascript_library_types(srcs, types)}, **kwargs)

def javascript_binary_upstream_data(srcs, data):
    """Computes the upstream data inputs for one javascript_binary."""
    return dx_list(srcs) + dx_list(data)

def javascript_library(name, srcs, visibility = None, schemas = None, **kwargs):
    """Minimal wrapper over js_library. schemas lists the JSON Schemas that the .json and .jsonc files in srcs name."""
    _javascript_wrap_library(name, srcs, visibility = visibility, schemas = schemas, **kwargs)

def _javascript_wasm_bindgen_library_impl(ctx):
    """Adapts one browser rust_binary to JsInfo without rerunning bindgen."""
    bindgen = ctx.attr.bindgen
    what = "javascript_wasm_bindgen_library " + str(ctx.label) + ": "
    if DxWasmBindgenInfo not in bindgen:
        fail(what + "requires bindgen to be a rust_wasm_bindgen_binary")
    info = bindgen[DxWasmBindgenInfo]
    js = info.js.to_list()
    if len(js) == 0:
        fail(what + display_label(bindgen.label) + " produces no JavaScript output")
    if info.wasm == None:
        fail(what + display_label(bindgen.label) + " produces no Wasm output")
    ts = info.ts.to_list()
    if len(ts) == 0:
        fail(what + display_label(bindgen.label) + " produces no TypeScript declarations")
    if info.snippets == None:
        fail(what + display_label(bindgen.label) + " produces no snippets directory")
    dep_sources = [dep[_JsInfo].transitive_sources for dep in ctx.attr.deps]
    dep_types = [dep[_JsInfo].transitive_types for dep in ctx.attr.deps]
    dep_npm = [dep[_JsInfo].npm_sources for dep in ctx.attr.deps]
    dep_stores = [dep[_JsInfo].npm_package_store_infos for dep in ctx.attr.deps]
    js_info = _js_info(
        target = ctx.label,
        sources = info.js,
        types = info.ts,
        transitive_sources = depset(transitive = [info.js] + dep_sources),
        transitive_types = depset(transitive = [info.ts] + dep_types),
        npm_sources = depset(transitive = dep_npm),
        npm_package_store_infos = depset(transitive = dep_stores),
    )
    direct = [info.wasm, info.snippets] + js + ts
    transitive_runfiles = []
    if DefaultInfo in bindgen:
        transitive_runfiles.append(bindgen[DefaultInfo].default_runfiles.files)
    for dep in ctx.attr.deps:
        if DefaultInfo in dep:
            transitive_runfiles.append(dep[DefaultInfo].default_runfiles.files)
    return [
        DefaultInfo(
            files = depset(direct),
            runfiles = ctx.runfiles(files = direct, transitive_files = depset(transitive = transitive_runfiles)),
        ),
        js_info,
        info,
    ]

_javascript_wasm_bindgen_library = rule(
    implementation = _javascript_wasm_bindgen_library_impl,
    doc = "Adapts one browser rust_binary to JsInfo.",
    provides = [_JsInfo, DefaultInfo, DxWasmBindgenInfo],
    attrs = {
        "bindgen": attr.label(
            doc = "rust_wasm_bindgen_binary target whose output is adapted.",
            mandatory = True,
            allow_files = True,
        ),
        "deps": attr.label_list(
            doc = "JsInfo dependencies whose runfiles are added to this target.",
            providers = [[_JsInfo]],
        ),
    },
)

def javascript_wasm_bindgen_library(name, bindgen, deps = None, visibility = None, **kwargs):
    """Adapts one browser rust_binary to JsInfo without rerunning bindgen."""
    _javascript_wasm_bindgen_library(
        name = name,
        bindgen = bindgen,
        deps = deps or [],
        visibility = visibility,
        **kwargs,
    )

def javascript_binary_rejection(kwargs):
    """Returns the rejection for bad javascript_binary arguments, or None."""
    if "entry_point" in kwargs:
        return "javascript_binary sets entry_point from main; set main instead of entry_point."
    return None

def _javascript_main(kind, name, main, srcs, srcs_only = False):
    return dx_infer_main(kind, name, main, srcs, [c for ext in _JS_ENTRY_EXTS for c in dx_main_candidates(name, ext)], srcs_only = srcs_only)

def _javascript_wrap_binary(name, checked, srcs = None, main = None, visibility = None, schemas = None, **kwargs):
    rejection = javascript_binary_rejection(kwargs)
    if rejection != None:
        fail(rejection)
    main = _javascript_main("javascript_binary", name, main, srcs)
    upstream_kwargs = dict(kwargs, entry_point = main)
    upstream_kwargs.pop("aspect_hints", None)
    if srcs:
        upstream_kwargs["data"] = javascript_binary_upstream_data(srcs, kwargs.get("data"))
    quality_srcs = dx_entry_quality_srcs(main, srcs)
    dx_wrap_binary(name, _js_binary, _javascript_binary_forward, None, visibility = visibility, checks = javascript_checks(quality_srcs) if checked else None, upstream_kwargs = upstream_kwargs, quality_srcs = quality_srcs, extra_forward_kwargs = {"schemas": schemas}, **kwargs)

def javascript_binary(name, *, srcs = None, main = None, visibility = None, schemas = None, **kwargs):
    """Minimal wrapper over js_binary. main is name.js, name.mjs or name.cjs, else the only src; srcs are added to data. schemas lists the JSON Schemas that the .json and .jsonc files in srcs name."""
    _javascript_wrap_binary(name, True, srcs = srcs, main = main, visibility = visibility, schemas = schemas, **kwargs)

def javascript_fuzz_binary(name, **kwargs):
    """Declares the program of a fuzz test, without check targets because the library it loads has them."""
    _javascript_wrap_binary(name, False, **kwargs)

_javascript_test = node_test_forward_rule("javascript_*", JS_SOURCE_EXTS, JS_SOURCE_SPECS, {
    "tested": attr.label_list(
        doc = "The data the user lists. Coverage counts the sources of a library in it as production code.",
        allow_files = True,
    ),
})

javascript_forward_test = _javascript_test

def javascript_test_rejection(name, runner, node_modules, main, kwargs, browser = False):
    """Returns the rejection for bad javascript_test arguments, or None."""
    return node_test_runner_rejection("javascript_test", name, runner, node_modules, main, kwargs, browser)

def javascript_test(name, *, srcs = None, main = None, runner = "jest", node_modules = None, data = None, package_json = None, visibility = None, env_inherit = None, browsers = [], **kwargs):
    """Minimal wrapper over jest_test, js_test with runner = "node", or vitest with runner = "vitest". runner defaults to "jest"; jest and vitest use //:node_modules and //:package_json unless set; main is linted unless it is an external label. With vitest, browsers adds the pinned "chromium" or "firefox" for browser mode."""
    rejection = javascript_test_rejection(name, runner, node_modules, main, kwargs, bool(browsers))
    if rejection != None:
        fail(rejection)
    inputs = node_test_inputs(runner, node_modules, package_json)
    tested = data
    if runner == "node":
        upstream = _js_test
        upstream_kwargs = {"entry_point": main}
    elif runner == "vitest":
        dx_require_plain_list("javascript_test", name, "srcs", srcs)
        vitest = node_vitest_upstream_attrs(javascript_driver(name, "vitest", kwargs.get("tags")), srcs or [], inputs.node_modules, kwargs.pop("config", None), kwargs, native.package_relative_label(inputs.package_json), dx_list(srcs) + dx_list(data), browser_test(browsers))
        upstream = _js_test
        upstream_kwargs = vitest.attrs
        kwargs["env"] = vitest.env
        data = dx_list(data) + vitest.data
    else:
        upstream = _jest_test
        kwargs["config"] = javascript_jest_config(name, kwargs.get("config"), kwargs.get("tags"))
        upstream_kwargs = node_jest_upstream_attrs(inputs.node_modules, kwargs, native.package_relative_label(inputs.package_json))
    quality_srcs = dx_entry_quality_srcs(main, srcs)
    a = node_test_wrap_args(name, quality_srcs, dx_list(srcs) + dx_list(data), inputs.package_json, upstream_kwargs, env_inherit, kwargs)
    dx_wrap_test(name, upstream, _javascript_test, None, visibility = visibility, checks = JAVASCRIPT_CHECKS, quality_srcs = quality_srcs, upstream_kwargs = a.upstream_kwargs, extra_forward_kwargs = a.extra_forward_kwargs | {"tested": tested}, **a.kwargs)

def _source_label(source):
    src = str(source)
    return src if src.startswith(":") or src.startswith("//") or src.startswith("@") else ":" + src

def javascript_bench(name, *, srcs, main = None, node_modules = ROOT_NODE_MODULES, data = None, args = None, tags = None, **kwargs):
    """A javascript_test run by dx bench. `main`, by default name.js, name.mjs or name.cjs in srcs, else the only src, exports a tinybench Bench as its default export; its results land in dx-bench.json. `node_modules` must link tinybench."""
    rejection = node_fixed_runner_rejection("javascript_bench", name, "node", node_modules, kwargs)
    if rejection != None:
        fail(rejection)
    main = _javascript_main("javascript_bench", name, main, srcs, srcs_only = True)
    javascript_test(
        name = name,
        srcs = srcs,
        runner = "node",
        main = javascript_driver(name, "bench", tags),
        data = dx_list(data) + [node_modules],
        args = ["$(rootpath %s)" % _source_label(main)] + dx_list(args),
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs),
    )

def javascript_fuzz_test(name, *, srcs, main = None, node_modules = ROOT_NODE_MODULES, data = None, visibility = None, tags = None, **kwargs):
    """A Jazzer.js fuzz target plus a `<name>_run` runner for `dx fuzz`. `main`, by default name.js, name.mjs or name.cjs in srcs, else the only src, exports `fuzz(data)`. `node_modules` must link @jazzer.js/core."""
    main = _javascript_main("javascript_fuzz_test", name, main, srcs, srcs_only = True)
    kwargs = dict(kwargs)
    fixed_args = ["$(rootpath %s)" % _source_label(main)] + dx_list(kwargs.pop("fixed_args", None))
    dx_fuzz_test(
        name,
        javascript_library,
        {"srcs": srcs},
        tags = tags,
        visibility = visibility,
        fuzz_rule = javascript_fuzz_binary,
        fuzz_kwargs = {
            "main": javascript_driver(name, "fuzz", tags),
            "data": [":" + name + "_bin", node_modules] + dx_list(srcs) + dx_list(data),
            "fixed_args": fixed_args,
        },
        **kwargs,
    )

_COMPILED_MANIFEST_FILTER = r"""
def compiled: walk(
    if type == "string" and (test("[.]d[.][cm]?ts$") | not)
    then sub("[.]tsx?$"; ".js") | sub("[.]mts$"; ".mjs") | sub("[.]cts$"; ".cjs")
    else .
    end
);
reduce ("main", "module", "types", "typings", "browser", "bin", "exports", "imports") as $key (
    .;
    if has($key) then .[$key] |= compiled else . end
)
"""

def javascript_manifest(name, src = "package.json", **kwargs):
    """Writes <name>/package.json, the manifest with each TypeScript entry point renamed to its compiled JavaScript."""
    jq(
        name = name,
        srcs = [src],
        filter = _COMPILED_MANIFEST_FILTER,
        out = name + "/package.json",
        **kwargs,
    )
