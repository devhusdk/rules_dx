"""Cap'n Proto C++ and Java code generation from the pinned source archives."""

load("//core:stage.bzl", "schema_root")
load("//core/codegen:schema.bzl", "schema_cc_aspect", "schema_cc_library", "schema_java_aspect", "schema_java_library")
load(":providers.bzl", "CapnprotoInfo")

visibility(["//capnproto", "//capnproto/tests"])

CAPNP_ATTRS = {
    "_capnp": attr.label(default = Label("@dx_prebuilt//:capnp"), executable = True, cfg = "exec"),
}

_CC_RUNTIME = Label("@dx_capnproto//src/capnp:capnp_runtime")

_JAVA_RUNTIME = Label("//capnproto:runtime_java")

def _plugin_out(out):
    return "-o" + out.plugin.path + ":" + schema_root(out)

def _run_capnp(ctx, schemas, plugin, out, outputs, mnemonic):
    args = ctx.actions.args()
    args.add("compile")
    args.add("--no-standard-import")
    args.add_all(schemas.transitive_imports, map_each = schema_root, uniquify = True, before_each = "-I")
    args.add_all("--src-prefix", schemas.direct_imports, map_each = schema_root, uniquify = True)
    args.add_all([struct(plugin = plugin, path = out.path, staged = out.staged)], map_each = _plugin_out)
    args.add_all([schema.staged for schema in schemas.direct_imports])
    ctx.actions.run(
        executable = ctx.executable._capnp,
        toolchain = None,
        tools = [plugin],
        inputs = schemas.staged,
        outputs = outputs,
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = mnemonic,
        progress_message = "capnp compile -o" + plugin.basename + " %{label}",
    )

def _generate_cc(ctx, target, schemas):
    subdir = target.label.name + "_capnp_cc"
    headers = [ctx.actions.declare_file(subdir + "/" + src.short_path + ".h") for src in schemas.direct_srcs]
    sources = [ctx.actions.declare_file(subdir + "/" + src.short_path + ".c++") for src in schemas.direct_srcs]
    out = struct(path = schemas.direct_imports[0].path + ".h", staged = headers[0])
    _run_capnp(ctx, schemas, ctx.executable._capnpc_cxx, out, headers + sources, "CapnpCpp")
    out_root = schema_root(out)
    return struct(srcs = sources, hdrs = headers, includes = [out_root], quote_includes = [out_root])

capnproto_cc_aspect = schema_cc_aspect(
    info = CapnprotoInfo,
    generate = _generate_cc,
    attrs = CAPNP_ATTRS | {
        "_capnpc_cxx": attr.label(default = Label("@dx_capnproto//src/capnp:capnpc-c++"), executable = True, cfg = "exec"),
    },
    runtime = _CC_RUNTIME,
)

capnproto_cc_library = schema_cc_library(
    kind = "capnp",
    info = CapnprotoInfo,
    cc_aspect = capnproto_cc_aspect,
    runtime = _CC_RUNTIME,
    doc = "C++ code and runtime for capnproto_library schemas. Each library is generated and compiled once, by its own aspect.",
)

def _generate_java(ctx, _target, schemas, path):
    tree = ctx.actions.declare_directory(path)
    _run_capnp(ctx, schemas, ctx.executable._capnpc_java, struct(path = "", staged = tree), [tree], "CapnpJava")
    return [tree]

capnproto_java_aspect = schema_java_aspect(
    info = CapnprotoInfo,
    generate = _generate_java,
    attrs = CAPNP_ATTRS | {
        "_capnpc_java": attr.label(default = Label("@dx_capnproto_java//:capnpc-java"), executable = True, cfg = "exec"),
    },
    runtime = _JAVA_RUNTIME,
    subdir = "_capnp_java",
    mnemonic = "CapnpJava",
)

capnproto_java_library = schema_java_library(
    kind = "capnp",
    info = CapnprotoInfo,
    java_aspect = capnproto_java_aspect,
    runtime = _JAVA_RUNTIME,
    doc = "Java classes and runtime for capnproto_library schemas. Each library is generated and compiled once, by its own aspect. Every schema needs the $Java.package annotation from /capnp/java.capnp.",
)
