"""The tables and files of @dx_pins_data."""

load("//core/private:pins_data.bzl", "pins_data_files", "pins_tables")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")

visibility("private")

_PINS = {
    "//lang:pins.json": {"archives": {"keyed": {"version": "2"}, "named": {"version": "1"}}},
    "//quality:pins.json": {"text": "a \"quoted\" line\nand a second \\ one"},
    "//tool:pins.json": {"cells": {}, "version": "3"},
}

def _tag(name, pins, **kwargs):
    return struct(name = name, pins = pins, **kwargs)

def _module(archive = [], data = [], pin = []):
    return struct(tags = struct(archive = archive, data = data, pin = pin))

def _decode(label):
    return _PINS[label]

def _checks():
    tables = pins_tables([
        _module(
            archive = [_tag("named", "//lang:pins.json", key = ""), _tag("other", "//lang:pins.json", key = "keyed")],
            data = [_tag("dx_lang", "//lang:pins.json"), _tag("dx_quality_lang", "//quality:pins.json")],
            pin = [
                _tag("built", "//tool:pins.json", build = "//tool:BUILD", compatible_with = ["//os:linux"], toolchain_type = "//tool:type"),
                _tag("declared_elsewhere", "//tool:pins.json", build = None, compatible_with = [], toolchain_type = None),
            ],
        ),
    ], _decode)
    files = pins_data_files(tables)
    return [
        expect_equal("an archive is read by its key or name", tables.archives, {"named": {"version": "1"}, "other": {"version": "2"}}),
        expect_equal("only a built pin with a type is a toolchain", tables.toolchains, {"built": {"compatible_with": ["//os:linux"], "toolchain_type": "//tool:type"}}),
        expect_equal("files", sorted(files), ["dx_lang.bzl", "pins_data.bzl", "quality_pins_data.bzl"]),
        expect_equal("a data file holds its json", files["dx_lang.bzl"], "DATA = json.decode({})\n".format(repr(json.encode(_PINS["//lang:pins.json"])))),
        expect_equal("quality data is apart", files["quality_pins_data.bzl"], "def quality_data():\n    return json.decode({})\n".format(repr(json.encode({"dx_quality_lang": _PINS["//quality:pins.json"]})))),
    ]

pins_data_tests = load_tests(_checks)
