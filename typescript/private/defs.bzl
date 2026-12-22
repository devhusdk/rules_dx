"""Minimal TypeScript wrappers."""

load("@aspect_rules_jest//jest:defs.bzl", _jest_test = "jest_test")
load("@aspect_rules_js//js:defs.bzl", _js_binary = "js_binary", _js_test = "js_test")
load("@aspect_rules_js//js:providers.bzl", _JsInfo = "JsInfo")
load("@aspect_rules_ts//ts:defs.bzl", _TsConfigInfo = "TsConfigInfo", _ts_config = "ts_config", _ts_project = "ts_project")
load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:node_test.bzl", "node_jest_upstream_attrs", "node_test_forward_rule", "node_test_runner_rejection", "node_test_wrap_args")
load("//core:rlocation.bzl", "external_path")
load("//core:wrapper.bzl", "dx_binary_forward_kwargs", "dx_binary_upstream_kwargs", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_upstream_tags", "dx_without_warnings_attr", "dx_wrap_test")
load("//core/quality:pipeline.bzl", "upstream_tags")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//javascript:defs.bzl", "javascript_binary")
load("//javascript/private:drivers.bzl", "javascript_driver")
load("//javascript/private:windows_tool.bzl", "js_build_tool")
load("//typescript/private/playwright:closure.bzl", "CLOSURE_DIR")
load("//typescript/private/playwright:pins.bzl", "CHROMIUM_REVISION", "PLAYWRIGHT_VERSION", "playwright_compatible_with")
load("//typescript/private/quality:tsc_gate.bzl", "tsc_gate")
load(":kwargs.bzl", "typescript_forward_kwargs", "typescript_inner_kwargs")

visibility(["//..."])

_TS_BUILD_TOOLS = ["tsc", "validator"]

_TS_COVERAGE_ARGS = ["--inlineSourceMap", "--inlineSources"]

def typescript_coverage_args(source_map):
    """Returns the tsc arguments that let a coverage run name the TypeScript sources; tsc rejects an inline map next to the .js.map files of source_map."""
    return [] if source_map else _TS_COVERAGE_ARGS

def dx_ts_project(**kwargs):
    """Declares a ts_project whose tsc and validator default to per-project tools that also run on Windows; under coverage tsc writes inline source maps."""
    for key in _TS_BUILD_TOOLS:
        if key in kwargs:
            continue
        tool_name = kwargs["name"] + "_" + key
        js_build_tool(
            name = tool_name,
            tool = Label("//javascript/private/quality/typescript:" + key),
            tags = dx_upstream_tags(None),
            visibility = ["//visibility:private"],
        )
        kwargs[key] = ":" + tool_name
    kwargs.setdefault("tsc_worker", Label("//javascript/private/quality/typescript:tsc_worker"))
    kwargs["args"] = (kwargs.get("args", None) or []) + select({
        Label("//core:coverage_on"): typescript_coverage_args(kwargs.get("source_map", False)),
        "//conditions:default": [],
    })
    _ts_project(**kwargs)

_DX_TS_LIBRARY_PROVIDES = [
    _JsInfo,
    _TsConfigInfo,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_DX_TS_SOURCE_SPECS = [
    ("typescript", ["ts", "mts", "cts"], [".d.ts", ".d.mts", ".d.cts"]),
    ("tsx", "tsx"),
]
_DX_TS_SOURCE_EXTS = [".ts", ".tsx", ".mts", ".cts"]

_TYPESCRIPT = dx_language_spec(what = "typescript_*", quality_specs = _DX_TS_SOURCE_SPECS, allow_files = _DX_TS_SOURCE_EXTS)

_typescript_library_forward = dx_library_forward_rule(
    _TYPESCRIPT,
    dx_forward_spec(
        provides = _DX_TS_LIBRARY_PROVIDES,
        required_providers = [(_JsInfo, "JsInfo"), (_TsConfigInfo, "TsConfigInfo")],
        upstream_providers = [[_JsInfo]],
    ),
)

_DX_TS_DECLARATION_SUFFIXES = [".d.ts", ".d.mts", ".d.cts"]

def _is_declaration(src):
    """Returns whether a source path is an inert declaration file."""
    for suffix in _DX_TS_DECLARATION_SUFFIXES:
        if src.endswith(suffix):
            return True
    return False

def typescript_srcs_rejection(srcs, rule = "typescript_library"):
    """Returns the rejection for forbidden srcs of the named rule, or None."""
    bad = [src for src in srcs or [] if _is_declaration(src)]
    if bad:
        return (rule + " takes real sources only; declaration " +
                "files are inert and must not be listed in srcs: " +
                ", ".join(sorted(bad)))
    return None

def _is_declaration_label(src):
    """Returns whether a declaration input is statically a declaration file."""
    text = str(src)
    if ":" in text:
        return True
    return _is_declaration(text)

def typescript_declaration_srcs_rejection(declaration_srcs):
    """Returns the rejection for non-declaration declaration inputs, or None."""
    bad = [str(src) for src in declaration_srcs or [] if not _is_declaration_label(src)]
    if bad:
        return ("typescript_library declaration_srcs takes declaration files " +
                "only; list real sources in srcs instead: " +
                ", ".join(sorted(bad)))
    return None

def typescript_upstream_srcs(srcs, declaration_srcs):
    """Returns the combined upstream sources for real plus declaration inputs."""
    return list(srcs or []) + list(declaration_srcs or [])

def typescript_empty_library_rejection(srcs, declaration_srcs):
    """Returns the rejection for a project with neither srcs nor declaration_srcs, or None."""
    if not srcs and not declaration_srcs:
        return "typescript_library needs srcs or declaration_srcs"
    return None

def typescript_transpiler(transpiler):
    """Returns tsc when no transpiler is set, else the value unchanged."""
    if transpiler == None:
        return "tsc"
    return transpiler

def typescript_needs_typecheck_gate(ts_kwargs):
    """Returns whether a ts_project's emit skips type-checking, so a separate tsc run must gate it: an isolated typecheck, rules_ts's default False when unset, or a transpiler other than tsc."""
    return ts_kwargs.get("isolated_typecheck", False) != False or ts_kwargs["transpiler"] != "tsc"

_DX_TSCONFIG_EXTS = (".ts", ".tsx", ".mts", ".cts")

def dx_tsconfig_is_source(basename):
    """Returns whether a basename is listed in a scoped tsconfig files array."""
    return basename.endswith(_DX_TSCONFIG_EXTS)

def dx_tsconfig_relpath(from_path, to_path):
    """Returns the relative path in the output tree from one short path to another."""
    from_segs = external_path(from_path).split("/")[:-1]
    to_segs = external_path(to_path).split("/")
    common = 0
    for i in range(min(len(from_segs), len(to_segs))):
        if from_segs[i] != to_segs[i]:
            break
        common += 1
    rel = [".."] * (len(from_segs) - common) + to_segs[common:]
    path = "/".join(rel)
    if not path.startswith("../"):
        path = "./" + path
    return path

def dx_tsconfig_content(extends_path, files, declaration):
    """Returns the scoped tsconfig object; declaration mirrors the ts_project attribute."""
    content = {"extends": extends_path, "files": files, "include": []}
    if declaration:
        content["compilerOptions"] = {"declaration": True}
    return content

def _dx_write_tsconfig_impl(ctx):
    out = ctx.outputs.out.short_path
    extends_path = dx_tsconfig_relpath(out, ctx.file.extends.short_path)
    src_files = [
        dx_tsconfig_relpath(out, f.short_path)
        for f in ctx.files.files
        if dx_tsconfig_is_source(f.basename)
    ]
    ctx.actions.write(
        output = ctx.outputs.out,
        content = json.encode(dx_tsconfig_content(extends_path, src_files, ctx.attr.declaration)),
    )
    return [DefaultInfo(files = depset([ctx.outputs.out]))]

_dx_tsconfig = rule(
    implementation = _dx_write_tsconfig_impl,
    attrs = {
        "declaration": attr.bool(
            doc = "Writes compilerOptions.declaration so it matches the ts_project attribute.",
        ),
        "extends": attr.label(
            doc = "Inherited tsconfig file named in extends.",
            allow_single_file = True,
            mandatory = True,
        ),
        "files": attr.label_list(
            doc = "TypeScript sources listed in the files array.",
            allow_files = True,
        ),
        "out": attr.output(
            doc = "Generated scoped tsconfig file.",
            mandatory = True,
        ),
    },
    doc = "Writes a scoped tsconfig naming an inherited file and these sources with an empty include.",
)

def _dx_write_tsconfig(name, files, out, extends, declaration = False, **kwargs):
    """Instantiates the scoped tsconfig writer in the package directory."""
    if out.find("/") >= 0:
        fail("tsconfig should be generated in the package directory, to make relative pathing simple")
    _dx_tsconfig(
        name = name,
        files = files,
        extends = extends,
        declaration = declaration,
        out = out,
        **kwargs
    )

def typescript_scoped_tsconfig_rejection(kwargs):
    """Returns the rejection for unsupported scoped-tsconfig kwargs, or None."""
    tsconfig = kwargs.get("tsconfig", None)
    if tsconfig == None:
        return None
    if type(tsconfig) == "dict":
        return ("typescript_library scopes its own sources through a generated " +
                "tsconfig; a dictionary tsconfig is not supported: pass a " +
                "tsconfig file instead.")
    isolated = kwargs.get("isolated_typecheck", None)
    if isolated != None and type(isolated) != "bool" and type(isolated) != "select":
        return ("typescript_library isolated_typecheck must be True or False; " +
                "got a value that is neither.")
    extends = kwargs.get("extends", None)
    if extends != None and extends != tsconfig:
        return ("typescript_library derives extends from tsconfig; omit extends " +
                "or name the same file as tsconfig.")
    return None

def dx_scoped_tsconfig_out(name, kwargs):
    """Returns scoped-tsconfig kwargs with the documented typecheck default."""
    tsconfig = kwargs.get("tsconfig", None)
    if tsconfig == None:
        return dict(kwargs)
    generated = "tsconfig_" + name + ".json"
    out = dict(kwargs)
    out["tsconfig"] = generated
    out["extends"] = tsconfig
    if out.get("isolated_typecheck", None) == None:
        out["isolated_typecheck"] = True
    return out

def _dx_scoped_tsconfig(name, srcs, kwargs, testonly = None):
    """Returns kwargs with a tsconfig that lists only this target's own sources; testonly overrides the one in kwargs."""
    rejection = typescript_scoped_tsconfig_rejection(kwargs)
    if rejection != None:
        fail(rejection)
    tsconfig = kwargs.get("tsconfig", None)
    if tsconfig == None:
        return dict(kwargs)

    generated = "tsconfig_" + name
    _dx_write_tsconfig(
        name = generated,
        files = srcs,
        extends = tsconfig,
        out = generated + ".json",
        declaration = kwargs.get("declaration", None) == True,
        testonly = testonly if testonly != None else kwargs.get("testonly", None),
        visibility = ["//visibility:private"],
        **typescript_inner_kwargs(None, kwargs)
    )

    return dx_scoped_tsconfig_out(name, kwargs)

def _typescript_wrap_library(name, srcs = None, declaration_srcs = None, visibility = None, **kwargs):
    empty_rejection = typescript_empty_library_rejection(srcs, declaration_srcs)
    if empty_rejection != None:
        fail(empty_rejection)
    rejection = typescript_srcs_rejection(srcs)
    if rejection != None:
        fail(rejection)
    decl_rejection = typescript_declaration_srcs_rejection(declaration_srcs)
    if decl_rejection != None:
        fail(decl_rejection)
    upstream_srcs = typescript_upstream_srcs(srcs, declaration_srcs)
    scoped = _dx_scoped_tsconfig(name, upstream_srcs, kwargs)
    upstream_kwargs = dict(scoped)
    upstream_kwargs["srcs"] = upstream_srcs
    upstream_kwargs["transpiler"] = typescript_transpiler(scoped.get("transpiler", None))
    upstream_kwargs["visibility"] = ["//visibility:private"]
    upstream_kwargs["tags"] = dx_upstream_tags(scoped.get("tags", None))
    dx_ts_project(
        name = name + "_upstream",
        **upstream_kwargs
    )
    forward_kwargs = typescript_forward_kwargs(scoped)
    _typescript_library_forward(
        name = name,
        upstream = name + "_upstream",
        srcs = list(srcs or []),
        visibility = visibility,
        **forward_kwargs
    )

def typescript_library(name, srcs = None, declaration_srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over ts_project, isolated typecheck on by default, transpiler defaults to tsc; srcs may be omitted for a declaration-only project, declaration_srcs holds declaration inputs outside quality ownership the upstream is manual with the rewritten tags."""
    kwargs = dx_without_warnings_attr(kwargs)
    _typescript_wrap_library(name, srcs, declaration_srcs = declaration_srcs, visibility = visibility, **kwargs)

def typescript_config(name, **kwargs):
    """Declares a tsconfig.json target over ts_config; takes the same attributes and provides TsConfigInfo."""
    _ts_config(name = name, **kwargs)

_TS_PROJECT_ATTR = {
    "ts_project": attr.label(
        doc = "The private ts_project that compiles srcs; type checking and typed linting read it.",
        mandatory = True,
        providers = [_TsConfigInfo],
    ),
}

_typescript_binary_forward = dx_executable_forward_rule(
    _TYPESCRIPT,
    "executable",
    dx_forward_spec(
        upstream_providers = [[DefaultInfo]],
        extra_attrs = _TS_PROJECT_ATTR,
    ),
)

_TS_ENTRY_EXTS = {".ts": ".js", ".mts": ".mjs", ".cts": ".cjs"}

def typescript_binary_main(srcs, main):
    """Returns the entry source of a typescript_binary: main, or the only src."""
    if main != None:
        return main
    if len(srcs or []) == 1:
        return srcs[0]
    return None

def typescript_binary_rejection(srcs, main):
    """Returns the rejection for bad typescript_binary srcs or main, or None."""
    if not srcs:
        return "typescript_binary needs srcs"
    entry = typescript_binary_main(srcs, main)
    if entry == None:
        return "typescript_binary needs main when srcs has more than one file"
    if entry not in srcs:
        return "typescript_binary main must be one of srcs: " + str(entry)
    if typescript_compiled_entry(entry) == None:
        return "typescript_binary main must end in .ts, .mts or .cts: " + str(entry)
    return None

def typescript_binary_kwargs_rejection(kwargs):
    """Returns the rejection for a user entry_point on typescript_binary, or None."""
    if kwargs.get("entry_point", None) != None:
        return "typescript_binary derives entry_point from main; set main instead of entry_point"
    return None

def typescript_compiled_entry(main):
    """Maps a .ts, .mts or .cts entry to its compiled .js, .mjs or .cjs path, or None."""
    for ext, out in _TS_ENTRY_EXTS.items():
        if main.endswith(ext) and not _is_declaration(main):
            return main[:-len(ext)] + out
    return None

def typescript_binary_upstream_kwargs(name, entry, deps, data, kwargs):
    """Returns the private js_binary kwargs: args and data forwarded, env held back for the forwarder."""
    out = dx_binary_upstream_kwargs(kwargs, None)
    out.pop("aspect_hints", None)
    out["entry_point"] = ":" + typescript_compiled_entry(entry).lstrip(":")
    out["data"] = [":" + name + "_ts"] + list(deps or []) + list(data or [])
    return out

def typescript_binary_forward_kwargs(data, kwargs):
    """Returns the forwarder kwargs: args, env and env_inherit, with data so runfiles expansion resolves."""
    run_kwargs = dict(kwargs)
    if data != None:
        run_kwargs["data"] = list(data)
    return dx_binary_forward_kwargs(run_kwargs)

def typescript_binary(name, *, srcs = None, main = None, deps = None, data = None, tsconfig = None, transpiler = None, declaration = None, size = "small", visibility = None, **kwargs):
    """Minimal wrapper over js_binary for TypeScript sources: compiles srcs with a private ts_project and runs the compiled main. main defaults to the only src. size is the size of the typecheck test."""
    kwargs = dx_without_warnings_attr(kwargs)
    srcs = list(srcs or [])
    rejection = typescript_binary_kwargs_rejection(kwargs)
    if rejection != None:
        fail(rejection)
    rejection = typescript_srcs_rejection(srcs, "typescript_binary")
    if rejection != None:
        fail(rejection)
    rejection = typescript_binary_rejection(srcs, main)
    if rejection != None:
        fail(rejection)
    entry = typescript_binary_main(srcs, main)
    _typescript_test_project(name, srcs, deps, tsconfig, transpiler, declaration, None, kwargs, testonly = kwargs.get("testonly", None), size = size)
    upstream_kwargs = typescript_binary_upstream_kwargs(name, entry, deps, data, kwargs)
    _js_binary(
        name = name + "_upstream",
        **upstream_kwargs
    )
    _typescript_binary_forward(
        name = name,
        upstream = name + "_upstream",
        srcs = srcs,
        ts_project = name + "_ts",
        visibility = visibility,
        **typescript_binary_forward_kwargs(data, kwargs)
    )

_typescript_test = node_test_forward_rule("typescript_*", _DX_TS_SOURCE_EXTS, _DX_TS_SOURCE_SPECS, _TS_PROJECT_ATTR)

def typescript_test_rejection(runner, node_modules, main, kwargs):
    """Returns the rejection for bad typescript_test arguments, or None."""
    return node_test_runner_rejection("typescript_test", runner, node_modules, main, kwargs)

def _typescript_test_project(name, srcs, deps, tsconfig, transpiler, declaration, declaration_srcs, kwargs, testonly = True, size = "small"):
    """Declares the private ts_project for one TypeScript test or binary; size is the size of its typecheck test."""
    ts_kwargs = {}
    if deps != None:
        ts_kwargs["deps"] = list(deps)
    if tsconfig != None:
        ts_kwargs["tsconfig"] = tsconfig
    ts_kwargs["transpiler"] = typescript_transpiler(transpiler)
    ts_kwargs.update(typescript_inner_kwargs(None, kwargs))
    user_tags = ts_kwargs.get("tags", None)
    ts_kwargs["tags"] = dx_upstream_tags(user_tags)
    if declaration != None:
        ts_kwargs["declaration"] = declaration
    upstream_srcs = typescript_upstream_srcs(srcs, declaration_srcs)
    scoped = _dx_scoped_tsconfig(name + "_ts", upstream_srcs, ts_kwargs, testonly = testonly)
    dx_ts_project(
        name = name + "_ts",
        srcs = upstream_srcs,
        testonly = testonly,
        visibility = ["//visibility:private"],
        **scoped
    )
    if typescript_needs_typecheck_gate(scoped):
        tsc_gate(
            name = name + "_typecheck",
            project = ":" + name + "_ts",
            tags = upstream_tags(user_tags) + ["manual"],
            testonly = testonly,
            visibility = ["//visibility:private"],
        )
        build_test(
            name = name + "_typecheck_test",
            targets = [":" + name + "_typecheck"],
            tags = upstream_tags(user_tags),
            testonly = testonly,
            size = size,
        )

def typescript_test(name, *, srcs = None, main = None, runner = "jest", node_modules = None, data = None, deps = None, tsconfig = None, transpiler = None, declaration = None, declaration_srcs = None, package_json = None, visibility = None, env_inherit = None, **kwargs):
    """Minimal wrapper over jest_test, or js_test with runner = "node", for TypeScript sources. runner defaults to "jest"; declaration_srcs are outside quality ownership."""
    kwargs = dx_without_warnings_attr(kwargs)
    srcs = srcs or []
    rejection = typescript_srcs_rejection(srcs, "typescript_test")
    if rejection != None:
        fail(rejection)
    decl_rejection = typescript_declaration_srcs_rejection(declaration_srcs)
    if decl_rejection != None:
        fail(decl_rejection)
    runner_rejection = typescript_test_rejection(runner, node_modules, main, kwargs)
    if runner_rejection != None:
        fail(runner_rejection)
    _typescript_test_project(name, srcs, deps, tsconfig, transpiler, declaration, declaration_srcs, kwargs)
    if runner == "node":
        upstream = _js_test
        upstream_kwargs = {"entry_point": main}
    else:
        upstream = _jest_test
        upstream_kwargs = node_jest_upstream_attrs(node_modules, kwargs, native.package_relative_label(package_json) if package_json else None)
    a = node_test_wrap_args(name, srcs, [":" + name + "_ts"] + list(deps or []) + list(data or []), package_json, upstream_kwargs, env_inherit, kwargs)
    dx_wrap_test(name, upstream, _typescript_test, None, visibility = visibility, quality_srcs = srcs, upstream_kwargs = a.upstream_kwargs, extra_forward_kwargs = a.extra_forward_kwargs | {"ts_project": name + "_ts"}, **a.kwargs)

def typescript_entry_rejection(rule, main):
    """Returns the rejection for a bench or fuzz entry that is not a .ts, .mts or .cts file of the package, or None."""
    entry = main[1:] if main.startswith(":") else main
    if ":" in entry or entry.startswith("/") or entry.startswith("@"):
        return "%s main must be a file in this package, not a label: %s" % (rule, main)
    if typescript_compiled_entry(entry) == None:
        return "%s main must end in .ts, .mts or .cts: %s" % (rule, main)
    return None

def typescript_compiled_path(package, main):
    """Maps a bench or fuzz entry to the workspace path of its compiled file, or None."""
    compiled = typescript_compiled_entry(main[1:] if main.startswith(":") else main)
    if compiled == None:
        return None
    return (package + "/" if package else "") + compiled

def _entry_path(rule, main):
    rejection = typescript_entry_rejection(rule, main)
    if rejection != None:
        fail(rejection)
    return typescript_compiled_path(native.package_name(), main)

def typescript_bench(name, *, srcs, main = None, node_modules, data = None, args = None, tags = None, **kwargs):
    """A typescript_test run by dx bench. `main`, the first of srcs by default, exports a tinybench Bench as its default export; its results land in dx-bench.json. `node_modules` must link tinybench."""
    kwargs["deps"] = list(kwargs.pop("deps", None) or []) + [node_modules + "/tinybench"]
    typescript_test(
        name = name,
        srcs = srcs,
        runner = "node",
        main = javascript_driver(name, "bench", tags),
        data = list(data or []) + [node_modules],
        args = [_entry_path("typescript_bench", main or srcs[0])] + list(args or []),
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs)
    )

def typescript_fuzz_test(name, *, srcs, main = None, node_modules, data = None, deps = None, visibility = None, tags = None, **kwargs):
    """A Jazzer.js fuzz target plus a `<name>_run` runner for `dx fuzz`. `main`, the first of srcs by default, exports `fuzz(data)`. `node_modules` must link @jazzer.js/core."""
    kwargs = dict(kwargs)
    fixed_args = [_entry_path("typescript_fuzz_test", main or srcs[0])] + list(kwargs.pop("fixed_args", []))
    dx_fuzz_test(
        name,
        typescript_library,
        {"srcs": srcs, "deps": deps},
        tags = tags,
        visibility = visibility,
        fuzz_rule = javascript_binary,
        fuzz_kwargs = {
            "main": javascript_driver(name, "fuzz", tags),
            "data": [":" + name + "_bin", node_modules] + list(data or []),
            "fixed_args": fixed_args,
        },
        **kwargs
    )

_PLAYWRIGHT_BROWSER = [Label("@dx_playwright_chromium//:" + name) for name in ("browsers", "closure", "marker")]

_playwright_test = node_test_forward_rule("typescript_playwright_test", _DX_TS_SOURCE_EXTS, _DX_TS_SOURCE_SPECS)

def typescript_playwright_test(name, *, srcs, config, node_modules, app = None, data = None, package_json = None, visibility = None, env_inherit = None, **kwargs):
    """Runs Playwright tests in a pinned headless Chromium; app is started by the config's webServer from DX_PLAYWRIGHT_APP."""
    rejection = typescript_srcs_rejection(srcs, "typescript_playwright_test")
    if rejection != None:
        fail(rejection)
    kwargs["env"] = dict(kwargs.pop("env", None) or {})
    env = kwargs["env"]
    env["DX_PLAYWRIGHT_CONFIG"] = "$(rlocationpath %s)" % config
    env["DX_PLAYWRIGHT_MARKER"] = "$(rlocationpath %s)" % Label("@dx_playwright_chromium//:marker")
    env["DX_PLAYWRIGHT_CLOSURE_DIR"] = CLOSURE_DIR
    env["DX_PLAYWRIGHT_CHROMIUM_REVISION"] = CHROMIUM_REVISION
    env["DX_PLAYWRIGHT_VERSION"] = PLAYWRIGHT_VERSION
    kwargs["target_compatible_with"] = (kwargs.pop("target_compatible_with", None) or []) + playwright_compatible_with()
    upstream_data = [config, Label("//typescript/private/playwright:chromium_env"), Label("//typescript/private/playwright:pins")] + _PLAYWRIGHT_BROWSER + [node_modules] + list(srcs) + list(data or [])
    if app != None:
        env["DX_PLAYWRIGHT_APP"] = "$(rlocationpath %s)" % app
        upstream_data.append(app)
    upstream_kwargs = {
        "entry_point": Label("//typescript/private/playwright:runner"),
        "no_copy_to_bin": _PLAYWRIGHT_BROWSER,
    }
    a = node_test_wrap_args(name, srcs, upstream_data, package_json, upstream_kwargs, env_inherit, kwargs)
    dx_wrap_test(name, _js_test, _playwright_test, None, visibility = visibility, quality_srcs = srcs, upstream_kwargs = a.upstream_kwargs, extra_forward_kwargs = a.extra_forward_kwargs, **a.kwargs)
