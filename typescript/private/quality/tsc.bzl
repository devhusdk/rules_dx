"""Type-checks a typescript_library with its own tsc and records the diagnostics."""

load("@aspect_rules_js//js:libs.bzl", "js_binary_lib")
load("@aspect_rules_js//js:providers.bzl", "JsInfo")
load("@aspect_rules_ts//ts/private:options.bzl", "OptionsInfo")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core/quality:sources.bzl", "forwarded_upstream", "helper_admits")

TscInfo = provider(
    doc = "Output of one non-failing tsc run over a TypeScript project.",
    fields = {
        "inputs": "depset of File: what the ts_project's tsc action reads, empty for js_library.",
        "logs": "list of File: tsc diagnostics (`--pretty false`) of each checker, cwd-relative to the bin directory.",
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

def _is_ts_project(attrs):
    return hasattr(attrs, "tsc") and hasattr(attrs, "_options") and hasattr(attrs, "tsconfig")

_FRAMEWORKS = ["astro", "svelte", "vue", "mdx"]

_JS_EXTENSIONS = ("js", "jsx", "mjs", "cjs")

def _launcher(ctx, framework):
    return {
        "astro": ctx.executable._astro_tsc,
        "mdx": ctx.executable._mdx_tsc,
        "svelte": ctx.executable._svelte_tsc,
        "vue": ctx.executable._vue_tsc,
    }.get(framework, ctx.executable._tsc)

def _project_tsconfig(target):
    """The deepest tsconfig.json among the target's sources, or None."""
    found = None
    for f in target[JsInfo].sources.to_list():
        if f.basename == "tsconfig.json" and (found == None or len(f.path) > len(found.path)):
            found = f
    return found

def _tsc_js_run(ctx, target, name, framework, files, base):
    """Runs one checker over files with a generated tsconfig that extends base."""
    tsconfig = ctx.actions.declare_file("dx_tsc/%s.tsconfig.json" % name)

    # tsc resolves tsconfig paths against the tsconfig's own directory, which
    # sits below the bin dir, the external repo of the target, its package and
    # any "/" in the target name; climbing all of it reaches the execroot.
    up = "../" * (tsconfig.dirname.count("/") + 1)
    stdout = ctx.actions.declare_file("dx_tsc/%s.stdout" % name)
    status = ctx.actions.declare_file("dx_tsc/%s.exit" % name)
    defaults = ctx.actions.declare_file("dx_tsc/%s.defaults.json" % name)
    ctx.actions.write(defaults, json.encode({"compilerOptions": {
        "module": "ESNext",
        "moduleResolution": "Bundler",
        "skipLibCheck": True,
        "target": "ES2022",
    }}))
    options = {
        "allowJs": True,
        "checkJs": True,
        "noEmit": True,
    }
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

    # transitive_types carries the declarations of ts_project deps. Without
    # them an import of a dep resolves to its compiled .js, so the check runs
    # against inferred types instead of the declared ones. npm_sources holds
    # the linked npm packages: plain JS imports them as much as framework
    # files do, and checkJs reports an unresolved one as TS2307.
    js_binary_lib.run_binary_action(
        ctx,
        mnemonic = "TscDiagnostics",
        progress_message = "tsc diagnostics (js) %{label}",
        executable = _launcher(ctx, framework),
        inputs = depset([tsconfig, defaults, base] + extra, transitive = [target[JsInfo].sources, target[JsInfo].transitive_sources, target[JsInfo].transitive_types, target[JsInfo].npm_sources]),
        outputs = [stdout, status],
        arguments = [args],
        env = {
            "JS_BINARY__STDOUT_OUTPUT_FILE": bin_relative(ctx, stdout),
            "JS_BINARY__EXIT_CODE_OUTPUT_FILE": bin_relative(ctx, status),
        },
        resource_set = dx_heavy_resources,
    )
    return stdout, status

def _tsc_js_impl(target, ctx):
    """Type-checks a js_library's sources with one checker per framework, extending the project tsconfig."""
    sources = [f for f in target[JsInfo].sources.to_list() if f.extension in _JS_EXTENSIONS + tuple(_FRAMEWORKS)]
    if len(sources) == 0:
        return []
    base = _project_tsconfig(target) or ctx.file._default_tsconfig

    declarations = [f for f in target[JsInfo].types.to_list() if f.path.endswith(".d.ts")]
    present = [fw for fw in _FRAMEWORKS if any([f.extension == fw for f in sources])]
    plain = [f for f in sources if f.extension in _JS_EXTENSIONS] + declarations
    outputs = []
    if len(present) == 0:
        outputs.append(_tsc_js_run(ctx, target, target.label.name, None, plain, base))
    for i, fw in enumerate(present):
        files = [f for f in sources if f.extension == fw] + (plain if i == 0 else [])
        name = target.label.name if len(present) == 1 else "%s.%s" % (target.label.name, fw)
        outputs.append(_tsc_js_run(ctx, target, name, fw, files, base))
    return [TscInfo(logs = [out[0] for out in outputs], statuses = [out[1] for out in outputs], inputs = depset(), tsconfig = None)]

def _tsc_impl(target, ctx):
    attrs = ctx.rule.attr
    if ctx.rule.kind == "js_library" and JsInfo in target:
        return _tsc_js_impl(target, ctx)
    if not _is_ts_project(attrs):
        upstream = forwarded_upstream(attrs, TscInfo)
        if upstream == None:
            return []
        return [upstream[TscInfo]]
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
        resource_set = dx_heavy_resources,
    )
    return [TscInfo(logs = [stdout], statuses = [status], inputs = inputs, tsconfig = tsconfig_path)]

tsc_aspect = aspect(
    implementation = _tsc_impl,
    doc = "Runs the project's own tsc with --noEmit over a typescript_library and records stdout and the exit code without failing the build.",
    attr_aspects = ["upstream"],
    propagation_predicate = helper_admits,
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
