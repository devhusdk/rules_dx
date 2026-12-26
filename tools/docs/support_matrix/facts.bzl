"""Writes the support matrix facts JSON from the language list and the quality registry."""

load("@dx_langs//:langs.bzl", "LANGS", "NON_LANGUAGES")
load("//cc/private/toolchain:bindings.bzl", "CC_COMPILERS", "cc_compiler_identity")
load("//cc/private/toolchain:pins.bzl", "CC_COMPILER_VERSIONS")
load("//core/modules:platforms.bzl", "GLIBC_FLOOR", "HOST_GLIBC_FLOOR")
load("//core/quality:adapters.bzl", "NOT_APPLICABLE", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY", "family_tools")
load("//core/quality:support.bzl", "SUPPORT_RECORDS")
load("//qt/private/toolchain:pins.bzl", QT_IDENTITIES = "IDENTITIES")
load("//tools/docs/languages:pages.bzl", "LANGUAGE_TITLES")
load("//tools/testing/conformance:defs.bzl", "ConformanceManifestInfo")
load(":languages.bzl", "API_COMPAT_TOOLS", "BENCH", "COMPILER_PLATFORM_PROBES", "COMPILER_PROBES", "DEAD_CODE", "DEPENDENCIES", "DOC_TOOLS", "FUZZ", "GAPS", "LANGUAGES", "LIMITED_RULES", "NOT_LANGUAGES", "PLATFORMS", "PLATFORM_NOT_APPLICABLE", "ROWS", "SECTIONS", "TARGET_PLATFORMS", "UNSUPPORTED_HOSTS")

visibility("private")

_ROW_KEYS = ["compiler", "families", "name", "section", "title", "workflows"]

def _doc(name):
    if name not in DOC_TOOLS:
        return None
    entry = DOC_TOOLS[name]
    return entry["tool"] if entry else ""

def _doc_shard(name):
    if name not in DOC_TOOLS:
        return None
    entry = DOC_TOOLS[name]
    return entry["shard"] if entry else ""

def _doc_not_applicable(name):
    entry = DOC_TOOLS.get(name)
    return entry["not_applicable"] if entry else {}

def column_problems(rows, quality, columns, gaps):
    """Lists each column that the matrix shows for a row with neither a value nor a reason, and each dead_code tool that no lint or typecheck of the row runs."""
    problems = []
    for row in rows:
        name = row["name"]
        shown = columns if row["section"] == "languages" else ["dead_code"] if row.get("families", [name]) else []
        for column in shown:
            if not columns[column].get(name) and not gaps.get(name, {}).get(column, {}).get("reason"):
                problems.append("{} needs a {} value or gap(reason)".format(name, column))
        for tool, rules in columns["dead_code"].get(name, {}).items():
            on = [
                family
                for family in row.get("families", [name])
                for capability in ["lint", "typecheck"]
                if tool in quality[family][capability]
            ]
            if not on:
                problems.append("{} names {} for dead_code, which does not run for it".format(name, tool))
            if not rules:
                problems.append("{} names no dead_code rule of {}".format(name, tool))
    return problems

def _release(version):
    return [int(part) for part in version.split(".")]

def _host_glibc_exceptions():
    """Returns the glibc that each Qt quality tool needs per platform, where it is newer than the host floor."""
    needs = {}
    for platform, identity in QT_IDENTITIES.items():
        if identity and identity.min_runtime.startswith("glibc-"):
            glibc = identity.min_runtime.removeprefix("glibc-")
            if _release(glibc) > _release(HOST_GLIBC_FLOOR):
                needs[platform] = glibc
    return {tool: needs for tool in ["qmlformat", "qmllint"]} if needs else {}

def _quality():
    return family_tools(REAL_ADAPTERS, REAL_CLASS_TO_FAMILY)

def _identity(row):
    if "compiler" not in row:
        return {}
    identity = cc_compiler_identity(CC_COMPILERS[row["compiler"]], "")
    return {
        "compiler": row["compiler"],
        "coverage": identity.coverage,
        "driver": identity.driver,
        "platform_probes": COMPILER_PLATFORM_PROBES.get(row["compiler"], {}),
        "probe": COMPILER_PROBES.get(row["compiler"], ""),
        "version": CC_COMPILER_VERSIONS.get(row["compiler"], ""),
    }

def tool_not_applicable(records):
    """Merges the unsupported platforms of the records into reasons per family, capability and tool."""
    merged = {}
    for record in records:
        for platform, reason in record.get("unsupported", {}).items():
            key = record["family"] + "/" + record["capability"] + "/" + record["tool"]
            by_tool = merged.setdefault(record["family"], {}).setdefault(record["capability"], {})
            reasons = by_tool.setdefault(record["tool"], {})
            if reasons.setdefault(platform, reason) != reason:
                fail("support matrix: " + key + " gives two reasons for " + platform)
    return merged

def support_matrix_facts_dict():
    """Returns the validated facts as a dict."""
    quality = _quality()
    names = {}
    compiler_rows = {}
    for row in ROWS:
        for key in row:
            if key not in _ROW_KEYS:
                fail("support matrix: row " + row["name"] + " has unknown key " + key)
        if row["name"] in names:
            fail("support matrix: row " + row["name"] + " is listed twice")
        names[row["name"]] = True
        if row["name"] in NOT_LANGUAGES:
            fail("support matrix: " + row["name"] + " is both a row and not a language")
        if row["section"] not in SECTIONS:
            fail("support matrix: row " + row["name"] + " has unknown section " + row["section"])
        for family in row.get("families", [row["name"]]):
            if family not in quality:
                fail("support matrix: row " + row["name"] + " names unknown quality family " + family)
        if row["section"] == "formats":
            if row.get("workflows", []):
                fail("support matrix: format row " + row["name"] + " sets workflows")
        if row["section"] == "compilers":
            for key in ["families", "workflows"]:
                if row.get(key, []):
                    fail("support matrix: compiler row " + row["name"] + " sets " + key)
            if row.get("compiler") not in CC_COMPILERS:
                fail("support matrix: compiler row " + row["name"] + " needs a compiler from CC_COMPILERS")
            compiler_rows.setdefault(row["compiler"], []).append(row["name"])
        elif "compiler" in row:
            fail("support matrix: row " + row["name"] + " sets compiler outside the compilers section")
    for compiler in CC_COMPILERS:
        rows = compiler_rows.get(compiler, [])
        if len(rows) != 1:
            fail("support matrix: compiler " + compiler + " needs exactly one row")
    for compiler in COMPILER_PROBES:
        if compiler not in CC_COMPILERS:
            fail("support matrix: COMPILER_PROBES names unknown compiler " + compiler)
    row_names = {row["name"]: True for row in ROWS}
    for lang in LANGUAGES:
        if lang.name not in row_names:
            fail("support matrix: LANGUAGES names unknown row " + lang.name)
    entries = {lang.name: lang for lang in LANGUAGES}
    for row in ROWS:
        if row["section"] != "languages":
            continue
        entry = entries.get(row["name"])
        for column in ["deps", "doc"]:
            if entry == None or getattr(entry, column) == None:
                fail("support matrix: language row " + row["name"] + " has no " + column + " entry in LANGUAGES")
    problems = column_problems(ROWS, quality, {"bench": BENCH, "dead_code": DEAD_CODE, "fuzz": FUZZ}, GAPS)
    if problems:
        fail("support matrix: " + "; ".join(problems))
    platform_ids = {platform["id"]: True for platform in PLATFORMS}
    tool_na = tool_not_applicable(SUPPORT_RECORDS)
    declared_tables = (PLATFORM_NOT_APPLICABLE | LIMITED_RULES).items()
    for family, by_capability in tool_na.items():
        for capability, by_tool in by_capability.items():
            declared_tables += [(family + "/" + capability + "/" + tool, reasons) for tool, reasons in by_tool.items()]
    declared_tables += [(name + "/doc", entry["not_applicable"]) for name, entry in DOC_TOOLS.items() if entry]
    for name, declared in declared_tables:
        for platform, reason in declared.items():
            if platform not in platform_ids or not reason:
                fail("support matrix: " + name + " needs a known platform and a reason, got " + platform)
    for name in PLATFORM_NOT_APPLICABLE:
        if name not in row_names:
            fail("support matrix: PLATFORM_NOT_APPLICABLE names unknown row " + name)
    for compiler, by_platform in COMPILER_PLATFORM_PROBES.items():
        if compiler not in CC_COMPILERS:
            fail("support matrix: COMPILER_PLATFORM_PROBES names unknown compiler " + compiler)
        for platform in by_platform:
            if platform not in platform_ids:
                fail("support matrix: COMPILER_PLATFORM_PROBES names unknown platform " + platform + " for " + compiler)
            for name in compiler_rows.get(compiler, []):
                if platform in PLATFORM_NOT_APPLICABLE.get(name, {}):
                    fail("support matrix: COMPILER_PLATFORM_PROBES gives " + name + " a probe on " + platform + ", which does not apply")
    support = []
    for record in SUPPORT_RECORDS:
        support.append({
            "capability": record["capability"],
            "family": record["family"],
            "platforms": record["platforms"],
            "tool": record["tool"],
        })
    return {
        "api_compat_tools": API_COMPAT_TOOLS,
        "bench": BENCH,
        "dependencies": DEPENDENCIES,
        "fuzz": FUZZ,
        "glibc_floor": GLIBC_FLOOR,
        "host_glibc_exceptions": _host_glibc_exceptions(),
        "host_glibc_floor": HOST_GLIBC_FLOOR,
        "limited_rules": LIMITED_RULES,
        "not_applicable": NOT_APPLICABLE,
        "not_languages": sorted(NOT_LANGUAGES),
        "platform_not_applicable": PLATFORM_NOT_APPLICABLE,
        "platforms": PLATFORMS,
        "quality": quality,
        "rows": [
            {
                "dead_code": DEAD_CODE.get(row["name"], {}),
                "doc": _doc(row["name"]),
                "doc_not_applicable": _doc_not_applicable(row["name"]),
                "doc_shard": _doc_shard(row["name"]),
                "families": row.get("families", [row["name"]]),
                "gaps": GAPS.get(row["name"], {}),
                "identity": _identity(row),
                "name": row["name"],
                "page": "languages/%s.md" % row["name"] if row["name"] in LANGUAGE_TITLES else None,
                "section": row["section"],
                "title": row["title"],
                "workflows": row.get("workflows", []),
            }
            for row in sorted(ROWS, key = lambda row: row["name"])
        ],
        "sections": SECTIONS,
        "target_platforms": TARGET_PLATFORMS,
        "tool_not_applicable": tool_na,
        "support": sorted(support, key = lambda record: (record["family"], record["capability"], record["tool"])),
        "unsupported_hosts": UNSUPPORTED_HOSTS,
    }

def _support_matrix_facts_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    facts = support_matrix_facts_dict()
    facts["conformance"] = {
        "entries": ctx.attr.manifest[ConformanceManifestInfo].entries,
        "platforms": {name: manifest["platforms"] for name, manifest in (LANGS | NON_LANGUAGES).items()},
    }
    ctx.actions.write(out, json.encode_indent(facts, indent = "  ") + "\n")
    return [DefaultInfo(files = depset([out]))]

support_matrix_facts = rule(
    implementation = _support_matrix_facts_impl,
    attrs = {"manifest": attr.label(mandatory = True, providers = [ConformanceManifestInfo])},
    doc = "Writes the support matrix facts JSON.",
)
