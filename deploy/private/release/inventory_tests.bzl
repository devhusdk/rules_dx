"""Tests for the shipped crate inventory."""

load("//core:license_text.bzl", "license_text_path")
load("//core:package_metadata.bzl", "license_text_name")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//deploy/private:native_runtime.bzl", "native_runtime")
load(":inventory.bzl", "ShippedCratesInfo", "crate_name_tag", "inventory_text_path", "license_text_member", "shipped_crates_aspect", "shipped_inventory")
load(":inventory_texts.bzl", "inventory_text_downloads", "inventory_text_pins")

visibility("private")

_SHA_A = "a" * 64

_SHA_B = "b" * 64

_PINNED = """[[inventory]]
package = "x"
texts = [
    { url = "https://a.example/LICENSE-MIT", sha256 = "%s" },
    { sha256 = "%s", url = "https://b.example/LICENSE" },
    { url = "https://mirror.example/LICENSE-MIT", sha256 = "%s" }
]
""" % (_SHA_A, _SHA_B, _SHA_A)

_LAYOUTS = """# texts = [{ url = "https://commented.example/LICENSE", sha256 = "%s" }]
[[exception]]
package = "y"
extra = { url = "https://other.example/LICENSE", sha256 = "%s" }
reason = "texts = [{ url = 'https://string.example/LICENSE', sha256 = 'x' }]"

[[inventory]]
package = "one"
texts = [{ url = "https://one.example/LICENSE", sha256 = "%s" }] # trailing comment

[[inventory]]
package = "two"
texts = [ # why
  { url = "https://two.example/LICENSE-A", sha256 = "%s" }, # a
  # between entries
  { url = "https://two.example/LICENSE-B", sha256 = "%s", },
]
""" % (_SHA_B, _SHA_B, _SHA_A, _SHA_A, _SHA_B)

_ARCHIVE_PIN = {
    "member": "a/LICENSE.md",
    "redistributable": False,
    "sha256": _SHA_A,
    "text_sha256": _SHA_B,
    "urls": ["https://a.example/a.tar.gz"],
}

_IN_ARCHIVE = """[[inventory]]
texts = [{ url = "https://a.example/a.tar.gz", sha256 = "%s", member = "a/LICENSE.md", text_sha256 = "%s", redistributable = false }]
[[inventory]]
texts = [{ redistributable = false, url = "https://a.example/a.tar.gz", member = "a/LICENSE.md", sha256 = "%s", text_sha256 = "%s" }]
""" % (_SHA_A, _SHA_B, _SHA_A, _SHA_B)

_UNREADABLE = "license.toml:{}: a texts entry must be {{ url = \"<https url>\", sha256 = \"<hex>\" }}, may set redistributable to true or false, and sets member and text_sha256 together"

_STRINGS = '''a = "x \\" texts = [{ url = "https://no.example/LICENSE", sha256 = "%s" }]"
b = """has \\""" texts = [{ url = "https://no.example/LICENSE", sha256 = "%s" }] and ends with a quote\\""""
c = \'\'\'raw "quotes" and \\ texts = [{ url = "https://no.example/LICENSE", sha256 = "%s" }]\'\'\'
texts = [{ url = "https://q.example/LICENSE", sha256 = "%s" }]
"texts" = [{ url = "https://r.example/LICENSE", sha256 = "%s" }]
''' % (_SHA_B, _SHA_B, _SHA_B, _SHA_A, _SHA_B)

def inventory_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "license_text_name keeps license, licence, copying and notice files",
                [license_text_name(n) for n in ["LICENSE-MIT", "licence.txt", "COPYING", "NOTICE", "Notice.md"]],
                [True, True, True, True, True],
            ),
            expect_equal(
                "license_text_name drops other files",
                [license_text_name(n) for n in ["README.md", "Cargo.toml", "MYLICENSE"]],
                [False, False, False],
            ),
            expect_equal(
                "license_text_path keeps texts at any depth and every file of a license directory",
                [license_text_path(n) for n in ["LICENSE", "LICENSES/MIT.txt", "src/zlib/LICENSE", "src/lib.rs", "docs/MYLICENSE"]],
                [True, True, True, False, False],
            ),
            expect_equal(
                "license_text_member keeps root texts and LICENSES/ files only",
                [license_text_member(n) for n in ["LICENSE", "LICENSES/MIT.txt", "LICENSES/a/MIT.txt", "src/LICENSE", "README.md"]],
                [True, True, False, False, False],
            ),
            expect_equal(
                "crate_name_tag reads the crate-name tag",
                crate_name_tag(["crate-name=aho-corasick", "manual"]),
                "aho-corasick",
            ),
            expect_equal(
                "crate_name_tag is empty without the tag",
                crate_name_tag(["manual"]),
                "",
            ),
            expect_equal(
                "inventory_text_downloads groups the urls of each pinned sha256",
                inventory_text_downloads(inventory_text_pins(_PINNED)[0]),
                ({_SHA_A: ["https://a.example/LICENSE-MIT", "https://mirror.example/LICENSE-MIT"], _SHA_B: ["https://b.example/LICENSE"]}, {}),
            ),
            expect_equal(
                "inventory_text_pins reads inline, commented and spread layouts and skips other tables",
                inventory_text_pins(_LAYOUTS),
                ([
                    {"sha256": _SHA_A, "urls": ["https://one.example/LICENSE", "https://two.example/LICENSE-A"]},
                    {"sha256": _SHA_B, "urls": ["https://two.example/LICENSE-B"]},
                ], []),
            ),
            expect_equal(
                "inventory_text_pins reads the optional keys and joins equal entries",
                inventory_text_pins(_IN_ARCHIVE),
                ([_ARCHIVE_PIN], []),
            ),
            expect_equal(
                "inventory_text_downloads takes a text from an archive only when no url serves the text itself",
                [inventory_text_downloads(pins) for pins in [
                    [_ARCHIVE_PIN],
                    [_ARCHIVE_PIN, {"sha256": _SHA_B, "urls": ["https://b.example/LICENSE"]}],
                ]],
                [({}, {_SHA_B: _ARCHIVE_PIN}), ({_SHA_B: ["https://b.example/LICENSE"]}, {})],
            ),
            expect_equal(
                "inventory_text_pins reports a texts entry it cannot read",
                [inventory_text_pins("texts = [\n" + entry + "\n]")[1] for entry in [
                    '{ url = "https://a.example/LICENSE" }',
                    '{ url = "https://a.example/LICENSE", sha256 = "%s", extra = "x" }' % _SHA_A,
                    '{ url = "https://a.example/LICENSE" sha256 = "%s" }' % _SHA_A,
                    '"https://a.example/LICENSE"',
                    '{ url = "https://a.example/LICENSE", sha256 = "%s", redistributable = "false" }' % _SHA_A,
                    '{ url = "https://a.example/LICENSE", sha256 = "%s", redistributable = no }' % _SHA_A,
                    '{ url = "https://a.example/a.tar.gz", sha256 = "%s", member = "a/LICENSE" }' % _SHA_A,
                    '{ url = "https://a.example/a.tar.gz", sha256 = "%s", text_sha256 = "%s" }' % (_SHA_A, _SHA_B),
                ]],
                [[_UNREADABLE.format(2)]] * 8,
            ),
            expect_equal(
                "inventory_text_pins skips quotes inside multi-line strings and reads a quoted key",
                inventory_text_pins(_STRINGS),
                ([{"sha256": _SHA_A, "urls": ["https://q.example/LICENSE"]}, {"sha256": _SHA_B, "urls": ["https://r.example/LICENSE"]}], []),
            ),
            expect_equal(
                "inventory_text_pins reports an array left open at the line it started",
                inventory_text_pins("a = 1\ntexts = [\n")[1],
                [_UNREADABLE.format(2)],
            ),
            expect_equal(
                "inventory_text_pins reports an unclosed string",
                inventory_text_pins('texts = [{ url = "https://a.example/LICENSE')[1],
                ["license.toml:1: a string is not closed"],
            ),
            expect_equal(
                "inventory_text_path keys texts by crate and version",
                inventory_text_path("cell_inventory", "serde", "1.0.0"),
                "cell_inventory_texts/cargo/serde-1.0.0/LICENSE",
            ),
        ],
    )

def _shipped_crates_probe_impl(ctx):
    """Writes which probed crates the aspect found."""
    found = [c.crate for c in ctx.attr.app[ShippedCratesInfo].crates.to_list()]
    lines = [p + (" present" if p in found else " absent") for p in ctx.attr.probes]
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, "\n".join(lines) + "\n")
    return [DefaultInfo(files = depset([out]))]

_shipped_crates_probe = rule(
    implementation = _shipped_crates_probe_impl,
    doc = "Writes one present or absent line per probed crate name.",
    attrs = {
        "app": attr.label(mandatory = True, aspects = [shipped_crates_aspect]),
        "probes": attr.string_list(mandatory = True),
    },
)

def inventory_file_tests(name, app, present, absent, texts_contain = [], size = None):
    """Checks the inventory of one binary lists `present` crates and skips `absent` ones."""
    shipped_inventory(name = name + "_inventory", app = app)
    _shipped_crates_probe(
        name = name + "_probe",
        app = app,
        probes = present + absent,
    )
    file_checks = {
        ":" + name + "_inventory": "\n".join([c + "|cargo|" for c in present]),
        ":" + name + "_probe": "\n".join([c + " present" for c in present] + [c + " absent" for c in absent]),
    }
    if texts_contain:
        native.genrule(
            name = name + "_all_texts",
            srcs = [":" + name + "_inventory_texts"],
            outs = [name + "_all_texts.txt"],
            cmd = "find -L $(execpaths :" + name + "_inventory_texts) -type f | sort | xargs cat > $@",
        )
        file_checks[":" + name + "_all_texts"] = "\n".join(texts_contain)
    starlark_test(
        name = name,
        size = size,
        mode = "execution",
        file_checks = file_checks,
    )

def inventory_runtime_file_tests(name, app):
    """Checks the runtime records hold the sha256 of the bytes the runtime ships."""
    native.genrule(
        name = name + "_notice_text",
        outs = [name + "_notice.txt"],
        cmd = "echo runtime notice words > $@",
    )
    native_runtime(
        name = name + "_runtime",
        srcs = [name + "_lib.so"],
        notice = ":" + name + "_notice_text",
        redistribution = "app_local",
        source = "fixture",
        version = "1.2",
    )
    shipped_inventory(name = name + "_inventory", app = app, runtimes = [":" + name + "_runtime"])
    starlark_test(
        name = name,
        mode = "execution",
        file_checks = {
            ":" + name + "_inventory_runtimes": "\n".join([
                "runtime-inventory/v1",
                name + "_runtime",
                "1.2",
                "app_local",
                name + "_lib.so",
                "39c6c01f30d6b5e3bc7f2e2bed8aebac8bfb8dba43d5359a9ca00f7a26c37419",
                "runtime notice words",
            ]),
        },
    )
