"""Type-checks a typescript_library with its own tsc and records the diagnostics."""

load("@aspect_rules_js//js:providers.bzl", "JsInfo")
load("//core:resources.bzl", "dx_node_resources")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:root_config.bzl", "base_path")
load("//core/quality:sources.bzl", "forwarded_upstream", "language_helper_admits", "single_target")
load("//core/quality:tools.bzl", "TOOLS")
load("//javascript/private:source_specs.bzl", "TS_DECLARATION_SUFFIXES")

visibility(["//core/quality", "//javascript/private", "//javascript/private/quality", "//typescript/private/quality", "//vue/private"])

TscInfo = provider(
    doc = "Output of one non-failing tsc run over a TypeScript project.",
    fields = {
        "dep_sources": "File: lists the js_library and ts_project sources of the dependencies that have their own tsc run, one path a line, None for ts_project.",
        "inputs": "depset of File: what the ts_project's tsc action reads, empty for js_library.",
        "logs": "list of File: tsc diagnostics (`--pretty false`) of each checker, cwd-relative to the bin directory.",
        "skipped": "str: why no checker ran, empty when one did.",
        "statuses": "list of File: tsc exit code of each checker, in the order of logs.",
        "tsconfig": "str: bin-relative path of the bin copy of the ts_project's tsconfig, None for js_library.",
    },
)

DeclarationsInfo = provider(
    doc = "The TypeScript declarations generated for the components of a js_library.",
    fields = {"files": "depset of File: one <component>.d.ts next to each component without a declaration of its own."},
)

_ConfigFilesInfo = provider(
    doc = "The files a ts_config brings, read without loading the TypeScript rules.",
    fields = {
        "files": "depset of File: the bin copy of the tsconfig and every file it extends.",
        "generated_types": "bool: whether the config adds the types that the framework generates, as the type package dx.",
    },
)

_NO_CONFIG_FILES = _ConfigFilesInfo(files = depset(), generated_types = False)

_CheckedSourcesInfo = provider(
    doc = "The js_library and ts_project sources of a target and its dependencies that the tsc run of their own target checks.",
    fields = {"files": "depset of File: source files of the main repository."},
)

_OptionsArgsInfo = provider(
    doc = "The tsc flags that the global TypeScript options add to every ts_project, read without loading the TypeScript rules.",
    fields = {"args": "list of str: the flags, without those that only print more."},
)

_RULES_TS = "aspect_rules_ts 3.10.1"

_SPAWN = "@bazel_lib//lib:spawn_binary_toolchain_type"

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

_SHIPPED_BASES = "".join([
    'declare module "*/%s" { const config: any[]; export default config }\n' % base_path(tool)
    for tool in TOOLS
    if base_path(tool) and base_path(tool).endswith(tuple(["." + extension for extension in _JS_EXTENSIONS]))
])

def _checker(ctx, framework):
    return helper_target({
        "astro": ctx.attr._astro_tsc,
        "mdx": ctx.attr._mdx_tsc,
        "svelte": ctx.attr._svelte_tsc,
        "vue": ctx.attr._vue_tsc,
    }.get(framework, ctx.attr._tsc))

_SERVING = [
    Label("//javascript/private/quality/typescript:tsc_diagnostics"),
    Label("//javascript/private/quality/typescript:tsc_declaring"),
    Label("//javascript/private/quality/typescript:tsc_or_source"),
]

def _run_tsc_worker(ctx, tool, progress_message, inputs, stdout, status, args):
    capture = ctx.actions.args()
    capture.add("--stdout", stdout)
    capture.add("--exit-code-out", status)
    for flags in [capture, args]:
        flags.use_param_file("@%s", use_always = True)
        flags.set_param_file_format("multiline")
    ctx.actions.run(
        mnemonic = "TscDiagnostics",
        progress_message = progress_message,
        executable = tool,
        inputs = inputs,
        outputs = [stdout, status],
        arguments = ["--bazel-bindir", ctx.bin_dir.path, capture, args],
        execution_requirements = {"requires-worker-protocol": "json", "supports-workers": "1"},
        resource_set = dx_node_resources,
    )

def _run_tsc(ctx, tool_label, tool, progress_message, inputs, stdout, status, args):
    """Runs a js_binary and records its stdout and exit code; the action fails only if the program does not start."""
    if tool_label in _SERVING:
        _run_tsc_worker(ctx, tool, progress_message, inputs, stdout, status, args)
        return
    capture = ctx.actions.args()
    capture.add("--stdout", stdout)
    capture.add("--exit-code-out", status)
    capture.add("--")
    capture.add(tool.executable)
    capture.add("--bazel-bindir", ctx.bin_dir.path)
    ctx.actions.run(
        mnemonic = "TscDiagnostics",
        progress_message = progress_message,
        executable = ctx.toolchains[_SPAWN].spawn_binary_info.bin,
        tools = [tool],
        inputs = inputs,
        outputs = [stdout, status],
        arguments = [capture, args],
        resource_set = dx_node_resources,
        toolchain = _SPAWN,
    )

def _project_tsconfigs(target, ctx):
    """Maps each project tsconfig that a js_library could mean to its _ConfigFilesInfo: the deepest tsconfig.json of its sources, else those that its direct deps give, as a ts_config or as the tsconfig.json of its package."""
    found = None
    for f in target[JsInfo].sources.to_list():
        if f.basename == "tsconfig.json" and (found == None or len(f.path) > len(found.path)):
            found = f
    if found != None:
        return {found: _NO_CONFIG_FILES}
    configs = {}
    for dep in getattr(ctx.rule.attr, "deps", []):
        is_config = _ConfigFilesInfo in dep
        info = dep[_ConfigFilesInfo] if is_config else _NO_CONFIG_FILES
        for f in dep[DefaultInfo].files.to_list():
            if is_config or (f.basename == "tsconfig.json" and dep.label.package == target.label.package):
                configs[f] = info
    return configs

def _tsc_sources(target):
    return [f for f in target[JsInfo].sources.to_list() if f.extension in _EXTENSIONS + tuple(FRAMEWORKS) and not f.path.endswith(_DECLARATIONS)]

def _uses_default_tsconfig(target, configs):
    """Reports whether a js_library falls back to the default tsconfig. Only the one behind a dx rule does, which is documented there; for any other, a guess reports errors the project does not have."""
    return len(configs) == 0 and target.label.name.endswith("_upstream")

def _is_checked(target, ctx):
    configs = _project_tsconfigs(target, ctx)
    return len(_tsc_sources(target)) > 0 and (len(configs) == 1 or _uses_default_tsconfig(target, configs))

def _declarations(target):
    return [f for f in target[JsInfo].types.to_list() if f.path.endswith(_DECLARATIONS)]

def _generated_tsconfig(ctx, name, options, files, base):
    """Writes a tsconfig that compiles only files, with options over those of base, and returns it with the defaults it extends."""
    tsconfig = ctx.actions.declare_file("dx_tsc/%s.tsconfig.json" % name)
    up = "../" * (tsconfig.dirname.count("/") + 1)
    defaults = ctx.actions.declare_file("dx_tsc/%s.defaults.json" % name)
    ctx.actions.write(defaults, json.encode({"compilerOptions": {
        "jsx": "preserve",
        "module": "ESNext",
        "skipLibCheck": True,
        "target": "ES2022",
    }}))
    ctx.actions.write(tsconfig, json.encode({
        "compilerOptions": options,
        "extends": ["./" + defaults.basename, up + base.path],
        "files": [up + f.path for f in files],
        "include": [],
    }))
    return tsconfig, defaults

def _svelte_config(file):
    if file.basename.startswith(("svelte.config.", "vite.config.")):
        return file.path.removeprefix(file.root.path + "/")
    return None

def _js_inputs(target, base, base_info, files):
    """Returns what a checker reads to resolve the imports of a js_library."""
    info = target[JsInfo]
    return depset([base] + files, transitive = [base_info.files, info.sources, info.transitive_sources, info.transitive_types, info.npm_sources])

def _tsc_js_run(ctx, target, name, framework, files, base, base_info):
    """Runs one checker over files with a generated tsconfig that extends base; JavaScript files need allowJs, which tsc refuses next to isolatedDeclarations."""
    stdout = ctx.actions.declare_file("dx_tsc/%s.stdout" % name)
    status = ctx.actions.declare_file("dx_tsc/%s.exit" % name)
    options = {"noEmit": True}
    if framework != None or any([f.extension in _JS_EXTENSIONS for f in files]):
        options |= {"allowJs": True, "isolatedDeclarations": False}

    # Why: no action has the base that `dx sync` writes, so tsc cannot resolve the import of it in a root config.
    bases = ctx.actions.declare_file("dx_tsc/%s.bases.d.ts" % name)

    # Why: the Astro checker adds the untyped astro:content of Astro as a root file, and the first declaration that tsc reads wins, so a root file before it names the generated types.
    ctx.actions.write(bases, ('/// <reference types="dx" />\n' if base_info.generated_types else "") + _SHIPPED_BASES)
    extra = [bases]
    if framework == "mdx":
        options["jsx"] = "preserve"

        jsx = ctx.actions.declare_file("dx_tsc/%s.jsx.d.ts" % name)
        ctx.actions.write(jsx, "declare namespace JSX { interface IntrinsicElements { [name: string]: any } }\n")
        extra.append(jsx)
    tsconfig, defaults = _generated_tsconfig(ctx, name, options, extra + files, base)
    args = ctx.actions.args()
    args.add("--project", bin_relative(ctx, tsconfig))
    args.add("--pretty", "false")
    if framework == "svelte":
        # Why: an action without a sandbox, as on Windows, sees the configs that other actions left in the output tree, whose packages are not its inputs.
        args.add_all(
            depset(transitive = [target[JsInfo].sources, target[JsInfo].transitive_sources]),
            format_each = "--svelte-config=%s",
            map_each = _svelte_config,
        )
    _run_tsc(
        ctx,
        tool_label = _checker(ctx, framework).label,
        tool = _checker(ctx, framework)[DefaultInfo].files_to_run,
        progress_message = "tsc diagnostics (js) %{label}",
        inputs = _js_inputs(target, base, base_info, [tsconfig, defaults] + extra),
        stdout = stdout,
        status = status,
        args = args,
    )
    return stdout, status

def _tsc_js_impl(target, ctx):
    """Type-checks a js_library's sources with one checker per framework, extending the project tsconfig."""
    sources = _tsc_sources(target)
    if len(sources) == 0:
        return []
    configs = _project_tsconfigs(target, ctx)
    if _uses_default_tsconfig(target, configs):
        configs = {ctx.file._default_tsconfig: _NO_CONFIG_FILES}
    if len(configs) != 1:
        return [TscInfo(dep_sources = None, logs = [], statuses = [], inputs = depset(), tsconfig = None, skipped = "give the target one tsconfig.json, in srcs or as a ts_config in deps, to type-check them")]
    (base, base_info) = configs.items()[0]

    present = [fw for fw in FRAMEWORKS if any([f.extension == fw for f in sources])]
    plain = [f for f in sources if f.extension in _EXTENSIONS] + _declarations(target)
    outputs = []
    if len(present) == 0:
        outputs.append(_tsc_js_run(ctx, target, target.label.name, None, plain, base, base_info))
    for i, fw in enumerate(present):
        files = [f for f in sources if f.extension == fw] + (plain if i == 0 else [])
        name = target.label.name if len(present) == 1 else "%s.%s" % (target.label.name, fw)
        outputs.append(_tsc_js_run(ctx, target, name, fw, files, base, base_info))
    dep_sources = ctx.actions.declare_file("dx_tsc/%s.dep_sources" % target.label.name)
    lines = ctx.actions.args()
    lines.set_param_file_format("multiline")
    lines.add_all(depset(transitive = _dep_checked_sources(ctx)))
    ctx.actions.write(dep_sources, lines)
    return [TscInfo(dep_sources = dep_sources, logs = [out[0] for out in outputs], statuses = [out[1] for out in outputs], inputs = depset(), tsconfig = None, skipped = "")]

_admits = language_helper_admits("javascript")

def _dep_checked_sources(ctx):
    return [dep[_CheckedSourcesInfo].files for dep in ctx.rule.attr.deps if _CheckedSourcesInfo in dep]

def _checked_sources(target, ctx):
    """Collects the sources a js_library or a ts_project checks itself; a file of another repository or a generated one has no target that reports it."""
    checked = is_ts_project(ctx.rule.attr) or _is_checked(target, ctx)
    own = [f for f in ctx.rule.files.srcs if f.is_source and f.owner.workspace_name == "" and f.extension in _EXTENSIONS + tuple(FRAMEWORKS)] if checked else []
    return _CheckedSourcesInfo(files = depset(own, transitive = _dep_checked_sources(ctx)))

def _project_files_impl(target, ctx):
    if is_ts_project(ctx.rule.attr) or (ctx.rule.kind == "js_library" and JsInfo in target):
        return [_checked_sources(target, ctx)]
    if ctx.rule.kind != "ts_config":
        upstream = forwarded_upstream(ctx.rule.attr, _CheckedSourcesInfo)
        return [upstream[_CheckedSourcesInfo]] if upstream != None else []
    deps = ctx.rule.attr.deps
    copies = [f for action in target.actions for f in action.outputs.to_list()]
    framework_types = getattr(ctx.rule.files, "generated_types", [])
    generated = [f for f in ctx.rule.files.deps if not f.is_source] + framework_types
    transitive = [target[DefaultInfo].files] + [dep[JsInfo].types for dep in getattr(ctx.rule.attr, "globals", [])]
    for dep in deps:
        if JsInfo in dep:
            info = dep[JsInfo]
            transitive += [info.sources, info.types, info.transitive_sources, info.transitive_types, info.npm_sources]
        if _ConfigFilesInfo in dep:
            transitive.append(dep[_ConfigFilesInfo].files)
    return [_ConfigFilesInfo(files = depset(copies + generated, transitive = transitive), generated_types = len(framework_types) > 0)]

def _project_edges(ctx):
    return ["deps"] if ctx.rule.qualified_kind.rule_name in ["js_library", "ts_config", "ts_project"] else ["upstream"]

_project_files_aspect = aspect(
    implementation = _project_files_impl,
    doc = "Collects the files of the ts_config targets that a js_library depends on, and the sources its js_library and ts_project dependencies check.",
    attr_aspects = _project_edges,
    propagation_predicate = _admits,
)

_PROJECT_ATTRS = ["ts_project", "upstream"]

def _tsc_impl(target, ctx):
    attrs = ctx.rule.attr
    if ctx.rule.kind == "js_library" and JsInfo in target:
        return _tsc_js_impl(target, ctx)
    if ctx.rule.kind == "options" and hasattr(attrs, "skip_lib_check"):
        return [_OptionsArgsInfo(args = ["--skipLibCheck"] if attrs.skip_lib_check == "always" else [])]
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
    args.add_all(attrs._options[_OptionsArgsInfo].args)
    args.add_all([arg for arg in attrs.args if arg != "--noCheck"])
    args.add("--project", tsconfig_path)
    args.add("--noEmit")
    args.add("--pretty", "false")
    _run_tsc(
        ctx,
        tool_label = attrs.tsc.label,
        tool = attrs.tsc[DefaultInfo].files_to_run,
        progress_message = "tsc diagnostics %{label}",
        inputs = inputs,
        stdout = stdout,
        status = status,
        args = args,
    )
    return [TscInfo(dep_sources = None, logs = [stdout], statuses = [status], inputs = inputs, tsconfig = tsconfig_path, skipped = "")]

_DECLARATION_OPTIONS = {
    "allowJs": True,
    "composite": False,
    "declaration": True,
    "declarationDir": None,
    "declarationMap": False,
    "emitDeclarationOnly": True,
    "incremental": False,
    "isolatedDeclarations": False,
    "noEmit": False,
    "outDir": None,
    "rootDir": None,
    "tsBuildInfoFile": None,
}

def _vue_declarations_impl(target, ctx):
    if ctx.rule.kind != "js_library" or JsInfo not in target:
        return []
    declarations = _declarations(target)
    declared = {f.path: True for f in declarations}
    components = [
        f
        for f in target[JsInfo].sources.to_list()
        if f.extension == "vue" and f.owner.package == target.label.package and f.path + ".d.ts" not in declared
    ]
    configs = _project_tsconfigs(target, ctx)
    if not components or len(configs) != 1:
        return [DeclarationsInfo(files = depset())]
    (base, base_info) = configs.items()[0]
    prefix = components[0].root.path + "/" + (target.label.package + "/" if target.label.package else "")
    outputs = [ctx.actions.declare_file(f.path.removeprefix(prefix) + ".d.ts") for f in components]

    # Why: two libraries over the same components write the same declarations, which Bazel accepts only if both actions read the same files.
    name = outputs[0].path.removeprefix(prefix) + ".declarations"
    tsconfig, defaults = _generated_tsconfig(ctx, name, _DECLARATION_OPTIONS, components + declarations, base)
    args = ctx.actions.args()
    args.add("--project", bin_relative(ctx, tsconfig))
    args.use_param_file("@%s", use_always = True)
    args.set_param_file_format("multiline")
    ctx.actions.run(
        mnemonic = "VueDeclarations",
        progress_message = "Writing the declarations of %{label}",
        executable = ctx.attr._vue_declarations[DefaultInfo].files_to_run,
        inputs = _js_inputs(target, base, base_info, [tsconfig, defaults]),
        outputs = outputs,
        arguments = ["--bazel-bindir", ctx.bin_dir.path, args],
        execution_requirements = {"requires-worker-protocol": "json", "supports-workers": "1"},
        resource_set = dx_node_resources,
    )
    return [DeclarationsInfo(files = depset(outputs))]

vue_declarations_aspect = aspect(
    implementation = _vue_declarations_impl,
    doc = "Writes the declaration of each Vue component of a js_library that has one tsconfig, so TypeScript files can import it. A type error of a component stays with the check of its library.",
    requires = [_project_files_aspect],
    attrs = {
        "_vue_declarations": attr.label(
            default = "//javascript/private/quality/bin:vue_declarations",
            executable = True,
            cfg = "exec",
        ),
    },
)

tsc_aspect = aspect(
    implementation = _tsc_impl,
    doc = "Runs the project's own tsc with --noEmit over a TypeScript library, test or binary and records stdout and the exit code without failing the build.",
    attr_aspects = _PROJECT_ATTRS + ["_options"],
    propagation_predicate = _admits,
    requires = [_project_files_aspect],
    toolchains = [_SPAWN],
    attrs = {
        "_astro_tsc": helper_attr("astro_tsc"),
        "_default_tsconfig": attr.label(
            default = "//core/quality/configs/tsconfig:config.json",
            allow_single_file = True,
        ),
        "_mdx_tsc": helper_attr("mdx_tsc"),
        "_svelte_tsc": helper_attr("svelte_tsc"),
        "_tsc": helper_attr("tsc"),
        "_vue_tsc": helper_attr("vue_tsc"),
    },
)
