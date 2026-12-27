"""Fills in the defaults of a lang.json and picks what Starlark reads from it."""

visibility("//...")

_STARLARK_KEYS = [
    "limits",
    "platforms",
    "quality",
    "rule_files",
    "setup",
    "title",
    "toolchains",
    "tools",
    "unmanaged_lockfiles",
    "unsupported",
]

_CORE_FAMILY_KEYS = ["bzl", "classes", "file_extensions", "file_names", "no_linter"]

_LANGS_VISIBILITY = [
    "@rules_dx//ansible/...",
    "@rules_dx//avro/...",
    "@rules_dx//cc/private/quality",
    "@rules_dx//config/...",
    "@rules_dx//core/...",
    "@rules_dx//fortran/private/quality",
    "@rules_dx//gazelle",
    "@rules_dx//haskell/...",
    "@rules_dx//julia/...",
    "@rules_dx//ocaml/...",
    "@rules_dx//perl/...",
    "@rules_dx//ruby/...",
    "@rules_dx//rust/tests",
    "@rules_dx//tools/...",
]

def with_defaults(manifest):
    """Returns the manifest with the quality and docs entries it leaves out, and capabilities turned into aspects."""
    filled = dict(manifest)
    quality = manifest.get("quality")
    docs = manifest.get("docs")
    if docs != None:
        filled["docs"] = {"aspects": ["real_{}_docs_aspect".format(manifest["name"])]} | docs
    if quality != None:
        family = quality.get("family", manifest["name"])
        filled_quality = {"classes": [family]} | quality
        capabilities = filled_quality.pop("capabilities", None)
        if capabilities != None:
            aspects = {name: ["real_{}_{}_aspect".format(family, name)] for name in capabilities}
            filled_quality["aspects"] = aspects | quality.get("aspects", {})
        filled["quality"] = filled_quality
    return filled

def names_error(manifests):
    """Returns why the names of the manifests cannot be keys, or an empty string."""
    seen = {}
    for manifest in manifests.values():
        name = manifest["name"]
        if name in seen:
            return "lang.json name {} is used twice".format(name)
        seen[name] = True
    return ""

def starlark_langs(manifests):
    """Returns the entries that Starlark reads, keyed by manifest name."""
    return {
        manifest["name"]: {key: manifest[key] for key in _STARLARK_KEYS if key in manifest}
        for manifest in manifests.values()
    }

def core_families_error(core):
    """Returns what is wrong with the quality rows of core_aspects.json, or an empty string."""
    seen = {}
    for row in core["quality"]:
        family = row.get("family")
        if family == None:
            if not row.get("aspects"):
                return "core_aspects row {} names no family or aspects".format(row["bzl"])
            if not row.get("file_extensions") and not row.get("file_names"):
                return "core_aspects row {} names no family or file marks".format(row["bzl"])
            continue
        if "classes" not in row:
            return "core_aspects family {} needs classes".format(family)
        if family in seen:
            return "core_aspects family {} is listed twice".format(family)
        seen[family] = True
    return ""

def core_families(core):
    """Returns the quality file, classes, file marks and missing-linter reason of each family in core_aspects.json."""
    return {
        row["family"]: {key: row[key] for key in _CORE_FAMILY_KEYS if key in row}
        for row in core["quality"]
        if "family" in row
    }

def lock_files(manifests):
    """Returns the sorted names and patterns of every lock file that a manifest names."""
    found = {}
    for manifest in manifests.values():
        for hub in manifest.get("setup", {}).get("hubs", []):
            for key in ["lock", "state"]:
                if hub.get(key) != None:
                    found[hub[key]] = True
        for key in ["lockfiles", "unmanaged_lockfiles"]:
            for lock in manifest.get(key, []):
                found[lock] = True
    return sorted(found)

def cc_langs(manifests):
    """Returns for each manifest name whether the language needs a C or C++ toolchain."""
    return {
        manifest["name"]: manifest.get("setup", {}).get("cc_toolchains", False)
        for manifest in manifests.values()
    }

def cc_bzl(languages):
    """Returns the text of @dx_langs//:cc.bzl, apart from langs.bzl so that only a change of these values changes the files that load it."""
    return "\n".join([
        '"""Whether each language needs a C or C++ toolchain."""\n',
        "visibility({})\n".format(json.encode(["@rules_dx//config"])),
        _rows("CC_LANGS", cc_langs(languages)),
    ])

def _rows(name, rows):
    ordered = json.decode(json.encode(rows))
    return "{} = {{\n{}}}\n".format(name, "".join(["    {}: {},\n".format(repr(key), repr(row)) for key, row in ordered.items()]))

def langs_bzl(languages, families, non_languages):
    """Returns the text of @dx_langs//:langs.bzl."""
    return "\n".join([
        '"""What Starlark reads from every lang.json and core_aspects.json."""\n',
        "visibility({})\n".format(json.encode(_LANGS_VISIBILITY)),
        _rows("LANGS", starlark_langs(languages)),
        _rows("CORE_FAMILIES", families),
        _rows("NON_LANGUAGES", starlark_langs(non_languages)),
        "LOCK_FILES = {}\n".format(json.encode_indent(lock_files(languages), indent = "    ")),
    ])
