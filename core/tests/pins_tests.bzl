"""The checks every pins.json shares."""

load("//core:pinned_archive.bzl", "ARCHIVE_TYPES")
load("//core:toolchain.bzl", "digest_problems", "pin_checks")
load("//core/private:pins_data.bzl", "ARCHIVES", "DATA", "PINS")
load("//core/private:quality_pins_data.bzl", "QUALITY_DATA")
load("//core/private/testing:defs.bzl", "expect_equal", "expect_true", "starlark_test")

def _archive(pin):
    return struct(
        archive = pin["urls"][0].rpartition("/")[2],
        sha256 = pin["sha256"],
        urls = pin["urls"],
    )

def _names_commit(url):
    return any([len(part) == 40 and all([c in "0123456789abcdef" for c in part.elems()]) for part in url.split("/")])

def _names_version(pin):
    url = pin["urls"][0]
    return pin["version"].replace("+", "%2B") in url or pin["version"] in url or _names_commit(url)

def _checks():
    checks = [expect_true("pins are read", len(PINS) > 0)]
    for name, pins in PINS.items():
        cells = {cell: _archive(pin) for cell, pin in pins["cells"].items() if "urls" in pin}
        checks += [
            expect_true(name + " has cells", len(cells) > 0),
            expect_true(name + " binaries are set", all([pin["binary"] != "" for pin in pins["cells"].values()])),
        ]
        for cell, pin in pins["cells"].items():
            if "ghcr_scope" in pin:
                checks += pin_checks({cell: cells[cell]}, "sha256:" + pin["sha256"])
        checks += pin_checks({c: v for c, v in cells.items() if "ghcr_scope" not in pins["cells"][c]}, pins["version"])
    for name, pins in PINS.items() + DATA.items() + QUALITY_DATA.items() + ARCHIVES.items():
        checks.append(expect_equal(name + " digests and urls", digest_problems(name, pins), []))
    for name, pins in DATA.items() + QUALITY_DATA.items():
        if not any([key in pins for key in ["cells", "archives", "hex"]]):
            continue
        cell_entries = pins.get("cells", {}).values()
        entries = cell_entries + pins.get("archives", {}).values() + pins.get("hex", {}).values()
        entries = [entry for entry in entries if "components" not in entry and "stub" not in entry]
        for cell in cell_entries:
            entries += cell.get("components", {}).values()
        checks += [
            expect_true(name + " has entries", len(entries) > 0),
            expect_true(name + " cells are host cells", all([cell in ["linux_arm64", "linux_x86_64", "macos_arm64", "macos_x86_64", "windows_arm64", "windows_x86_64"] for cell in pins.get("cells", {})])),
        ]
    checks.append(expect_true("archives are read", len(ARCHIVES) > 0))
    for name, pin in ARCHIVES.items():
        checks += [
            expect_true(name + " url names the version or a commit", _names_version(pin)),
            expect_true(name + " type is file, jar or an archive type", pin.get("type", "") in ["", "file", "jar"] + ARCHIVE_TYPES),
            expect_true(name + " path is only set on a file", pin.get("type", "") == "file" or "path" not in pin),
            expect_true(name + " executable is only set on a file", pin.get("type", "") == "file" or "executable" not in pin),
        ]
    checks += [
        expect_true("file entries are read", any([pin.get("type") == "file" and pin.get("executable", False) for pin in ARCHIVES.values()])),
        expect_true("jar entries are read", any([pin.get("type") == "jar" for pin in ARCHIVES.values()])),
        expect_true("archive types are read", any([pin.get("type") in ARCHIVE_TYPES for pin in ARCHIVES.values()])),
    ]
    return checks

def pins_tests(name):
    """Declares the test that runs pin_checks over every pins.json."""
    starlark_test(
        name = name,
        mode = "load",
        checks = _checks(),
    )
