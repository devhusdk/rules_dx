"""Fetches the license texts that license.toml [[inventory]] texts entries pin by url and sha256."""

_TEXT_KEYS = ["sha256", "url"]

_BUILD = """filegroup(
    name = "texts",
    srcs = glob(["texts/*"], allow_empty = True),
    visibility = ["//visibility:public"],
)
"""

def _inline_table(entry):
    parts = entry[1:-1].split("\"")
    if len(parts) % 2 == 0 or parts[-1].strip() != "":
        return None
    fields = {}
    for index in range(0, len(parts) - 1, 2):
        separator = parts[index].strip()
        if index > 0:
            if not separator.startswith(","):
                return None
            separator = separator[1:].strip()
        if not separator.endswith("="):
            return None
        fields[separator[:-1].strip()] = parts[index + 1]
    return fields

def inventory_text_pins(toml):
    """Returns the urls of each pinned sha256 in the texts entries of a license.toml, and the lines it cannot read."""
    pins = {}
    errors = []
    for number, line in enumerate(toml.splitlines()):
        entry = line.strip().removesuffix(",").strip()
        if not (entry.startswith("{") and entry.endswith("}")):
            continue
        fields = _inline_table(entry)
        if fields == None or sorted(fields.keys()) != _TEXT_KEYS:
            errors.append("license.toml:{}: a texts entry is one line: {{ url = \"<https url>\", sha256 = \"<hex>\" }}".format(number + 1))
            continue
        urls = pins.setdefault(fields["sha256"], [])
        if fields["url"] not in urls:
            urls.append(fields["url"])
    return pins, errors

def _inventory_texts_repo_impl(rctx):
    pins, errors = inventory_text_pins(rctx.read(rctx.attr.license_toml))
    if errors:
        fail("\n".join(errors))
    for sha256, urls in sorted(pins.items()):
        rctx.download(url = urls, sha256 = sha256, output = "texts/" + sha256)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

inventory_texts_repo = repository_rule(
    implementation = _inventory_texts_repo_impl,
    doc = "Downloads each license.toml [[inventory]] text to texts/<sha256> and exposes them as :texts.",
    attrs = {"license_toml": attr.label(mandatory = True, allow_single_file = True, doc = "The license.toml to read.")},
)

def _inventory_texts_impl(mctx):
    inventory_texts_repo(name = "dx_inventory_texts", license_toml = Label("//:license.toml"))
    return mctx.extension_metadata(reproducible = True)

inventory_texts = module_extension(
    implementation = _inventory_texts_impl,
    doc = "Creates @dx_inventory_texts, the pinned license texts the release NOTICE reads for crates that ship none.",
)
