"""Minimal TypeScript wrappers."""

load("@aspect_rules_jest//jest:defs.bzl", _jest_test = "jest_test")
load("@aspect_rules_js//js:defs.bzl", _js_binary = "js_binary", _js_test = "js_test")
load("@aspect_rules_js//js:providers.bzl", _JsInfo = "JsInfo")
load("@aspect_rules_ts//ts:defs.bzl", _TsConfigInfo = "TsConfigInfo", _ts_config = "ts_config", _ts_project = "ts_project")
load("@bazel_lib//lib:paths.bzl", "relative_file")
load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//core:entry.bzl", "dx_infer_main", "dx_main_candidates", "dx_require_plain_list", "dx_require_srcs")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:node_test.bzl", "ROOT_NODE_MODULES", "node_fixed_runner_rejection", "node_jest_upstream_attrs", "node_test_forward_rule", "node_test_inputs", "node_test_runner_rejection", "node_test_wrap_args", "node_vitest_upstream_attrs")
load("//core:wrapper.bzl", "dx_binary_forward_kwargs", "dx_binary_upstream_kwargs", "dx_declare_checked", "dx_declare_library", "dx_dict", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_list", "dx_quality_sources", "dx_split_output_kwargs", "dx_upstream_tags", "dx_wrap_forward_kwargs", "dx_wrap_test", "dx_wrap_upstream_kwargs")
load("//core/quality:coverage_sources.bzl", "library_coverage_info")
load("//core/quality:pipeline.bzl", "upstream_tags")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//deploy/private:sbom.bzl", "dx_sbom")
load("//javascript/private:browser.bzl", "browser_compatible_with", "browser_data", "browser_env", "browser_test")
load("//javascript/private:defs.bzl", "javascript_fuzz_binary")
load("//javascript/private:drivers.bzl", "javascript_driver")
load("//javascript/private:jest.bzl", "javascript_jest_config")
load("//javascript/private:source_specs.bzl", "JSON_SPECS", "TS_DECLARATION_SUFFIXES", "TS_SOURCE_EXTS", "TS_SOURCE_SPECS")
load("//javascript/private/quality:checks.bzl", "TYPESCRIPT_CHECKS", "TYPESCRIPT_CONFIG_CHECKS")
load("//tools/docs/typescript:aspect.bzl", "TYPESCRIPT_DOCS_ATTRS", "typescript_library_docs")
load("//typescript/private/quality:tsc_gate.bzl", "tsc_gate")
load(":kwargs.bzl", "typescript_inner_kwargs")
load(":sources.bzl", "typescript_sources")

visibility(["//..."])

_TS_COVERAGE_ARGS = ["--inlineSourceMap", "--inlineSources"]

_SERVING_TSC = [
    Label("//javascript/private/quality/typescript:tsc_or_source"),
    Label("//javascript/private/quality/typescript:tsc_declaring"),
]

def typescript_source_map(kwargs):
    """Returns the sourceMap a dictionary tsconfig sets, else the source_map attribute of a ts_project."""
    source_map = kwargs.get("source_map", False)
    tsconfig = kwargs.get("tsconfig", None)
    if type(tsconfig) == "dict":
        return tsconfig.get("compilerOptions", {}).get("sourceMap", source_map)
    return source_map

def typescript_coverage_args(source_map):
    """Returns the tsc arguments that let a coverage run name the TypeScript sources; tsc rejects an inline map next to the .js.map files of source_map."""
    return [] if source_map else _TS_COVERAGE_ARGS

def dx_ts_project(**kwargs):
    """Declares a ts_project that uses the tsc and validator of the dx npm hub by default; under coverage tsc writes inline source maps."""
    for key in ["tsc", "validator"]:
        kwargs.setdefault(key, Label("//javascript/private/quality/typescript:" + key))
    if kwargs["tsc"] in _SERVING_TSC:
        kwargs.setdefault("supports_workers", 1)
        kwargs.setdefault("worker_protocol", "json")
    elif "tsc_worker" not in kwargs:
        kwargs["supports_workers"] = 0
    kwargs.setdefault("tsc_worker", kwargs["tsc"])
    kwargs["args"] = (kwargs.get("args", None) or []) + select({
        Label("//core:coverage_on"): typescript_coverage_args(typescript_source_map(kwargs)),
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

_TYPESCRIPT = dx_language_spec(what = "typescript_*", quality_specs = TS_SOURCE_SPECS, allow_files = TS_SOURCE_EXTS)

def _typescript_library_coverage(ctx, _upstream):
    return library_coverage_info(ctx, TS_SOURCE_EXTS)

_typescript_library_forward = dx_library_forward_rule(
    _TYPESCRIPT,
    dx_forward_spec(
        provides = _DX_TS_LIBRARY_PROVIDES,
        required_providers = [(_JsInfo, "JsInfo"), (_TsConfigInfo, "TsConfigInfo")],
        upstream_providers = [[_JsInfo]],
        extra_attrs = TYPESCRIPT_DOCS_ATTRS,
        extra_providers = _typescript_library_coverage,
    ),
)

def _is_declaration(src):
    """Returns whether a source path is an inert declaration file."""
    for suffix in TS_DECLARATION_SUFFIXES:
        if src.endswith(suffix):
            return True
    return False

def typescript_srcs_rejection(srcs, rule = "typescript_library"):
    """Returns the rejection for forbidden srcs of the named rule, or None."""
    bad = [src for src in ([] if type(srcs) == "select" else srcs or []) if _is_declaration(src)]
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

def typescript_declaration_srcs_rejection(declaration_srcs, rule = "typescript_library"):
    """Returns the rejection for non-declaration declaration inputs, or None."""
    bad = [str(src) for src in declaration_srcs or [] if not _is_declaration_label(src)]
    if bad:
        return (rule + " declaration_srcs takes declaration files " +
                "only; list real sources in srcs instead: " +
                ", ".join(sorted(bad)))
    return None

def _require_source_kinds(rule, srcs, declaration_srcs = None):
    for rejection in [typescript_srcs_rejection(srcs, rule), typescript_declaration_srcs_rejection(declaration_srcs, rule)]:
        if rejection != None:
            fail(rejection)

def _require_project_srcs(rule, name, srcs, declaration_srcs = None):
    dx_require_plain_list(rule, name, "srcs", srcs)
    dx_require_plain_list(rule, name, "declaration_srcs", declaration_srcs)
    _require_source_kinds(rule, srcs, declaration_srcs)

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

def typescript_test_compile_kwargs(ts_kwargs):
    """Returns ts_project kwargs for a test: a tsc that would check while it compiles only compiles, so a type error leaves the test runnable and the separate type check reports it."""
    if ts_kwargs.get("isolated_typecheck", None) != False:
        return ts_kwargs
    return ts_kwargs | {"args": (ts_kwargs.get("args", None) or []) + ["--noCheck"]}

def typescript_project_defaults(kwargs):
    """Returns kwargs with declarations on and the tsconfig of the root package, for those unset. With extends, an unset tsconfig is one that adds nothing to it. Unless the target asks for declarations, a source whose declarations tsc cannot write stands in for them."""
    tsconfig = kwargs.get("tsconfig", None)
    own = tsconfig.get("compilerOptions", {}) if type(tsconfig) == "dict" else {}
    is_asked = kwargs.get("declaration", None) != None or own.get("declaration", None) != None
    defaults = {
        "tsc": Label("//javascript/private/quality/typescript:" + ("tsc_declaring" if is_asked else "tsc_or_source")),
        "declaration": True,
        "tsconfig": "//:tsconfig" if kwargs.get("extends", None) == None else {},
    }
    return kwargs | {key: value for key, value in defaults.items() if kwargs.get(key, None) == None}

def typescript_scoped_tsconfig_rejection(kwargs):
    """Returns the rejection for unsupported scoped-tsconfig kwargs, or None."""
    tsconfig = kwargs["tsconfig"]
    isolated = kwargs.get("isolated_typecheck", None)
    if isolated != None and type(isolated) != "bool" and type(isolated) != "select":
        return ("isolated_typecheck must be True or False; " +
                "got a value that is neither.")
    extends = kwargs.get("extends", None)
    if type(tsconfig) != "dict" and extends != None and extends != tsconfig:
        return ("a tsconfig file already sets extends; omit extends, " +
                "name the same file as tsconfig, or pass a dictionary tsconfig.")
    return None

_OUTPUT_FLAGS = {
    "allowJs": ["allow_js"],
    "checkJs": ["allow_js"],
    "composite": ["composite"],
    "declarationMap": ["declaration_map"],
    "emitDeclarationOnly": ["emit_declaration_only"],
    "incremental": ["incremental", "composite"],
    "noEmit": ["no_emit"],
    "sourceMap": ["source_map"],
}

_KEPT_WITH = {
    "checkJs": "allowJs",
    "incremental": "composite",
}

_OUTPUT_PATHS = {
    "declarationDir": "declaration_dir",
    "outDir": "out_dir",
    "rootDir": "root_dir",
    "tsBuildInfoFile": "ts_build_info_file",
}

def typescript_output_options(kwargs, srcs, own):
    """Returns the compiler options of a project that extends a config: own, plus those that make it write the files its attributes name, whatever the config it extends says about output."""
    options = {
        option: False
        for option, attributes in _OUTPUT_FLAGS.items()
        if not own.get(_KEPT_WITH.get(option, option), None) and not any([kwargs.get(attribute, None) for attribute in attributes])
    }
    options |= {option: None for option, attribute in _OUTPUT_PATHS.items() if not kwargs.get(attribute, None)}
    if "sourceMap" in options and not own.get("inlineSourceMap", None):
        options |= {"inlineSources": None, "sourceRoot": None}
        if "declarationMap" in options:
            options["mapRoot"] = None
    if kwargs.get("transpiler", None) in [None, "tsc"]:
        options["rewriteRelativeImportExtensions"] = True
    if type(srcs) == "list" and not kwargs.get("preserve_jsx", None) and all([str(src).endswith((".ts", ".mts", ".cts")) for src in srcs]):
        options["jsx"] = "react-jsx"
        options["jsxFactory"] = None
        options["jsxFragmentFactory"] = None
    return options | own

def dx_scoped_tsconfig_kwargs(kwargs, srcs = None):
    """Returns ts_project kwargs whose tsconfig is a dictionary, so the project compiles only its own sources, with the documented typecheck default."""
    out = dict(kwargs)
    tsconfig = out["tsconfig"]
    if type(tsconfig) != "dict":
        out["tsconfig"] = {}
        out["extends"] = tsconfig
    if out.get("extends", None) != None:
        own = out["tsconfig"]
        out["tsconfig"] = own | {"compilerOptions": typescript_output_options(out, srcs, own.get("compilerOptions", {}))}
    if out.get("isolated_typecheck", None) == None:
        out["isolated_typecheck"] = True
    return out

def _dx_scoped_tsconfig(kwargs, srcs):
    rejection = typescript_scoped_tsconfig_rejection(kwargs)
    if rejection != None:
        fail(rejection)
    return dx_scoped_tsconfig_kwargs(kwargs, srcs)

_OUTPUTS = {"docs": typescript_library_docs}

def _typescript_wrap_library(name, srcs = None, declaration_srcs = None, visibility = None, **kwargs):
    empty_rejection = typescript_empty_library_rejection(srcs, declaration_srcs)
    if empty_rejection != None:
        fail(empty_rejection)
    _require_project_srcs("typescript_library", name, srcs, declaration_srcs)
    upstream_srcs = typescript_upstream_srcs(srcs, declaration_srcs)
    options, kwargs = dx_split_output_kwargs(_OUTPUTS, kwargs)
    scoped = _dx_scoped_tsconfig(typescript_project_defaults(kwargs), upstream_srcs)
    upstream_kwargs = dx_wrap_upstream_kwargs(scoped, upstream_srcs)
    upstream_kwargs["transpiler"] = typescript_transpiler(scoped.get("transpiler", None))
    dx_ts_project(
        name = name + "_upstream",
        **upstream_kwargs,
    )
    dx_declare_library(
        _typescript_library_forward,
        name = name,
        checks = TYPESCRIPT_CHECKS,
        outputs = _OUTPUTS,
        upstream = name + "_upstream",
        srcs = upstream_srcs,
        visibility = visibility,
        **(dx_wrap_forward_kwargs(scoped) | options),
    )

def typescript_library(name, srcs = None, declaration_srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over ts_project. tsconfig defaults to //:tsconfig, transpiler to tsc; declaration and isolated typecheck are on by default. srcs may be omitted for a declaration-only project, declaration_srcs holds declaration files, which dx checks too. The upstream is manual with the rewritten tags."""
    _typescript_wrap_library(name, srcs, declaration_srcs = declaration_srcs, visibility = visibility, **kwargs)

_TS5_DEFAULTS = {"noUncheckedSideEffectImports": False, "strict": False}

def _typed_options(typed, package, types, generated, globals_index):
    """Returns the compilerOptions of the config that replaces the types of its base or adds generated or global ones."""
    if not generated and not globals_index:
        return {"types": types}
    ups = len(package.split("/")) + 1 if package else 1
    roots = [
        relative_file(directory.path + "/dx_types", typed.path)
        for directory in generated
        if directory.is_directory
    ]
    names = ["dx"] if generated else []
    if globals_index:
        roots.append(relative_file(globals_index.dirname.removesuffix("/dx_globals"), typed.path))
        names.append("dx_globals")
    return {
        "typeRoots": ["../" * (up + 1) + "node_modules" + scope for scope in ["/@types", ""] for up in range(ups)] + roots,
        "types": names + types,
    }

def _ts_config_impl(ctx):
    quality = dx_quality_sources([ctx.file.src], JSON_SPECS, str(ctx.label))
    generated = ctx.files.generated_types
    declared = depset(transitive = [target[_JsInfo].types for target in ctx.attr.globals]).to_list()
    ignored = ctx.attr.ignore_deprecations
    if not ctx.attr.types and not generated and not declared and not ignored:
        return ctx.super() + [quality]
    default, js, config = ctx.super()
    src = default.files.to_list()[0]
    typed = ctx.actions.declare_file("dx_tsconfig/%s.json" % ctx.label.name)
    index = None
    if declared:
        index = ctx.actions.declare_file("dx_tsconfig/%s_globals/dx_globals/index.d.ts" % ctx.label.name)
        ctx.actions.write(index, "".join(["/// <reference path=\"%s\" />\n" % relative_file(file.path, index.path) for file in declared]))
    added = [index] + declared if index else []
    options = _typed_options(typed, ctx.label.package, ctx.attr.types, generated, index) if ctx.attr.types or generated or index else {}
    extends = relative_file(src.path, typed.path)
    defaults = []
    bases = [file for file in generated if not file.is_directory]
    if ignored:
        options["ignoreDeprecations"] = ignored
        unset = ctx.actions.declare_file("dx_tsconfig/%s_defaults.json" % ctx.label.name)
        ctx.actions.write(unset, json.encode({"compilerOptions": _TS5_DEFAULTS}))
        defaults = [unset]
    if defaults or bases:
        extends = ["./" + relative_file(file.path, typed.path) for file in defaults + bases] + [extends]
    ctx.actions.write(typed, json.encode({
        "compilerOptions": options,
        "extends": extends,
    }))
    return [
        DefaultInfo(files = depset([typed]), runfiles = default.default_runfiles),
        js,
        _TsConfigInfo(deps = depset([typed] + defaults + generated + added, transitive = [config.deps])),
        quality,
    ]

ts_config = rule(
    implementation = _ts_config_impl,
    doc = "The upstream ts_config that also owns its src for dx quality.",
    parent = _ts_config,
    attrs = {
        "generated_types": attr.label(allow_files = True, doc = "A framework_types target whose generated types every target that uses this config also sees."),
        "globals": attr.label_list(providers = [_JsInfo], doc = "javascript_types_sources targets whose declaration files every target that uses this config also compiles with."),
        "ignore_deprecations": attr.string(values = ["", "6.0"], doc = "The compilerOptions.ignoreDeprecations of every target that uses this config, for a project that still locks TypeScript 5; src also keeps the TypeScript 5 defaults of strict and noUncheckedSideEffectImports. Empty keeps every deprecation an error."),
        "types": attr.string_list(doc = "The compilerOptions.types of every target that uses this config, in place of those of src. Empty keeps those of src, unless generated_types is set."),
    },
)

def typescript_config(name, **kwargs):
    """Declares a tsconfig.json target over ts_config; takes the same attributes and provides TsConfigInfo. types replaces the compilerOptions.types of src, ignore_deprecations accepts deprecated options. dx formats and lints src."""
    dx_declare_checked(ts_config, name = name, checks = TYPESCRIPT_CONFIG_CHECKS, **kwargs)

_TS_PROJECT_ATTR = {
    "ts_project": attr.label(
        doc = "The private ts_project that compiles srcs, if any; type checking and typed linting read it.",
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

def typescript_binary_library_rejection(srcs, main, compile_attrs):
    """Returns the rejection for the attributes set next to library, or None."""
    if srcs:
        return "typescript_binary takes srcs or library, not both"
    if main == None:
        return "typescript_binary with library needs main, a source of the library"
    unread = [name for name, value in compile_attrs.items() if value != None]
    if unread:
        return "typescript_binary with library compiles nothing; set these on the library: " + ", ".join(unread)
    return typescript_entry_rejection("typescript_binary", main)

def typescript_binary_rejection(srcs, entry):
    """Returns the rejection for a typescript_binary entry source, or None."""
    if entry not in srcs:
        return "typescript_binary main must be one of srcs: " + str(entry)
    return typescript_entry_rejection("typescript_binary", entry)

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

def typescript_binary_upstream_kwargs(project, entry, deps, data, kwargs):
    """Returns the private js_binary kwargs: args and data forwarded, env held back for the forwarder."""
    out = dx_binary_upstream_kwargs(kwargs, None)
    out.pop("aspect_hints", None)
    out["entry_point"] = ":" + typescript_compiled_entry(entry).lstrip(":")
    out["data"] = [project] + dx_list(deps) + dx_list(data)
    return out

def typescript_binary_forward_kwargs(data, kwargs):
    """Returns the forwarder kwargs: args, env and env_inherit, with data so runfiles expansion resolves."""
    run_kwargs = dict(kwargs)
    if data != None:
        run_kwargs["data"] = data
    return dx_binary_forward_kwargs(run_kwargs)

def typescript_main(kind, name, main, srcs):
    """Returns main, inferred from the srcs of this package when unset."""
    return dx_infer_main(kind, name, main, srcs, [c for ext in _TS_ENTRY_EXTS for c in dx_main_candidates(name, ext)], srcs_only = True, own_files = True)

def typescript_binary(name, *, srcs = None, main = None, library = None, deps = None, data = None, tsconfig = None, extends = None, transpiler = None, declaration = None, isolated_typecheck = None, size = "small", visibility = None, **kwargs):
    """Minimal wrapper over js_binary for TypeScript sources: compiles srcs with a private ts_project and runs the compiled main. main is name.ts, name.mts or name.cts, else the only src. With library, a typescript_library of this package, it compiles nothing and runs main as the library compiled it. tsconfig defaults to //:tsconfig; declaration and isolated typecheck are on by default. size is the size of the typecheck test."""
    dx_require_plain_list("typescript_binary", name, "srcs", srcs)
    srcs = list(srcs or [])
    rejection = typescript_binary_kwargs_rejection(kwargs)
    if rejection != None:
        fail(rejection)
    if library != None:
        entry = main
        rejection = typescript_binary_library_rejection(srcs, main, {
            "declaration": declaration,
            "deps": deps,
            "extends": extends,
            "isolated_typecheck": isolated_typecheck,
            "transpiler": transpiler,
            "tsconfig": tsconfig,
        })
    else:
        _require_project_srcs("typescript_binary", name, srcs)
        entry = typescript_main("typescript_binary", name, main, srcs)
        rejection = typescript_binary_rejection(srcs, entry)
    if rejection != None:
        fail(rejection)
    if library == None:
        _typescript_test_project(name, srcs, deps, tsconfig, extends, transpiler, declaration, isolated_typecheck, None, kwargs, testonly = kwargs.get("testonly", None), size = size)
    upstream_kwargs = typescript_binary_upstream_kwargs(library or ":" + name + "_ts_upstream", entry, deps, data, kwargs)
    _js_binary(
        name = name + "_upstream",
        **upstream_kwargs,
    )
    dx_declare_checked(
        _typescript_binary_forward,
        name = name,
        checks = TYPESCRIPT_CHECKS,
        upstream = name + "_upstream",
        srcs = srcs,
        ts_project = name + "_ts_upstream" if library == None else None,
        visibility = visibility,
        **typescript_binary_forward_kwargs(data, kwargs),
    )
    dx_sbom(name, [":" + name], kwargs, visibility = visibility)

_typescript_test = node_test_forward_rule("typescript_*", TS_SOURCE_EXTS, TS_SOURCE_SPECS, _TS_PROJECT_ATTR)

def typescript_test_rejection(name, runner, node_modules, main, kwargs):
    """Returns the rejection for bad typescript_test arguments, or None."""
    return node_test_runner_rejection("typescript_test", name, runner, node_modules, main, kwargs)

def typescript_runnable_jsx_tsconfig(tsconfig):
    """Returns tsconfig with the JSX compiled, for a program that runs under Node and so cannot keep it."""
    return tsconfig | {"compilerOptions": tsconfig.get("compilerOptions", {}) | {"jsx": "react-jsx"}}

def _typescript_test_project(name, srcs, deps, tsconfig, extends, transpiler, declaration, isolated_typecheck, declaration_srcs, kwargs, testonly = True, size = "small", is_test = False):
    """Declares the private ts_project for one TypeScript test or binary; size is the size of its typecheck test."""
    ts_kwargs = {}
    if deps != None:
        ts_kwargs["deps"] = deps
    ts_kwargs["tsconfig"] = tsconfig
    if extends != None:
        ts_kwargs["extends"] = extends
    ts_kwargs["transpiler"] = typescript_transpiler(transpiler)
    ts_kwargs.update(typescript_inner_kwargs(kwargs, test = is_test))
    user_tags = ts_kwargs.get("tags", None)
    ts_kwargs["tags"] = dx_upstream_tags(user_tags)
    if declaration != None:
        ts_kwargs["declaration"] = declaration
    if isolated_typecheck != None:
        ts_kwargs["isolated_typecheck"] = isolated_typecheck
    upstream_srcs = typescript_upstream_srcs(srcs, declaration_srcs)
    scoped = _dx_scoped_tsconfig(typescript_project_defaults(ts_kwargs), upstream_srcs)
    if kwargs.pop("preserve_jsx", None):
        scoped["tsconfig"] = typescript_runnable_jsx_tsconfig(scoped["tsconfig"])
    if is_test:
        scoped = typescript_test_compile_kwargs(scoped)
    dx_ts_project(
        name = name + "_ts_upstream",
        srcs = upstream_srcs,
        testonly = testonly,
        visibility = ["//visibility:private"],
        **scoped,
    )
    if is_test or typescript_needs_typecheck_gate(scoped):
        tsc_gate(
            name = name + "_typecheck",
            project = ":" + name + "_ts_upstream",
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

def typescript_test(name, *, srcs = None, main = None, runner = "jest", node_modules = None, data = None, deps = None, tsconfig = None, extends = None, transpiler = None, declaration = None, isolated_typecheck = None, declaration_srcs = None, package_json = None, visibility = None, env_inherit = None, angular = False, globals = False, browsers = [], **kwargs):
    """Minimal wrapper over jest_test, js_test with runner = "node", or vitest with runner = "vitest", for TypeScript sources. runner defaults to "jest"; jest and vitest use //:node_modules and //:package_json unless set; tsconfig defaults to //:tsconfig; declaration and isolated typecheck are on by default. declaration_srcs holds declaration files, which dx checks too. With vitest, globals injects describe, it and expect, angular also compiles components from their TypeScript sources and sets up TestBed, and browsers adds the pinned "chromium" or "firefox" for browser mode."""
    srcs = srcs or []
    _require_project_srcs("typescript_test", name, srcs, declaration_srcs)
    runner_rejection = typescript_test_rejection(name, runner, node_modules, main, kwargs)
    if runner_rejection != None:
        fail(runner_rejection)
    if runner != "vitest" and (angular or globals or browsers):
        fail("typescript_test //%s:%s: angular, browsers and globals need runner = \"vitest\"" % (native.package_name(), name))
    inputs = node_test_inputs(runner, node_modules, package_json)
    _typescript_test_project(name, srcs, deps, tsconfig, extends, transpiler, declaration, isolated_typecheck, declaration_srcs, kwargs, is_test = True)
    if runner == "node":
        upstream = _js_test
        upstream_kwargs = {"entry_point": main}
    elif runner == "vitest":
        vitest = node_vitest_upstream_attrs(javascript_driver(name, "vitest", kwargs.get("tags")), [":" + name + "_ts_upstream"], inputs.node_modules, kwargs.pop("config", None), kwargs, native.package_relative_label(inputs.package_json), dx_list(deps) + dx_list(data), browser_test(browsers))
        upstream = _js_test
        upstream_kwargs = vitest.attrs
        kwargs["env"] = vitest.env | ({"DX_VITEST_GLOBALS": "1"} if globals else {}) | ({"DX_VITEST_ANGULAR": "1"} if angular else {})
        data = dx_list(data) + vitest.data
        if angular:
            typescript_sources(
                name = name + "_dx_sources",
                testonly = True,
                deps = [":" + name + "_ts_upstream"] + dx_list(deps),
                visibility = ["//visibility:private"],
                **typescript_inner_kwargs(kwargs, test = True),
            )
            data.append(":" + name + "_dx_sources")
    else:
        upstream = _jest_test
        kwargs["config"] = javascript_jest_config(name, kwargs.get("config"), kwargs.get("tags"))
        upstream_kwargs = node_jest_upstream_attrs(inputs.node_modules, kwargs, native.package_relative_label(inputs.package_json))
    a = node_test_wrap_args(name, srcs, [":" + name + "_ts_upstream"] + dx_list(deps) + dx_list(data), inputs.package_json, upstream_kwargs, env_inherit, kwargs)
    dx_wrap_test(name, upstream, _typescript_test, None, visibility = visibility, checks = TYPESCRIPT_CHECKS, quality_srcs = typescript_upstream_srcs(srcs, declaration_srcs), upstream_kwargs = a.upstream_kwargs, extra_forward_kwargs = a.extra_forward_kwargs | {"ts_project": name + "_ts_upstream"}, **a.kwargs)

def typescript_entry_rejection(rule, main):
    """Returns the rejection for an entry that is not a .ts, .mts or .cts file of the package, or None."""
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

def typescript_bench(name, *, srcs, main = None, node_modules = ROOT_NODE_MODULES, data = None, args = None, tags = None, **kwargs):
    """A typescript_test run by dx bench. `main`, by default name.ts, name.mts or name.cts in srcs, else the only src, exports a tinybench Bench as its default export; its results land in dx-bench.json. `node_modules` must link tinybench."""
    _require_project_srcs("typescript_bench", name, srcs, kwargs.get("declaration_srcs"))
    rejection = node_fixed_runner_rejection("typescript_bench", name, "node", node_modules, kwargs)
    if rejection != None:
        fail(rejection)
    kwargs["deps"] = dx_list(kwargs.pop("deps", None)) + [node_modules + "/tinybench"]
    typescript_test(
        name = name,
        srcs = srcs,
        runner = "node",
        main = javascript_driver(name, "bench", tags),
        data = dx_list(data) + [node_modules],
        args = [_entry_path("typescript_bench", typescript_main("typescript_bench", name, main, srcs))] + dx_list(args),
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs),
    )

def typescript_fuzz_test(name, *, srcs, main = None, node_modules = ROOT_NODE_MODULES, data = None, deps = None, visibility = None, tags = None, **kwargs):
    """A Jazzer.js fuzz target plus a `<name>_run` runner for `dx fuzz`. `main`, by default name.ts, name.mts or name.cts in srcs, else the only src, exports `fuzz(data)`. `node_modules` must link @jazzer.js/core."""
    kwargs = dict(kwargs)
    dx_require_srcs("typescript_fuzz_test", name, srcs)
    _require_project_srcs("typescript_fuzz_test", name, srcs, kwargs.get("declaration_srcs"))
    fixed_args = [_entry_path("typescript_fuzz_test", typescript_main("typescript_fuzz_test", name, main, srcs))] + dx_list(kwargs.pop("fixed_args", None))
    dx_fuzz_test(
        name,
        typescript_library,
        {"srcs": srcs, "deps": deps},
        tags = tags,
        visibility = visibility,
        fuzz_rule = javascript_fuzz_binary,
        fuzz_kwargs = {
            "main": javascript_driver(name, "fuzz", tags),
            "data": [":" + name + "_bin", node_modules] + dx_list(data),
            "fixed_args": fixed_args,
        },
        **kwargs,
    )

_playwright_test = node_test_forward_rule("typescript_playwright_test", TS_SOURCE_EXTS, TS_SOURCE_SPECS)

def typescript_playwright_test(name, *, srcs, config, node_modules = ROOT_NODE_MODULES, app = None, data = None, package_json = None, visibility = None, env_inherit = None, **kwargs):
    """Runs Playwright tests in a pinned headless Chromium; app is started by the config's webServer from DX_PLAYWRIGHT_APP."""
    _require_source_kinds("typescript_playwright_test", srcs)
    env = browser_env(["chromium"])
    chromium = browser_data(["chromium"])
    env["DX_PLAYWRIGHT_CONFIG"] = "$(rlocationpath %s)" % config
    kwargs["target_compatible_with"] = (kwargs.pop("target_compatible_with", None) or []) + browser_compatible_with()
    upstream_data = [config, Label("//javascript/private:browser_env"), Label("//typescript/private/playwright:pins"), Label("//typescript/private/playwright:runfiles_links")] + chromium + [node_modules] + dx_list(srcs) + dx_list(data)
    if app != None:
        env["DX_PLAYWRIGHT_APP"] = "$(rlocationpath %s)" % app
        upstream_data.append(app)
    kwargs["env"] = dx_dict(kwargs.pop("env", None)) | env
    upstream_kwargs = {
        "entry_point": Label("//typescript/private/playwright:runner"),
        "no_copy_to_bin": chromium,
    }
    a = node_test_wrap_args(name, srcs, upstream_data, package_json, upstream_kwargs, env_inherit, kwargs)
    dx_wrap_test(name, _js_test, _playwright_test, None, visibility = visibility, checks = TYPESCRIPT_CHECKS, quality_srcs = srcs, upstream_kwargs = a.upstream_kwargs, extra_forward_kwargs = a.extra_forward_kwargs, **a.kwargs)
