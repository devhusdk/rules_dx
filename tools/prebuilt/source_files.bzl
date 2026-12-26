"""Collects every file rules_dx pins on the source host of GitHub, the content of the source_files archive."""

load("//core:fetch.bzl", "is_source_url", "source_file_path")
load("//core:fetch_files.bzl", "fetch_files")
load("//core:pins_data.bzl", "ARCHIVES", "DATA", "PINS")
load("//core:quality_pins_data.bzl", "quality_data")
load("//deploy/private/release:inventory_texts.bzl", "inventory_text_pins")

visibility("private")

_BUILD = """filegroup(
    name = "files",
    srcs = ["SOURCES"] + glob(["*/*"]),
    visibility = ["//visibility:public"],
)
"""

_MAX_VALUES = 10000000

def source_pins(pins):
    """Returns the urls by path in the archive of every download, a dict with url or urls, at any depth of pins that is on the source host, and an error per one without a sha256."""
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
            if not value.get("sha256"):
                errors.append("{}: set sha256".format(urls[0]))
                continue
            found[source_file_path(urls, value["sha256"])] = struct(sha256 = value["sha256"], urls = urls)
    return found, sorted(errors)

def _source_file_set_repo_impl(rctx):
    texts, text_errors = inventory_text_pins(rctx.read(rctx.attr.license_toml))
    files, errors = source_pins([ARCHIVES, DATA, PINS, quality_data(), [{"sha256": sha256, "urls": urls} for sha256, urls in texts.items()]])
    if errors or text_errors:
        fail("\n".join(errors + text_errors))
    fetch_files(rctx, [
        struct(canonical_id = " ".join(file.urls), path = path, sha256 = file.sha256, urls = file.urls)
        for path, file in files.items()
    ])
    rctx.file("SOURCES", "".join(["{} {}\n".format(path, " ".join(file.urls)) for path, file in sorted(files.items())]))
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

_source_file_set_repo = repository_rule(
    implementation = _source_file_set_repo_impl,
    attrs = {"license_toml": attr.label(mandatory = True, allow_single_file = True)},
)

def _source_file_set_impl(mctx):
    _source_file_set_repo(name = "dx_source_file_set", license_toml = Label("//:license.toml"))
    return mctx.extension_metadata(reproducible = True)

source_file_set = module_extension(
    implementation = _source_file_set_impl,
    doc = "Creates @dx_source_file_set, which //tools/prebuilt:source_files packs.",
)
