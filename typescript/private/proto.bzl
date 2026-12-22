"""Compiles proto_library targets to JavaScript modules and TypeScript declarations with protoc-gen-es."""

load("@aspect_rules_js//js:libs.bzl", "js_lib_helpers")
load("@aspect_rules_js//js:providers.bzl", "JsInfo", "js_info")
load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core/proto:paths.bzl", "proto_import_paths", "proto_out_dir", "proto_root")
load("//core/proto:protoc.bzl", "declare_beside_protos", "run_protoc")

_PROTO_TOOLCHAIN = "@protobuf//bazel/private:proto_toolchain_type"

_RUNTIME_PROTOS = "google/protobuf/"

visibility(["//..."])

_TsProtoInfo = provider(
    doc = "The modules generated for a proto_library and its dependencies.",
    fields = {"modules": "Depset of structs, one per proto_library: root, the directory its import paths start in, and import_paths."},
)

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
        modules = depset([struct(root = root, import_paths = tuple(import_paths))], transitive = [dep_modules])
        sources = declare_beside_protos(ctx.actions, info, "_pb.js")
        types = declare_beside_protos(ctx.actions, info, "_pb.d.ts")
        windows = ctx.attr._exec_os[ExecOsInfo].windows
        plugin = ctx.executable._plugin.path
        args = ctx.actions.args()
        args.add("--plugin=protoc-gen-es=" + (plugin.replace("/", "\\") if windows else plugin))
        args.add("--es_out=" + proto_out_dir(ctx.bin_dir.path, info))
        args.add("--es_opt=target=js+dts,import_extension=js")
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
        "_plugin": attr.label(
            default = "//javascript/private/quality/bin:protoc_gen_es_tool",
            executable = True,
            cfg = "exec",
        ),
    },
    toolchains = [config_common.toolchain_type(_PROTO_TOOLCHAIN, mandatory = True)],
)

def _typescript_proto_library_impl(ctx):
    generated = ctx.attr.proto[JsInfo]
    targets = [ctx.attr.proto] + ctx.attr.deps
    transitive_sources = js_lib_helpers.gather_transitive_sources([], targets)
    return [
        DefaultInfo(
            files = generated.sources,
            runfiles = js_lib_helpers.gather_runfiles(ctx, sources = transitive_sources, deps = ctx.attr.deps),
        ),
        js_info(
            target = ctx.label,
            sources = generated.sources,
            types = generated.types,
            transitive_sources = transitive_sources,
            transitive_types = js_lib_helpers.gather_transitive_types([], targets),
            npm_sources = js_lib_helpers.gather_npm_sources(srcs = [], deps = targets),
            npm_package_store_infos = js_lib_helpers.gather_npm_package_store_infos(targets),
        ),
        OutputGroupInfo(types = generated.types),
    ]

typescript_proto_library = rule(
    implementation = _typescript_proto_library_impl,
    doc = "Compiles a proto_library in any package to ES modules with TypeScript declarations. Import <name>_pb.js from the directory of the .proto file; protos it imports are generated too.",
    attrs = {
        "deps": attr.label_list(
            doc = "Runtime of the generated modules: @bufbuild/protobuf, linked in the package of the .proto file or one above it.",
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
