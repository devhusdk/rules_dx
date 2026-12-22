"""Compiles proto_library targets to JavaScript modules and TypeScript declarations with protoc-gen-es."""

load("@aspect_rules_js//js:libs.bzl", "js_lib_helpers")
load("@aspect_rules_js//js:providers.bzl", "JsInfo", "js_info")
load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core/proto:paths.bzl", "proto_import_paths", "proto_out_dir", "proto_root")
load("//core/proto:protoc.bzl", "declare_beside_protos", "run_protoc")

_PROTO_TOOLCHAIN = "@protobuf//bazel/private:proto_toolchain_type"

_RUNTIME_PROTOS = "google/protobuf/"

_RUNTIME_LINK = "node_modules/@bufbuild/protobuf"

visibility(["//..."])

_TsProtoInfo = provider(
    doc = "The modules generated for a proto_library and its dependencies.",
    fields = {"modules": "Depset of structs, one per proto_library: label, root, the directory its import paths start in, and import_paths."},
)

def _below_bin(file):
    """Returns the path of a generated file below bin_dir."""
    return file.path.removeprefix(file.root.path + "/")

def runtime_link_dirs(label, npm_files):
    """Returns the directories below bin_dir, each empty or ending in a slash, where the repository of label links @bufbuild/protobuf."""
    paths = [_below_bin(file) for file in npm_files if file.owner.repo_name == label.repo_name]
    return [path.removesuffix(_RUNTIME_LINK) for path in paths if path.endswith(_RUNTIME_LINK)]

def runtime_reaches(label, link_dirs):
    """Returns whether Node finds @bufbuild/protobuf, linked in link_dirs, from the modules generated for the proto_library label."""
    package = (label.workspace_root + "/" + label.package).strip("/") + "/"
    return any([package.startswith(link_dir) for link_dir in link_dirs])

def proto_import_rewrites(root, module):
    """Returns the protoc-gen-es rewrite_imports values that lead from modules under root to those of another proto_library."""
    if module.root == root:
        return []
    to_bin = "../" * len(root.split("/")) if root else "./"
    return ["./{}_pb.js:{}{}".format(path.removesuffix(".proto"), to_bin, module.root) for path in module.import_paths]

def _ts_proto_aspect_impl(target, ctx):
    info = target[ProtoInfo]
    deps = ctx.rule.attr.deps
    import_paths = proto_import_paths(info)
    dep_modules = depset(transitive = [dep[_TsProtoInfo].modules for dep in deps if _TsProtoInfo in dep])
    modules = dep_modules
    sources = []
    types = []
    if not all([path.startswith(_RUNTIME_PROTOS) for path in import_paths]):
        root = proto_root(ctx.bin_dir.path, info)
        modules = depset([struct(label = target.label, root = root, import_paths = tuple(import_paths))], transitive = [dep_modules])
        sources = declare_beside_protos(ctx.actions, info, "_pb.js")
        types = declare_beside_protos(ctx.actions, info, "_pb.d.ts")
        windows = ctx.attr._exec_os[ExecOsInfo].windows
        plugin = ctx.executable._plugin.path
        args = ctx.actions.args()
        args.add("--plugin=protoc-gen-es=" + (plugin.replace("/", "\\") if windows else plugin))
        args.add("--es_out=" + proto_out_dir(ctx.bin_dir.path, info))
        args.add("--es_opt=target=js+dts,import_extension=js,js_import_style=" + ctx.attr._import_style[BuildSettingInfo].value)
        args.add_all(
            dep_modules,
            map_each = lambda module: proto_import_rewrites(root, module),
            format_each = "--es_opt=rewrite_imports=%s",
            allow_closure = True,
        )
        run_protoc(
            ctx.actions,
            info,
            args,
            windows = windows,
            executable = ctx.toolchains[_PROTO_TOOLCHAIN].proto.proto_compiler,
            toolchain = None,
            tools = [ctx.attr._plugin[DefaultInfo].files_to_run],
            env = {"BAZEL_BINDIR": "."},
            outputs = sources + types,
            mnemonic = "TsProto",
            progress_message = "Generating TypeScript for %{label}",
        )
    return [
        js_info(
            target = ctx.label,
            sources = depset(sources),
            types = depset(types),
            transitive_sources = js_lib_helpers.gather_transitive_sources(sources, deps),
            transitive_types = js_lib_helpers.gather_transitive_types(types, deps),
        ),
        _TsProtoInfo(modules = modules),
    ]

ts_proto_aspect = aspect(
    implementation = _ts_proto_aspect_impl,
    doc = "Generates the _pb.js and _pb.d.ts modules of a proto_library and its dependencies beside their sources, once for every target that uses them.",
    attr_aspects = ["deps"],
    required_providers = [ProtoInfo],
    provides = [JsInfo, _TsProtoInfo],
    attrs = {
        "_exec_os": attr.label(
            default = "//cli/exec_os",
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
        "_import_style": attr.label(
            default = "//config:typescript_proto_import_style",
            providers = [BuildSettingInfo],
        ),
        "_plugin": attr.label(
            default = "//javascript/private/quality/bin:protoc_gen_es_tool",
            executable = True,
            cfg = "exec",
        ),
    },
    toolchains = [config_common.toolchain_type(_PROTO_TOOLCHAIN, mandatory = True)],
)

def _check_runtime(label, modules, npm_files):
    """Fails unless every generated module can import @bufbuild/protobuf."""
    link_dirs = runtime_link_dirs(label, npm_files)
    for module in modules:
        if not runtime_reaches(module.label, link_dirs):
            in_root = module.label.workspace_root or not module.label.package
            fail("typescript_proto_library %s: Node cannot find @bufbuild/protobuf from the modules of %s. Link @bufbuild/protobuf in %s and add that link to deps." % (
                label,
                module.label,
                "the root package" if in_root else "//%s or a package above it" % module.label.package,
            ))

def _typescript_proto_library_impl(ctx):
    generated = ctx.attr.proto[JsInfo]
    targets = [ctx.attr.proto] + ctx.attr.deps
    transitive_sources = js_lib_helpers.gather_transitive_sources([], targets)
    npm_sources = js_lib_helpers.gather_npm_sources(srcs = [], deps = targets)
    _check_runtime(ctx.label, ctx.attr.proto[_TsProtoInfo].modules.to_list(), npm_sources.to_list())
    external_modules = {
        _below_bin(file): file
        for file in generated.transitive_sources.to_list()
        if file.owner.repo_name
    }
    return [
        DefaultInfo(
            files = generated.sources,
            runfiles = js_lib_helpers.gather_runfiles(ctx, sources = transitive_sources, deps = ctx.attr.deps).merge(ctx.runfiles(symlinks = external_modules)),
        ),
        js_info(
            target = ctx.label,
            sources = generated.sources,
            types = generated.types,
            transitive_sources = transitive_sources,
            transitive_types = js_lib_helpers.gather_transitive_types([], targets),
            npm_sources = npm_sources,
            npm_package_store_infos = js_lib_helpers.gather_npm_package_store_infos(targets),
        ),
        OutputGroupInfo(types = generated.types),
    ]

typescript_proto_library = rule(
    implementation = _typescript_proto_library_impl,
    doc = "Compiles a proto_library in any package or module to JavaScript modules with TypeScript declarations. Import <name>_pb.js from the directory of the .proto file; protos it imports are generated too.",
    attrs = {
        "deps": attr.label_list(
            doc = "Runtime of the generated modules: @bufbuild/protobuf, linked at or above the package of every proto_library it generates from. For a proto_library of another module, that is the root package.",
            providers = [JsInfo],
        ),
        "proto": attr.label(
            doc = "The proto_library to compile.",
            mandatory = True,
            providers = [ProtoInfo],
            aspects = [ts_proto_aspect],
        ),
    },
    provides = [JsInfo],
)
