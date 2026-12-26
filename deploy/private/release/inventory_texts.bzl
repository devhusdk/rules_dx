"""Fetches the license texts that license.toml [[inventory]] texts entries pin by url and sha256."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:fetch_files.bzl", "fetch_files")

visibility(["//cli/prebuilt", "//tools/prebuilt"])

_REQUIRED = ["sha256", "url"]

_IN_ARCHIVE = ["member", "text_sha256"]

_BOOLS = {"false": False, "true": True}

_ARCHIVE = "_archive"

_BUILD = """filegroup(
    name = "texts",
    srcs = glob(["texts/*"], allow_empty = True),
    visibility = ["//visibility:public"],
)
"""

_WORD = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-."

def _string_end(toml, start, quote):
    pos = start
    end = -1
    for _ in range(len(toml) + 1):
        end = toml.find(quote, pos)
        if end < 0 or quote[0] != "\"":
            break
        slashes = 0
        for back in range(end - 1, start - 1, -1):
            if toml[back] != "\\":
                break
            slashes += 1
        if slashes % 2 == 0:
            break
        pos = end + 1
    if end < 0:
        return -1, -1
    extra = 0
    if len(quote) == 3:
        for _ in range(2):
            if toml.startswith(quote[0], end + 3 + extra):
                extra += 1
    return end + extra, end + len(quote) + extra

def _tokens(toml):
    tokens = []
    word = ""
    skip = 0
    line = 1
    for i in range(len(toml)):
        if i < skip:
            continue
        c = toml[i]
        if c in _WORD:
            word += c
            continue
        if word:
            tokens.append((line, "w", word))
            word = ""
        if c == "\n":
            line += 1
        elif c == "#":
            end = toml.find("\n", i)
            skip = len(toml) if end < 0 else end
        elif c == "\"" or c == "'":
            quote = c * 3 if toml.startswith(c * 3, i) else c
            start = i + len(quote)
            end, after = _string_end(toml, start, quote)
            if end < 0:
                return tokens, ["license.toml:{}: a string is not closed".format(line)]
            value = toml[start:end]
            tokens.append((line, "s", value))
            line += value.count("\n")
            skip = after
        elif not c.isspace():
            tokens.append((line, "p", c))
    return tokens, []

def _unreadable(line):
    return "license.toml:{}: a texts entry must be {{ url = \"<https url>\", sha256 = \"<hex>\" }}, may set redistributable to true or false, and sets member and text_sha256 together".format(line)

def _is_entry(fields):
    keys = sorted([key for key in fields if key != "redistributable"])
    return keys == _REQUIRED or keys == sorted(_REQUIRED + _IN_ARCHIVE)

def _texts_array(tokens, start, opened):
    entries = []
    state = "open"
    fields = {}
    key = ""
    for j in range(start, len(tokens)):
        line, kind, value = tokens[j]
        punct = value if kind == "p" else ""
        if state == "open" and punct == "]":
            return entries, j + 1, None
        elif state == "open" and punct == "{":
            fields = {}
            opened = line
            state = "key"
        elif state == "key" and kind == "w":
            key = value
            state = "eq"
        elif state == "eq" and punct == "=":
            state = "val"
        elif state == "val" and key not in fields and key != "redistributable" and kind == "s" and "\\" not in value:
            fields[key] = value
            state = "sep"
        elif state == "val" and key not in fields and key == "redistributable" and kind == "w" and value in _BOOLS:
            fields[key] = _BOOLS[value]
            state = "sep"
        elif state == "sep" and punct == ",":
            state = "key"
        elif (state == "sep" or (state == "key" and fields)) and punct == "}":
            if not _is_entry(fields):
                return entries, j + 1, _unreadable(opened)
            entries.append(fields)
            state = "after"
        elif state == "after" and punct == ",":
            state = "open"
        elif state == "after" and punct == "]":
            return entries, j + 1, None
        else:
            return entries, j + 1, _unreadable(opened if state != "open" else line)
    return entries, len(tokens), _unreadable(opened)

def _add_pin(pins, fields):
    url = fields.pop("url")
    for pin in pins:
        if {key: value for key, value in pin.items() if key != "urls"} == fields:
            if url not in pin["urls"]:
                pin["urls"].append(url)
            return
    pins.append(fields | {"urls": [url]})

def inventory_text_pins(toml):
    """Returns the texts arrays of a license.toml as pins with the keys of a pins.json, one per file with all its urls, and an error per entry it cannot read."""
    pins = []
    tokens, errors = _tokens(toml)
    if errors:
        return pins, errors
    skip = 0
    for i in range(len(tokens)):
        if i < skip or tokens[i][1] not in ("w", "s") or tokens[i][2] != "texts":
            continue
        if [t[1:] for t in tokens[i + 1:i + 3]] != [("p", "="), ("p", "[")]:
            continue
        entries, skip, problem = _texts_array(tokens, i + 3, tokens[i][0])
        if problem:
            errors.append(problem)
        for fields in entries:
            _add_pin(pins, fields)
    return pins, errors

def inventory_text_downloads(pins):
    """Returns the urls of each text that is a download itself, and the pin of each text only an archive holds, both by the sha256 of the text."""
    urls = {}
    for pin in pins:
        if "member" not in pin:
            urls.setdefault(pin["sha256"], []).extend(pin["urls"])
    archives = {
        pin["text_sha256"]: pin
        for pin in pins
        if "member" in pin and pin["text_sha256"] not in urls
    }
    return urls, archives

def _inventory_texts_repo_impl(rctx):
    pins, errors = inventory_text_pins(rctx.read(rctx.attr.license_toml))
    if errors:
        fail("\n".join(errors))
    texts, archives = inventory_text_downloads(pins)
    fetch_files(rctx, [
        struct(canonical_id = " ".join(urls), path = "texts/" + sha256, sha256 = sha256, urls = urls)
        for sha256, urls in texts.items()
    ])
    for sha256, pin in archives.items():
        fetch_pinned(rctx, urls = pin["urls"], sha256 = pin["sha256"], output = _ARCHIVE)
        member = rctx.path(_ARCHIVE + "/" + pin["member"])
        if not member.exists:
            fail("license.toml: {} holds no {}".format(pin["urls"][0], pin["member"]))
        rctx.rename(member, "texts/" + sha256)
        rctx.delete(_ARCHIVE)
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
