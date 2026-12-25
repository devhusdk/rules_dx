"""FlatBuffers breaking-change check (flatc --conform)."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//core:stage.bzl", "schema_root")
load("//core:wrapper.bzl", "dx_quality_sources")
load(":defs.bzl", "resolve_root")
load(":providers.bzl", "FlatBuffersInfo")

visibility(["//flatbuffers", "//flatbuffers/tests"])

def _conform_impl(ctx):
    lib = ctx.attr.library[FlatBuffersInfo]
    base = ctx.attr.baseline[FlatBuffersInfo]
    root = resolve_root("flatbuffers_conform", ctx.label, ctx.attr.library, ctx.file.root)
    baseline_root = resolve_root("flatbuffers_conform baseline", ctx.label, ctx.attr.baseline, ctx.file.baseline_root)
    out = ctx.actions.declare_directory(ctx.label.name + "_conform")
    args = ctx.actions.args()
    args.add_all(lib.transitive_imports, map_each = schema_root, uniquify = True, before_each = "-I")
    args.add("--conform", baseline_root.staged)
    args.add_all(base.transitive_imports, map_each = schema_root, uniquify = True, before_each = "--conform-includes")
    args.add_all("-o", [out], expand_directories = False)
    args.add(root.staged)
    ctx.actions.run(
        executable = ctx.executable._flatc,
        inputs = depset(transitive = [lib.staged, base.staged]),
        outputs = [out],
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = "FlatcConform",
        progress_message = "flatc --conform " + root.path,
    )
    return [
        DefaultInfo(files = depset([out])),
        dx_quality_sources([], [], str(ctx.label)),
    ]

flatbuffers_conform = rule(
    implementation = _conform_impl,
    doc = "Runs flatc --conform of a library root against a baseline root.",
    attrs = {
        "library": attr.label(providers = [FlatBuffersInfo], mandatory = True, doc = "flatbuffers_library to check."),
        "root": attr.label(allow_single_file = [".fbs"], doc = "Root schema of library; optional when it owns one schema."),
        "baseline": attr.label(providers = [FlatBuffersInfo], mandatory = True, doc = "flatbuffers_library holding the previous schema."),
        "baseline_root": attr.label(allow_single_file = [".fbs"], doc = "Root schema of baseline; optional when it owns one schema."),
        "_flatc": attr.label(default = Label("@dx_prebuilt//:flatc"), executable = True, cfg = "exec"),
    },
)

def flatbuffers_conform_test(name, library, baseline, root = None, baseline_root = None, **kwargs):
    """Fails the build when library breaks compatibility with baseline."""
    flatbuffers_conform(
        name = name + "_conform",
        library = library,
        baseline = baseline,
        root = root,
        baseline_root = baseline_root,
        tags = ["manual"],
        testonly = True,
        visibility = kwargs.get("visibility"),
    )
    build_test(name = name, targets = [":" + name + "_conform"], **kwargs)
