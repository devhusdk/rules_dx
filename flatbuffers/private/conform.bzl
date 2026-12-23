"""FlatBuffers breaking-change check (flatc --conform)."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//core:wrapper.bzl", "dx_quality_sources")
load(":defs.bzl", "FlatBuffersInfo", "resolve_root")

visibility(["//flatbuffers", "//flatbuffers/tests"])

def _conform_impl(ctx):
    lib = ctx.attr.library[FlatBuffersInfo]
    base = ctx.attr.baseline[FlatBuffersInfo]
    root = resolve_root("flatbuffers_conform", ctx.label, ctx.attr.library, ctx.file.root)
    baseline_root = resolve_root("flatbuffers_conform baseline", ctx.label, ctx.attr.baseline, ctx.file.baseline_root)
    out = ctx.actions.declare_directory(ctx.label.name + "_conform")
    args = ["-I", ".", "--conform", baseline_root.path, "--conform-includes", ".", "-o", out.path, root.path]
    ctx.actions.run(
        executable = ctx.executable._flatc,
        inputs = depset(transitive = [lib.transitive_srcs, base.transitive_srcs]),
        outputs = [out],
        arguments = args,
        mnemonic = "FlatcConform",
        progress_message = "flatc --conform " + root.short_path,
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
