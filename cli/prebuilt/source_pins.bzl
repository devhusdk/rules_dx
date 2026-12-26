"""Collects every file rules_dx pins on the source host of GitHub, for the source_files archive and its index."""

load("//core:fetch.bzl", "is_source_url", "source_file_path")
load("//core:pins_data.bzl", "ARCHIVES", "DATA", "PINS")
load("//core:quality_pins_data.bzl", "quality_data")
load("//deploy/private/release:inventory_texts.bzl", "inventory_text_pins")
load("//tools/bazelisk:release.bzl", "bazel_source_pins")

visibility(["//cli/prebuilt", "//tools/prebuilt"])

_MAX_VALUES = 10000000

def source_pins(pins):
    """Returns the urls by path in the archive of every download, a dict with url or urls, at any depth of pins that is on the source host and may be redistributed, and an error per one without a sha256."""
    found = {}
    errors = []
    pending = [pins]
    for _ in range(_MAX_VALUES):
        if not pending:
            break
        value = pending.pop()
        if type(value) == "list":
            pending.extend(value)
        elif type(value) == "dict":
            pending.extend(value.values())
            urls = value.get("urls") or value.get("url") or []
            urls = [urls] if type(urls) == "string" else urls
            if type(urls) != "list" or not [url for url in urls if type(url) == "string" and is_source_url(url)]:
                continue
            if value.get("redistributable") == False:
                continue
            if not value.get("sha256"):
                errors.append("{}: set sha256".format(urls[0]))
                continue
            path = source_file_path(urls, value["sha256"])
            known = found.get(path, [])
            found[path] = known + [url for url in urls if url not in known]
    return found, sorted(errors)

def pinned_source_files(license_toml, bazelversion):
    """Returns what source_pins returns for every pin of rules_dx, given the text of license.toml and .bazelversion."""
    texts, text_errors = inventory_text_pins(license_toml)
    files, errors = source_pins([
        ARCHIVES,
        DATA,
        PINS,
        quality_data(),
        bazel_source_pins(bazelversion, DATA["dx_bep"]["archives"]),
        [{"sha256": sha256, "urls": urls} for sha256, urls in texts.items()],
    ])
    return files, errors + text_errors
