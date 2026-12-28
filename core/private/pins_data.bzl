"""The tables of every dx_pins tag and the @dx_pins_data repository that holds them for load()."""

visibility("//...")

_QUALITY_PREFIX = "dx_quality_"

def pins_tables(modules, decode):
    """Returns the pins.json content of every dx_pins tag, decoded by decode(label), by tag name."""
    tables = struct(archives = {}, data = {}, pins = {}, toolchains = {})
    for mod in modules:
        for kind, table, tags in [("archive", tables.archives, mod.tags.archive), ("data", tables.data, mod.tags.data), ("pin", tables.pins, mod.tags.pin)]:
            for tag in tags:
                if tag.name in table:
                    fail("dx_pins.{} {} is declared twice".format(kind, tag.name))
                value = decode(tag.pins)
                if kind == "archive":
                    key = tag.key or tag.name
                    if key not in value.get("archives", {}):
                        fail("{}: no archives entry {}".format(tag.pins, key))
                    value = value["archives"][key]
                table[tag.name] = value
                if kind == "pin" and tag.build != None and tag.toolchain_type != None:
                    tables.toolchains[tag.name] = {"compatible_with": tag.compatible_with, "toolchain_type": str(tag.toolchain_type)}
    return tables

def _decoded(value):
    return "json.decode({})".format(repr(json.encode(value)))

def pins_data_files(tables):
    """Returns the .bzl files of @dx_pins_data by name."""
    quality = {name: value for name, value in tables.data.items() if name.startswith(_QUALITY_PREFIX)}
    data = sorted([name for name in tables.data if name not in quality])
    files = {name + ".bzl": "DATA = {}\n".format(_decoded(tables.data[name])) for name in data}
    lines = ["load(\":{name}.bzl\", _{name} = \"DATA\")".format(name = name) for name in data]
    lines.append("DATA = {{{}}}".format(", ".join(["\"{name}\": _{name}".format(name = name) for name in data])))
    lines.append("PINS = " + _decoded(tables.pins))
    lines.append("ARCHIVES = " + _decoded(tables.archives))
    lines.append("TOOLCHAINS = " + _decoded(tables.toolchains))
    lines.append("QUALITY_NAMES = " + _decoded(sorted(quality)))
    files["pins_data.bzl"] = "\n".join(lines) + "\n"
    files["quality_pins_data.bzl"] = "def quality_data():\n    return {}\n".format(_decoded(quality))
    return files

_BUILD = """filegroup(
    name = "bzl_srcs",
    srcs = glob(["*.bzl"]),
    visibility = ["//visibility:public"],
)
"""

def _pins_data_repo_impl(rctx):
    for name, text in rctx.attr.files.items():
        rctx.file(name, text, executable = False)
    rctx.file("BUILD.bazel", _BUILD, executable = False)
    return rctx.repo_metadata(reproducible = True)

pins_data_repo = repository_rule(
    implementation = _pins_data_repo_impl,
    attrs = {
        "files": attr.string_dict(doc = "Text of each file by name.", mandatory = True),
    },
    doc = "Writes the .bzl files that hold the pins of every dx_pins tag.",
)
