"""JS-framework library wrappers over js_library."""

load("@aspect_rules_jest//jest:defs.bzl", _jest_test = "jest_test")
load("@aspect_rules_js//js:defs.bzl", "js_binary", "js_library", "js_run_binary")
load("@aspect_rules_js//js:libs.bzl", "js_lib_helpers")
load("@aspect_rules_js//js:providers.bzl", _JsInfo = "JsInfo", _js_info = "js_info")
load("@bazel_skylib//lib:shell.bzl", "shell")
load("@dx_langs//:langs.bzl", "LANGS")
load("//cli/web_server:server.bzl", "JavascriptWebAppInfo")
load("//core:entry.bzl", "dx_entry_quality_srcs")
load("//core:node_test.bzl", "node_fixed_runner_rejection", "node_jest_upstream_attrs", "node_test_wrap_args")
load("//core:wrapper.bzl", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_list", "dx_private_dep_rule", "dx_upstream_tags", "dx_wrap", "dx_wrap_test")
load("//core/quality:sources.bzl", "LINKS_ATTRS", "QualitySourcesInfo", "links_error", "public_dir_error", "site_root_error")
load("//javascript/private/quality:checks.bzl", "JAVASCRIPT_CHECKS", "framework_checks")
load("//javascript/private/quality:tsc.bzl", "DeclarationsInfo")
load("//tools/docs/components:aspect.bzl", "COMPONENTS_DOCS_ATTRS", "components_library_docs")
load(":defs.bzl", "TYPES_ATTR", "javascript_forward_test")
load(":jest.bzl", "javascript_jest_config")
load(":source_specs.bzl", "TS_SOURCE_SPECS")

visibility(["//..."])

_vite_tool_entry = dx_private_dep_rule(
    Label("//javascript/private:vite_tool_entry"),
    [DefaultInfo],
    "Provides the script that runs one Vite or Astro build.",
)

def dx_framework_jest_config_rule(ext, transform, doc):
    """Creates the rule that writes the jest config compiling `.<ext>` files with `transform` into the test's package."""

    def _impl(ctx):
        script = ctx.file._transform
        out = ctx.actions.declare_file(ctx.label.name + ".cjs")
        config = {
            "collectCoverageFrom": ["**/*.{cjs,js,jsx,mjs,ts,tsx," + ext + "}", "!**/node_modules/**"],
            "extensionsToTreatAsEsm": ["." + ext],
            "moduleFileExtensions": ["js", "mjs", "cjs", "jsx", "ts", "tsx", "json", "node", ext],
        }
        ctx.actions.write(out, "\n".join([
            "\"use strict\";",
            "const path = require(\"node:path\");",
            "const transform = path.join(process.env.JS_BINARY__RUNFILES, process.env.JS_BINARY__WORKSPACE, " + json.encode(script.short_path) + ");",
            "module.exports = { ..." + json.encode(config) + ", transform: { " + json.encode("\\." + ext + "$") + ": transform } };",
            "",
        ]))
        return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles(files = [out, script]))]

    return rule(
        implementation = _impl,
        doc = doc,
        attrs = {"_transform": attr.label(default = transform, allow_single_file = True)},
    )

def _check_links(ctx):
    what = "mdx_library " + str(ctx.label)
    error = links_error(what, ctx.files.links, ctx.files.srcs, "srcs", generated_links = True) or site_root_error(what, ctx.attr.site_root) or public_dir_error(what, ctx.attr.public_dir, ctx.attr.site_root)
    if error != "":
        fail(error)

def _with_declarations(_ctx, upstream):
    """Returns the JsInfo of a library whose dependents also get the declarations generated for its components."""
    info = upstream[_JsInfo]
    files = upstream[DeclarationsInfo].files
    return [_js_info(
        target = info.target,
        sources = info.sources,
        types = depset(transitive = [info.types, files]),
        transitive_sources = info.transitive_sources,
        transitive_types = depset(transitive = [info.transitive_types, files]),
        npm_sources = info.npm_sources,
        npm_package_store_infos = info.npm_package_store_infos,
    )]

def dx_framework_forward_rule(language, ext, links = False, declarations_aspect = None):
    """Creates the forwarding rule for one JS-framework wrapper; links adds the attributes for the files that its pages link to, declarations_aspect provides the DeclarationsInfo of its components."""
    return dx_library_forward_rule(
        dx_language_spec(what = language + "_*", quality_specs = [(language, language)] + TS_SOURCE_SPECS, allow_files = [ext, ".d.ts"]),
        dx_forward_spec(
            provides = [_JsInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
            required_providers = [] if declarations_aspect else [(_JsInfo, "JsInfo")],
            extra_providers = _with_declarations if declarations_aspect else None,
            upstream_aspects = [declarations_aspect] if declarations_aspect else None,
            upstream_providers = [[_JsInfo]],
            extra_attrs = COMPONENTS_DOCS_ATTRS | TYPES_ATTR | (LINKS_ATTRS if links else {}),
            extra_quality_attrs = TYPES_ATTR.keys(),
            runtime = "besteffort",
            instrument_srcs = True,
            validate = _check_links if links else None,
        ),
    )

def dx_framework_library(name, language, srcs, upstream_rule, forward_rule, visibility = None, extra_forward_kwargs = {}, **kwargs):
    """Instantiates one JS-framework library."""
    dx_wrap(name, upstream_rule, forward_rule, srcs, visibility = visibility, checks = framework_checks(language, srcs, kwargs.get("types")), outputs = {"docs": components_library_docs}, extra_forward_kwargs = extra_forward_kwargs | {"types": kwargs.get("types")}, **kwargs)

def dx_framework_test(name, kind, srcs, config, packages, node_modules, data = None, package_json = None, visibility = None, env_inherit = None, **kwargs):
    """Runs jest over framework components. `config` is the framework's dx_framework_jest_config_rule, whose transform compiles them; `packages` are the node_modules packages (the compiler) the transform needs."""
    rejection = node_fixed_runner_rejection(kind, name, "jest", node_modules, kwargs)
    if rejection != None:
        fail(rejection)
    config_name = name + "_dx_transform_config"
    config(
        name = config_name,
        tags = dx_upstream_tags(kwargs.get("tags")),
        visibility = ["//visibility:private"],
    )
    kwargs["config"] = javascript_jest_config(name, ":" + config_name, kwargs.get("tags"))
    kwargs["node_options"] = ["--experimental-vm-modules"]
    upstream_kwargs = node_jest_upstream_attrs(node_modules, kwargs, native.package_relative_label(package_json) if package_json else None)
    upstream_data = dx_list(srcs) + dx_list(data) + [node_modules + "/" + package for package in packages]
    a = node_test_wrap_args(name, srcs, upstream_data, package_json, upstream_kwargs, env_inherit, kwargs)
    dx_wrap_test(name, _jest_test, javascript_forward_test, None, visibility = visibility, checks = JAVASCRIPT_CHECKS, quality_srcs = dx_entry_quality_srcs(None, srcs), upstream_kwargs = a.upstream_kwargs, extra_forward_kwargs = {"data": upstream_data} | a.extra_forward_kwargs, **a.kwargs)

def _dx_framework_web_app_impl(ctx):
    """Stages one built framework dist tree as a bundled web app."""
    dist = ctx.files.dist
    if len(dist) != 1 or not dist[0].is_directory:
        fail(ctx.attr.what + " " + str(ctx.label) + ": dist must be exactly one directory")
    out = ctx.actions.declare_directory(ctx.label.name)
    ctx.actions.symlink(output = out, target_file = dist[0])
    files = depset([out])
    return [
        DefaultInfo(files = files, runfiles = ctx.runfiles(files = [out])),
        JavascriptWebAppInfo(
            entry = "",
            entry_file = None,
            files = files,
            index_file = None,
            snippets = None,
            threads = False,
            wasm = "",
            wasm_file = None,
        ),
    ]

_dx_framework_web_app = rule(
    implementation = _dx_framework_web_app_impl,
    doc = "Exposes one framework dist tree as a bundled web app.",
    provides = [DefaultInfo, JavascriptWebAppInfo],
    attrs = {
        "dist": attr.label(
            doc = "Framework dist directory exposed as the web app.",
            mandatory = True,
            allow_files = True,
        ),
        "what": attr.string(
            doc = "Descriptive framework name used in error messages.",
            mandatory = True,
        ),
    },
)

def _dx_framework_tool(name, tags, testonly):
    """Declares the build tool of one framework build and returns its label."""
    entry_name = name + "_dx_tool_entry"
    tool = name + "_dx_tool"
    upstream = dx_upstream_tags(tags)
    _vite_tool_entry(
        name = entry_name,
        tags = upstream,
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    js_binary(
        name = tool,
        entry_point = ":" + entry_name,
        tags = upstream,
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    return ":" + tool

def _bin_path(file):
    """Returns the path in the bin directory of an input, or for a file of an npm package the entry of `node_modules` that holds it."""
    path = file.path[len(file.root.path) + 1:] if file.root.path else file.path
    segments = path.split("/")
    if "node_modules" not in segments:
        return path
    package = segments.index("node_modules") + 1
    return "/".join(segments[:package + (2 if segments[package].startswith("@") else 1)])

def _dx_framework_inputs_impl(ctx):
    """Writes the path in the bin directory of every input of one build."""
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    args = ctx.actions.args()
    args.set_param_file_format("multiline")
    args.add_all(
        depset(transitive = [src[DefaultInfo].files for src in ctx.attr.srcs] + [js_lib_helpers.gather_files_from_js_infos(
            targets = ctx.attr.srcs,
            include_sources = True,
            include_types = False,
            include_transitive_sources = True,
            include_transitive_types = False,
            include_npm_sources = True,
        )]),
        expand_directories = False,
        map_each = _bin_path,
        uniquify = True,
    )
    ctx.actions.write(out, args)
    return [DefaultInfo(files = depset([out]))]

_dx_framework_inputs = rule(
    implementation = _dx_framework_inputs_impl,
    doc = "Lists the inputs of one framework build. An action without a sandbox also sees the outputs of other targets there.",
    attrs = {"srcs": attr.label_list(allow_files = True, doc = "The srcs of the build.", mandatory = True)},
)

def _dx_local_tags(tags):
    """Returns `tags` without `requires-network`: a rule passes its tags on to the actions that copy sources, which other targets declare too."""
    return [tag for tag in tags if tag != "requires-network"]

def _dx_framework_run(name, builder, outs, srcs, config, node_modules, packages, mnemonic, package_json, public, deps, visibility, tags, testonly, target_compatible_with, tool, ssr_entry = None, deprecation = None, out_files = []):
    inputs = dx_list(srcs) + ([config] if builder != "types" else []) + ([package_json] if package_json else []) + dx_list(public) + dx_list(deps) + [node_modules + "/" + package for package in packages]
    _dx_framework_inputs(
        name = name + "_dx_inputs",
        srcs = inputs,
        tags = dx_upstream_tags(tags),
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    js_run_binary(
        resource_set = "mem_2g",
        name = name,
        srcs = inputs + [":" + name + "_dx_inputs"],
        args = [builder, outs[0], config] + ([ssr_entry] if ssr_entry else []),
        chdir = native.package_name(),
        env = {"VITE_TOOL_INPUTS": name + "_dx_inputs.txt"},
        mnemonic = mnemonic + "SsrBuild" if ssr_entry else mnemonic + "Build",
        outs = out_files,
        out_dirs = outs,
        tool = tool,
        visibility = visibility,
        execution_requirements = {"requires-network": ""} if "requires-network" in tags else None,
        tags = _dx_local_tags(tags),
        testonly = testonly,
        target_compatible_with = target_compatible_with,
        deprecation = deprecation,
    )

def dx_framework_build(name, what, mnemonic, packages, srcs, config, node_modules, package_json = None, public = None, ssr_entry = None, deps = None, visibility = None, builder = "vite", **kwargs):
    """Builds a framework app into `<name>`, plus `<name>_ssr` when `ssr_entry` is set. `builder` is the vite_tool builder, `vite` or `astro`."""
    tags = kwargs.get("tags", [])
    testonly = kwargs.get("testonly")
    compatible = kwargs.get("target_compatible_with", None)
    dist = name + "_dist"
    tool = _dx_framework_tool(name, tags, testonly)
    _dx_framework_run(dist, builder, [dist + ".out"], srcs, config, node_modules, packages, mnemonic, package_json, public, deps, ["//visibility:private"], tags, testonly, compatible, tool)
    _dx_framework_web_app(name = name, dist = ":" + dist, what = what, visibility = visibility, **kwargs)
    if ssr_entry:
        _dx_framework_run(name + "_ssr", builder, [name + "_ssr"], srcs, config, node_modules, packages, mnemonic, package_json, public, deps, visibility, tags, testonly, compatible, tool, ssr_entry = ssr_entry, deprecation = kwargs.get("deprecation"))

def dx_framework_app(name, builder, mnemonic, out, srcs, config, node_modules, package_json = None, public = None, visibility = None, tags = [], testonly = None, target_compatible_with = None, **kwargs):
    """Builds a server app into `out` with the `builder` of vite_tool, and serves it when `<name>` runs."""
    tool = _dx_framework_tool(name, tags, testonly)
    build = name + "_build"
    _dx_framework_run(build, builder, [out], srcs, config, node_modules, [], mnemonic, package_json, public, dx_list(node_modules), ["//visibility:private"], tags, testonly, target_compatible_with, tool, deprecation = kwargs.get("deprecation"))
    js_binary(
        name = name,
        fixed_args = ["serve-" + builder],
        chdir = native.package_name(),
        data = dx_list(srcs) + dx_list(node_modules) + [config, package_json, ":" + build] + dx_list(public),
        entry_point = ":" + name + "_dx_tool_entry",
        tags = _dx_local_tags(tags),
        testonly = testonly,
        target_compatible_with = target_compatible_with,
        visibility = visibility,
        **kwargs,
    )

def javascript_next_app(name, srcs, config = "next.config.ts", node_modules = [":node_modules"], package_json = "package.json", public = None, visibility = None, **kwargs):
    """Builds a Next.js app with `next build` into `.next` and serves it with `next start` when `<name>` runs."""
    dx_framework_app(name, "next", "Next", ".next", srcs, config, node_modules, package_json = package_json, public = public, visibility = visibility, **kwargs)

def javascript_vite_build(name, srcs, config, node_modules, package_json = None, public = None, ssr_entry = None, deps = None, visibility = None, **kwargs):
    """Builds one plain Vite app, such as a React one, into a bundled web app tree and an optional SSR tree."""
    dx_framework_build(name, "javascript_vite_build", "Javascript", ["vite"], srcs, config, node_modules, package_json = package_json, public = public, ssr_entry = ssr_entry, deps = deps, visibility = visibility, **kwargs)

_TYPES_STEPS = {step["package"]: step for lang in LANGS.values() for step in lang.get("types_steps", [])}

def _dx_types_files_impl(ctx):
    built = {file.basename: file for file in ctx.files.src}
    return [DefaultInfo(files = depset([built[output] for output in ctx.attr.outputs]))]

_dx_types_files = rule(
    implementation = _dx_types_files_impl,
    attrs = {"outputs": attr.string_list(), "src": attr.label()},
)

def javascript_framework_types(name, framework, data, node_modules, packages = [], visibility = None, tags = [], testonly = None, target_compatible_with = None):
    """Runs the command of the framework, an npm package, that writes its generated types into directories of this package."""
    step = _TYPES_STEPS.get(framework)
    if step == None:
        fail("javascript_framework_types {}: framework must be one of {}, not \"{}\"".format(name, ", ".join(sorted(_TYPES_STEPS)), framework))
    command = {key: step[key] for key in ["command", "declarations", "from", "outs", "package", "references", "tsconfig"] if key in step}
    files = []
    if "tsconfig" in step:
        command["base"] = name + ".tsconfig.json"
        files = [command["base"]]
    scopes = step.get("scopes", {})
    run = name + "_run" if scopes else name
    outs = list(step["outs"])
    selected = {}
    if scopes:
        command["index"] = name + ".app"
        command["scopes"] = {}
        selected[name] = step["outs"] + [command["index"]] + files
        outs.append(command["index"])
    for scope, settings in scopes.items():
        index = name + "." + scope
        base = index + ".tsconfig.json"
        command["scopes"][scope] = settings | {"base": base, "index": index}
        outs.append(index)
        files.append(base)
        selected[name + "_" + scope] = step["outs"] + [index, base]
    tool = _dx_framework_tool(run, tags, testonly)
    _dx_framework_run(run, "types", outs, data, shell.quote(json.encode(command)).replace("$", "$$"), node_modules, [framework] + [package for package in packages if package != framework], "Types", None, None, [], visibility, tags, testonly, target_compatible_with, tool, out_files = files)
    for target, outputs in selected.items():
        _dx_types_files(name = target, src = ":" + run, outputs = outputs, visibility = visibility, tags = tags, testonly = testonly, target_compatible_with = target_compatible_with)

def javascript_types_sources(name, data, visibility = None, tags = [], testonly = None):
    """Gives the files of one package to the targets of another: to a javascript_framework_types above it, or to the scripts that import them."""
    js_library(name = name, srcs = data, visibility = visibility, tags = dx_upstream_tags(tags), testonly = testonly)
