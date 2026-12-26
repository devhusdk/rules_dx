"""Rust targets with a default crate name or crate root, and the name and root that rustc gets for them."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_rust//rust:defs.bzl", "rust_common")
load("//core/modules:versions.bzl", "RUST_EDITION")
load("//rust:defs.bzl", "rust_bench", "rust_binary", "rust_build_script", "rust_library", "rust_proc_macro", "rust_shared_library", "rust_static_library", "rust_test")

visibility("private")

_KINDS = {
    "rust_bench": rust_bench,
    "rust_binary": rust_binary,
    "rust_build_script": rust_build_script,
    "rust_library": rust_library,
    "rust_proc_macro": rust_proc_macro,
    "rust_shared_library": rust_shared_library,
    "rust_static_library": rust_static_library,
    "rust_test": rust_test,
}

_COMPILED_SUFFIXES = {
    "rust_bench": "_bin",
    "rust_build_script": "_",
}

def _built_crates_impl(ctx):
    built = []
    for target, written in ctx.attr.crates.items():
        crate = target[rust_common.crate_info] if rust_common.crate_info in target else target[rust_common.test_crate_info].crate
        built.append(json.decode(written) | {
            "built_name": crate.name,
            "built_root": crate.root.short_path.removeprefix(ctx.label.package + "/"),
        })
    ctx.actions.write(ctx.outputs.out, json.encode_indent(built) + "\n")
    return [coverage_common.instrumented_files_info(ctx, dependency_attributes = [])]

_built_crates = rule(
    implementation = _built_crates_impl,
    doc = "Writes the attributes of every crate with the crate name and root it is compiled with. Coverage adds no files of the crates, because empty sources do not compile.",
    attrs = {
        "crates": attr.label_keyed_string_dict(
            doc = "The compiled targets, each with its written attributes as JSON.",
            mandatory = True,
            providers = [[rust_common.crate_info], [rust_common.test_crate_info]],
        ),
        "out": attr.output(doc = "The JSON file.", mandatory = True),
    },
)

def built_crates(name, out, crates, visibility = None):
    """Declares each (kind, attributes) of crates with empty sources and writes what it is compiled as to out."""
    written = {}
    sources = {}
    for kind, attrs in crates:
        sources.update({src: None for src in attrs["srcs"]})
        _KINDS[kind](edition = RUST_EDITION, tags = ["manual"], **attrs)
        written[":" + attrs["name"] + _COMPILED_SUFFIXES.get(kind, "")] = json.encode(attrs | {"kind": kind})
    for src in sources:
        write_file(
            name = src + "_source",
            out = src,
            tags = ["manual"],
        )
    _built_crates(
        name = name,
        testonly = True,
        out = out,
        crates = written,
        visibility = visibility,
    )
