"""Type-checks a typescript_library with its own tsc and records the diagnostics."""

load("@aspect_rules_js//js:libs.bzl", "js_binary_lib")
load("@aspect_rules_js//js:providers.bzl", "JsInfo")
load("@aspect_rules_ts//ts:defs.bzl", "TsConfigInfo")
load("@aspect_rules_ts//ts/private:options.bzl", "OptionsInfo")
load("//core:resources.bzl", "dx_node_resources")
load("//core/quality:sources.bzl", "quality_helper_admits", "single_target")
load("//javascript/private:source_specs.bzl", "TS_DECLARATION_SUFFIXES")

visibility(["//core/quality", "//javascript/private/quality"])

TscInfo = provider(
    doc = "Output of one non-failing tsc run over a TypeScript project.",
    fields = {
        "inputs": "depset of File: what the ts_project's tsc action reads, empty for js_library.",
        "logs": "list of File: tsc diagnostics (`--pretty false`) of each checker, cwd-relative to the bin directory.",
        "skipped": "str: why no checker ran, empty when one did.",
        "statuses": "list of File: tsc exit code of each checker, in the order of logs.",
        "tsconfig": "str: bin-relative path of the bin copy of the ts_project's tsconfig, None for js_library.",
    },
)

_RULES_TS = "aspect_rules_ts 3.10.1"

_VERBOSE_FLAGS = ["--listFiles", "--listEmittedFiles", "--traceResolution", "--diagnostics", "--extendedDiagnostics"]

def bin_relative(ctx, file):
    prefix = ctx.bin_dir.path + "/"
    if not file.path.startswith(prefix):
        fail("tsc: " + file.path + " is not under " + prefix)
    return file.path[len(prefix):]

def is_ts_project(attrs):
    """Reports whether the attributes are those of a ts_project."""
    return hasattr(attrs, "tsc") and hasattr(attrs, "_options") and hasattr(attrs, "tsconfig")

FRAMEWORKS = ["astro", "svelte", "vue", "mdx"]

_DECLARATIONS = tuple(TS_DECLARATION_SUFFIXES)

_JS_EXTENSIONS = ("js", "jsx", "mjs", "cjs")

_EXTENSIONS = _JS_EXTENSIONS + ("ts", "tsx", "mts", "cts")

def _launcher(ctx, framework):
    return {
        "astro": ctx.executable._astro_tsc,
        "mdx": ctx.executable._mdx_tsc,
        "svelte": ctx.executable._svelte_tsc,
        "vue": ctx.executable._vue_tsc,
    }.get(framework, ctx.executable._tsc)

def _project_tsconfigs(target, ctx):
    """Maps each project tsconfig that a js_library could mean to the files it extends: the deepest tsconfig.json of its sources, else those that its direct deps give, as a ts_config or as the tsconfig.json of its package. A ts_project also provides TsConfigInfo, but its files are its outputs, not a config."""
    found = None
    for f in target[JsInfo].sources.to_list():
        if f.basename == "tsconfig.json" and (found == None or len(f.path) > len(found.path)):
            found = f
    if found != None:
        return {found: depset()}
    configs = {}
    for dep in getattr(ctx.rule.attr, "deps", []):
        extended = dep[TsConfigInfo].deps if TsConfigInfo in dep else depset()
        known = extended.to_list()
        for f in dep[DefaultInfo].files.to_list():
            if f in known or (f.basename == "tsconfig.json" and dep.label.package == target.label.package):
                configs[f] = extended
    return configs

def _tsc_js_run(ctx, target, name, framework, files, base, base_deps):
    """Runs one checker over files with a generated tsconfig that extends base; JavaScript files need allowJs, which tsc refuses next to isolatedDeclarations."""
    tsconfig = ctx.actions.declare_file("dx_tsc/%s.tsconfig.json" % name)
    up = "../" * (tsconfig.dirname.count("/") + 1)
    stdout = ctx.actions.declare_file("dx_tsc/%s.stdout" % name)
    status = ctx.actions.declare_file("dx_tsc/%s.exit" % name)
    defaults = ctx.actions.declare_file("dx_tsc/%s.defaults.json" % name)
    ctx.actions.write(defaults, json.encode({"compilerOptions": {
        "jsx": "preserve",
        "module": "ESNext",
        "moduleResolution": "Bundler",
        "skipLibCheck": True,
        "target": "ES2022",
    }}))
    options = {"noEmit": True}
    if framework != None or any([f.extension in _JS_EXTENSIONS for f in files]):
        options |= {"allowJs": True, "checkJs": True, "isolatedDeclarations": False}
    extra = []
    if framework == "mdx":
        options["jsx"] = "preserve"

        jsx = ctx.actions.declare_file("dx_tsc/%s.jsx.d.ts" % name)
        ctx.actions.write(jsx, "declare namespace JSX { interface IntrinsicElements { [name: string]: any } }\n")
        extra.append(jsx)
    ctx.actions.write(tsconfig, json.encode({
        "compilerOptions": options,
        "extends": ["./" + defaults.basename, up + base.path],
        "files": [up + f.path for f in files + extra],
        "include": [],
    }))
    args = ctx.actions.args()
    args.add("--project", bin_relative(ctx, tsconfig))
    args.add("--pretty", "false")
    js_binary_lib.run_binary_action(
        ctx,
        mnemonic = "TscDiagnostics",
        progress_message = "tsc diagnostics (js) %{label}",
        executable = _launcher(ctx, framework),
        inputs = depset([tsconfig, defaults, base] + extra, transitive = [base_deps, target[JsInfo].sources, target[JsInfo].transitive_sources, target[JsInfo].transitive_types, target[JsInfo].npm_sources]),
        outputs = [stdout, status],
        arguments = [args],
        env = {
            "JS_BINARY__STDOUT_OUTPUT_FILE": bin_relative(ctx, stdout),
            "JS_BINARY__EXIT_CODE_OUTPUT_FILE": bin_relative(ctx, status),
        },
        resource_set = dx_node_resources,
    )
    return stdout, status

def _tsc_js_impl(target, ctx):
    """Type-checks a js_library's sources with one checker per framework, extending the project tsconfig. Only the js_library behind a dx rule falls back to the default tsconfig, which is documented there; for any other, a guess reports errors the project does not have."""
    sources = [f for f in target[JsInfo].sources.to_list() if f.extension in _EXTENSIONS + tuple(FRAMEWORKS) and not f.path.endswith(_DECLARATIONS)]
    if len(sources) == 0:
        return []
    configs = _project_tsconfigs(target, ctx)
    if len(configs) == 0 and target.label.name.endswith("_upstream"):
        configs = {ctx.file._default_tsconfig: depset()}
    if len(configs) != 1:
        return [TscInfo(logs = [], statuses = [], inputs = depset(), tsconfig = None, skipped = "give the target one tsconfig.json, in srcs or as a ts_config in deps, to type-check them")]
    (base, base_deps) = configs.items()[0]

    declarations = [f for f in target[JsInfo].types.to_list() if f.path.endswith(_DECLARATIONS)]
    present = [fw for fw in FRAMEWORKS if any([f.extension == fw for f in sources])]
    plain = [f for f in sources if f.extension in _EXTENSIONS] + declarations
    outputs = []
    if len(present) == 0:
        outputs.append(_tsc_js_run(ctx, target, target.label.name, None, plain, base, base_deps))
    for i, fw in enumerate(present):
        files = [f for f in sources if f.extension == fw] + (plain if i == 0 else [])
        name = target.label.name if len(present) == 1 else "%s.%s" % (target.label.name, fw)
        outputs.append(_tsc_js_run(ctx, target, name, fw, files, base, base_deps))
    return [TscInfo(logs = [out[0] for out in outputs], statuses = [out[1] for out in outputs], inputs = depset(), tsconfig = None, skipped = "")]

_PROJECT_ATTRS = ["ts_project", "upstream"]

def _tsc_impl(target, ctx):
    attrs = ctx.rule.attr
    if ctx.rule.kind == "js_library" and JsInfo in target:
        return _tsc_js_impl(target, ctx)
    if not is_ts_project(attrs):
        for name in _PROJECT_ATTRS:
            project = single_target(getattr(attrs, name, None))
            if project != None and TscInfo in project:
                return [project[TscInfo]]
        return []
    if OutputGroupInfo not in target or not hasattr(target[OutputGroupInfo], "_action_inputs"):
        fail("tsc: " + str(target.label) + " exposes no _action_inputs output group; the dx tsc aspect needs " + _RULES_TS)
    inputs = target[OutputGroupInfo]._action_inputs
    tsconfig = ctx.rule.file.tsconfig
    tsconfig_path = tsconfig.path if tsconfig.is_source else bin_relative(ctx, tsconfig)

    stdout = ctx.actions.declare_file("dx_tsc/%s.stdout" % target.label.name)
    status = ctx.actions.declare_file("dx_tsc/%s.exit" % target.label.name)
    args = ctx.actions.args()
    args.add_all([a for a in attrs._options[OptionsInfo].args if a not in _VERBOSE_FLAGS])
    args.add_all(attrs.args)
    args.add("--project", tsconfig_path)
    args.add("--noEmit")
    args.add("--pretty", "false")
    js_binary_lib.run_binary_action(
        ctx,
        mnemonic = "TscDiagnostics",
        progress_message = "tsc diagnostics %{label}",
        executable = attrs.tsc[DefaultInfo].files_to_run,
        inputs = inputs,
        outputs = [stdout, status],
        arguments = [args],
        env = {
            "JS_BINARY__STDOUT_OUTPUT_FILE": bin_relative(ctx, stdout),
            "JS_BINARY__EXIT_CODE_OUTPUT_FILE": bin_relative(ctx, status),
        },
        resource_set = dx_node_resources,
    )
    return [TscInfo(logs = [stdout], statuses = [status], inputs = inputs, tsconfig = tsconfig_path, skipped = "")]

tsc_aspect = aspect(
    implementation = _tsc_impl,
    doc = "Runs the project's own tsc with --noEmit over a TypeScript library, test or binary and records stdout and the exit code without failing the build.",
    attr_aspects = _PROJECT_ATTRS,
    propagation_predicate = quality_helper_admits("javascript"),
    attrs = {
        "_astro_tsc": attr.label(
            default = "//javascript/private/quality/bin:astro_tsc_tool",
            executable = True,
            cfg = "exec",
        ),
        "_default_tsconfig": attr.label(
            default = "//core/quality/configs/tsconfig:config.json",
            allow_single_file = True,
        ),
        "_mdx_tsc": attr.label(
            default = "//javascript/private/quality/bin:mdx_tsc_tool",
            executable = True,
            cfg = "exec",
        ),
        "_svelte_tsc": attr.label(
            default = "//javascript/private/quality/bin:svelte_tsc_tool",
            executable = True,
            cfg = "exec",
        ),
        "_tsc": attr.label(
            default = "//typescript/private:tsc",
            executable = True,
            cfg = "exec",
        ),
        "_vue_tsc": attr.label(
            default = "//javascript/private/quality/bin:vue_tsc_tool",
            executable = True,
            cfg = "exec",
        ),
    },
)
