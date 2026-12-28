"""Cap'n Proto C++ code generation from the pinned source archives."""

load("//core:stage.bzl", "schema_root")
load("//core/codegen:schema.bzl", "schema_cc_aspect", "schema_cc_library")
load(":providers.bzl", "CapnprotoInfo")

visibility(["//capnproto", "//capnproto/tests"])

CAPNP_ATTRS = {
    "_capnp": attr.label(default = Label("@dx_prebuilt//:capnp"), executable = True, cfg = "exec"),
}

_CC_RUNTIME = Label("@dx_capnproto//src/capnp:capnp_runtime")

def _plugin_out(out):
    return "-o" + out.plugin.path + ":" + schema_root(out)

def run_capnp(ctx, schemas, plugin, out, outputs, mnemonic):
    """Runs capnp compile with one generator plugin over the schemas."""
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
    headers = [ctx.actions.declare_file(subdir + "/" + entry.path + ".h") for entry in schemas.direct_imports]
    sources = [ctx.actions.declare_file(subdir + "/" + entry.path + ".c++") for entry in schemas.direct_imports]
    out = struct(path = schemas.direct_imports[0].path + ".h", staged = headers[0])
    run_capnp(ctx, schemas, ctx.executable._capnpc_cxx, out, headers + sources, "CapnpCpp")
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
