"""Plans the @dx_prebuilt repos and renders the hub BUILD file."""

load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core:pins.bzl", "is_sha256")
load("//core:platform_key.bzl", "exe_name")
load(":tools.bzl", "ARCHIVES", "DEV_SOURCE_FALLBACK", "DX_ARGV0_TOOLS", "DX_SUBCOMMANDS", "JAR_TOOLS", "NATIVE_TOOLS", "PREBUILT_TOOLS", "PYTHON_BUNDLE_TOOLS", "TOOLS", "asset_name", "deploy_jar", "release_parts")

visibility(["//cli/..."])

KNOWN_OS = ["android", "freebsd", "ios", "linux", "macos", "openbsd", "windows"]

KNOWN_CPU = ["aarch64", "arm", "i386", "ppc64le", "riscv64", "s390x", "x86_32", "x86_64"]

SOURCE_LABEL = TOOLS["dx"].source

PREBUILT_FLAG = "@rules_dx//config:prebuilt"

FROM_SOURCE = "@rules_dx//config:from_source"

PREBUILT_URL = "https://github.com/devhusdk/rules_dx/releases/download/{version}/{asset}"

SOURCE_TOOLS = {
    "codegen_shard_writer": "@rules_dx//cli/codegen_shard:codegen_shard_writer",
    "collect_native": "@rules_dx//tools/coverage/collect:collect_native",
    "deploy_tool": "@rules_dx//deploy/private:deploy_tool",
    "env_shard_writer": "@rules_dx//core/env/private/tools/env_shard:env_shard_writer",
    "lsp_check": "@rules_dx//core/quality/lsp_check:lsp_check",
    "quality_exec": "@rules_dx//core/quality/exec:quality_exec",
    "quality_markdown": "@rules_dx//core/quality/markdown:quality_markdown",
    "quality_notebook": "@rules_dx//core/quality/notebook:quality_notebook",
    "quality_parse": "@rules_dx//core/quality/parse:quality_parse",
    "quality_plan": "@rules_dx//core/quality/plan:quality_plan",
    "quality_runner": "@rules_dx//core/quality/runner:quality_runner",
    "quality_xml": "@rules_dx//core/quality/tools/xml:quality_xml",
}

_GO_PACKAGE = "@rules_dx//go/private/tools/analysis/dx_go:"

GO_TOOLS = {tool: _GO_PACKAGE + tool for tool in [
    "dx_godoc_json",
    "dx_gofumpt",
    "dx_golint",
    "dx_gotype",
    "dx_modfmt",
]}

def _override_key(tag):
    return "any" if tag.name in JAR_TOOLS else "{}_{}".format(tag.os, tag.cpu)

def plan_root(modules, ext = "dx_prebuilt", tools = ["dx"]):
    """Reads the module tags: returns struct(error, root, overrides)."""
    rules_dx_is_root = False
    overrides = {}
    for mod in modules:
        if mod.name == "rules_dx" and mod.is_root:
            rules_dx_is_root = True
        if not mod.is_root:
            if mod.tags.asset:
                return struct(error = ext + ": only the root module may set asset tags; {} sets them".format(mod.name), root = False, overrides = {})
            continue
        for tag in mod.tags.asset:
            where = ext + ".asset(name = \"{}\", os = \"{}\", cpu = \"{}\")".format(tag.name, tag.os, tag.cpu)
            error = ""
            if tag.name not in tools:
                error = where + ": name is one of the tools {}".format(json.encode(tools))
            elif tag.name in JAR_TOOLS and (tag.os != "any" or tag.cpu != "any"):
                error = where + ": a jar tool takes os = \"any\" and cpu = \"any\""
            elif tag.name not in JAR_TOOLS and (tag.os not in KNOWN_OS or tag.cpu not in KNOWN_CPU):
                error = where + ": os must be one of {} and cpu one of {}".format(KNOWN_OS, KNOWN_CPU)
            elif not is_sha256(tag.sha256):
                error = where + ": sha256 must be 64 lowercase hex digits"
            elif _override_key(tag) in overrides.get(tag.name, {}):
                error = where + ": a second asset for the same os and cpu"
            if error:
                return struct(error = error, root = False, overrides = {})
            overrides.setdefault(tag.name, {})[_override_key(tag)] = struct(cpu = tag.cpu, os = tag.os, sha256 = tag.sha256, url = tag.url)
    if rules_dx_is_root:
        return struct(error = "", root = True, overrides = {})
    return struct(error = "", root = False, overrides = overrides)

def read_prebuilt(prebuilt):
    """Checks decoded prebuilt.json: returns struct(error, pins, releases), the sha256 by tool and platform key and the release by tool."""
    pins = {}
    releases = {}
    for tool, entry in sorted(prebuilt.items()):
        where = "cli/prebuilt/prebuilt.json: " + tool
        archive = ARCHIVES.get(tool)
        fields = ["key", "release", "sha256"] if archive else ["release", "sha256"]
        platforms = archive.platforms if archive else TOOLS[tool].platforms if tool in PREBUILT_TOOLS else []
        error = ""
        if tool not in PREBUILT_TOOLS and not archive:
            error = where + ": not a prebuilt tool or archive of cli/prebuilt/tools.bzl, one of " + json.encode(PREBUILT_TOOLS + sorted(ARCHIVES))
        elif sorted(entry.keys()) != fields or [field for field in fields if not entry[field]]:
            error = where + ": takes " + ("a key, " if archive else "") + "a release name and a non-empty sha256 by platform key"
        elif [key for key in entry["sha256"] if key not in platforms]:
            error = where + ": platform keys are among " + json.encode(platforms)
        elif [sha256 for sha256 in entry["sha256"].values() if not is_sha256(sha256)]:
            error = where + ": each sha256 is 64 lowercase hex digits"
        if error:
            return struct(error = error, pins = {}, releases = {})
        if not archive:
            pins[tool] = entry["sha256"]
            releases[tool] = entry["release"]
    return struct(error = "", pins = pins, releases = releases)

def release_pins(plan, pins):
    """Returns the version release pins plan may use: none when rules_dx is root, and none of a prebuilt tool."""
    if plan.root:
        return {}
    return {tool: entry for tool, entry in pins.items() if tool not in PREBUILT_TOOLS}

def dx_facts(version, assets):
    """Returns {version: {asset: sha256}} of the pinned release binaries of dx, or {} without one: the lock file facts the global dx shim checks its download against."""
    pinned = {a.asset: a.sha256 for a in assets if a.asset and a.sha256}
    return {version: pinned} if pinned else {}

def plan_hub(plan, version, pins, url_template, prebuilt):
    """Returns struct(downloads, jars, bundles, facts, files): the @dx_prebuilt downloads to declare, the lock file facts and the hub files; prebuilt is read_prebuilt of prebuilt.json."""
    pins = release_pins(plan, pins) | prebuilt.pins
    assets = plan_assets("dx", version, pins, url_template, plan.overrides.get("dx", {}))
    go_assets = plan_assets("go", version, pins, url_template, plan.overrides.get("go", {}), exe = "dx-go", repo_prefix = "dx_go_prebuilt_")
    jars = plan_jars(version, pins, url_template, plan.overrides, prebuilt.releases)
    native_tools = plan_native_tools(version, pins, url_template, plan.overrides, prebuilt.releases)
    python_tools = plan_python_tools(version, pins, url_template, plan.overrides)
    build = alias_build(SOURCE_LABEL) if plan.root else consumer_build(assets, go_assets)
    build = with_native_tools(build, native_tools, consumer = not plan.root)
    build = with_python_tools(build, python_tools)
    return struct(
        downloads = [a for a in assets + go_assets + [a for tool in sorted(native_tools) for a in native_tools[tool]] if a.repo],
        jars = [jar for jar in jars if jar.repo],
        bundles = [a for tool in sorted(python_tools) for a in python_tools[tool] if a.repo],
        facts = dx_facts(version, assets),
        files = {
            "BUILD.bazel": with_jars(build, jars),
            "downloads.bzl": downloads_bzl(native_tools),
            "dx/BUILD.bazel": dx_subcommand_build(not plan.root, assets),
        },
    )

def _release(tool, version, url_template, releases):
    if tool in releases:
        return releases[tool], PREBUILT_URL
    return version, url_template

def _supported(assets):
    return ", ".join(["{} {}".format(a.os, a.cpu) for a in assets])

def _planned(os, cpu, exe, repo_prefix, asset, sha256, url, library = ""):
    key = "{}_{}".format(os, cpu)
    if library:
        exe = library
    else:
        exe = exe_name(exe, os == "windows")
    return struct(
        asset = asset,
        cpu = cpu,
        exe = exe,
        executable = not library,
        key = key,
        os = os,
        repo = repo_prefix + key if sha256 else "",
        sha256 = sha256,
        url = url if sha256 else "",
    )

def plan_assets(tool, version, pins, url_template, overrides, exe = "dx", repo_prefix = "dx_prebuilt_", library = ""):
    """Returns one struct per platform of tool, sorted by key: its platform and, when pinned, a verified download."""
    entry = TOOLS[tool]
    tool_pins = pins.get(tool, {})
    planned = {}
    for release_key in entry.platforms:
        os, cpu = release_parts(release_key)
        asset = asset_name(tool, release_key)
        sha256 = tool_pins.get(release_key, "")
        planned["{}_{}".format(os, cpu)] = _planned(os, cpu, exe, repo_prefix, asset, sha256, url_template.format(version = version, asset = asset), library)
    for key, override in overrides.items():
        planned[key] = _planned(override.os, override.cpu, exe, repo_prefix, "", override.sha256, override.url, library)
    for release_key, fallback_key in entry.fallbacks.items():
        os, cpu = release_parts(release_key)
        key = "{}_{}".format(os, cpu)
        own = planned.get(key) or _planned(os, cpu, exe, repo_prefix, "", "", "", library)
        fallback_os, fallback_cpu = release_parts(fallback_key)
        fallback = planned["{}_{}".format(fallback_os, fallback_cpu)]
        if not own.repo and fallback.repo:
            own = struct(
                asset = fallback.asset,
                cpu = own.cpu,
                exe = own.exe,
                executable = own.executable,
                key = key,
                os = own.os,
                repo = fallback.repo,
                sha256 = fallback.sha256,
                url = fallback.url,
            )
        if own.repo or key in planned:
            planned[key] = own
    return [planned[key] for key in sorted(planned.keys())]

def plan_jars(version, pins, url_template, overrides = {}, releases = {}):
    """Returns one struct per jar tool, sorted by tool: its source and, when pinned or overridden, a verified download; releases names the release of each prebuilt tool."""
    planned = []
    for tool in JAR_TOOLS:
        asset = asset_name(tool, "any")
        sha256 = pins.get(tool, {}).get("any", "")
        tag, template = _release(tool, version, url_template, releases)
        url = template.format(version = tag, asset = asset)
        override = overrides.get(tool, {}).get("any")
        if override:
            sha256, url = override.sha256, override.url
        planned.append(struct(
            asset = asset,
            jvm_flags = TOOLS[tool].jvm_flags,
            main_class = TOOLS[tool].main_class,
            repo = "dx_prebuilt_" + tool if sha256 else "",
            sha256 = sha256,
            source = TOOLS[tool].source,
            tool = tool,
            url = url if sha256 else "",
        ))
    return planned

def _source_actual(source):
    return '"{}"'.format(source)

def with_jars(build, jars):
    """Returns the hub BUILD text build plus `<tool>_jvm`, `<tool>` and `<tool>_deploy.jar` per jar tool."""
    loads = []
    lines = []
    for jar in jars:
        if not jar.repo:
            lines += [
                "",
                "alias(",
                '    name = "{}",'.format(jar.tool),
                "    actual = " + _source_actual(jar.source) + ",",
                '    visibility = ["//visibility:public"],',
                ")",
                "",
                "alias(",
                '    name = "{}_deploy.jar",'.format(jar.tool),
                "    actual = " + _source_actual("@rules_dx" + deploy_jar(jar.tool)) + ",",
                '    visibility = ["//visibility:public"],',
                ")",
            ]
            continue
        loads = ['load("@rules_java//java:defs.bzl", "java_binary", "java_import")']
        source = render_select([(FROM_SOURCE, jar.source)], ":{}_jvm".format(jar.tool))
        deploy = render_select([(FROM_SOURCE, "@rules_dx" + deploy_jar(jar.tool))], "@{}//file:{}".format(jar.repo, jar.asset))
        flags = ["    jvm_flags = {},".format(json.encode(jar.jvm_flags))] if jar.jvm_flags else []
        lines += [
            "",
            "java_import(",
            '    name = "{}_jar",'.format(jar.tool),
            '    jars = ["@{}//file:{}"],'.format(jar.repo, jar.asset),
            ")",
            "",
            "java_binary(",
            '    name = "{}_jvm",'.format(jar.tool),
            '    main_class = "{}",'.format(jar.main_class),
        ] + flags + [
            '    runtime_deps = [":{}_jar"],'.format(jar.tool),
            ")",
            "",
            "alias(",
            '    name = "{}",'.format(jar.tool),
            "    actual = " + source + ",",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
            "alias(",
            '    name = "{}_deploy.jar",'.format(jar.tool),
            "    actual = " + deploy + ",",
            '    visibility = ["//visibility:public"],',
            ")",
        ]
    return "\n".join(loads + [build.rstrip("\n")] + lines + [""])

def plan_native_tools(version, pins, url_template, overrides, releases = {}):
    """Returns {tool: plan_assets of tool} for every native tool of the registry; releases names the release of each prebuilt tool."""
    planned = {}
    for tool in NATIVE_TOOLS:
        tag, template = _release(tool, version, url_template, releases)
        planned[tool] = plan_assets(tool, tag, pins, template, overrides.get(tool, {}), exe = tool, repo_prefix = "dx_{}_prebuilt_".format(tool), library = TOOLS[tool].library)
    return planned

_NATIVE_BINARY_LOAD = 'load("@bazel_skylib//rules:native_binary.bzl", "native_binary")'

def with_native_tools(build, native_tools, consumer = False):
    """Returns the hub BUILD text build plus one target per native tool."""
    lines = []
    keys = {}
    binaries = False
    for tool, assets in sorted(native_tools.items()):
        pinned = [a for a in assets if a.repo]
        source = DEV_SOURCE_FALLBACK.get(tool, TOOLS[tool].source) if consumer else TOOLS[tool].source
        library = TOOLS[tool].library
        if not pinned:
            actual = _source_actual(source)
        elif library:
            actual = render_select([(":native_" + a.key, "@{}//file:{}".format(a.repo, a.exe)) for a in pinned], source)
        else:
            actual = render_select([(":native_" + a.key, ":{}_{}".format(tool, a.key)) for a in pinned], source)
        lines += [
            "",
            "alias(",
            '    name = "{}",'.format(tool),
            "    actual = " + actual + ",",
            '    visibility = ["//visibility:public"],',
            ")",
        ]
        for a in pinned:
            keys[a.key] = a
            if library:
                continue
            binaries = True
            lines += [
                "",
                "native_binary(",
                '    name = "{}_{}",'.format(tool, a.key),
                '    src = "@{}//file:{}",'.format(a.repo, a.exe),
                '    out = "{}/{}",'.format(a.key, a.exe),
                ")",
            ]
    if keys:
        lines += ["", _platform_settings("native_", keys)]
    loads = [_NATIVE_BINARY_LOAD] if binaries and _NATIVE_BINARY_LOAD not in build else []
    return "\n".join(loads + [build.rstrip("\n")] + lines + [""])

def downloads_bzl(native_tools):
    """Returns the hub downloads.bzl text: DOWNLOADED maps each native tool with a download to its @platforms keys."""
    lines = [
        '"""The native tools @dx_prebuilt serves as downloads, by @platforms os_cpu key."""',
        "",
    ]
    downloaded = [(tool, sorted([a.key for a in assets if a.repo])) for tool, assets in sorted(native_tools.items())]
    entries = ["    \"{}\": {},".format(tool, keys) for tool, keys in downloaded if keys]
    if entries:
        lines += ["DOWNLOADED = {"] + entries + ["}"]
    else:
        lines.append("DOWNLOADED = {}")
    return "\n".join(lines + [""])

def alias_build(actual):
    """Returns the hub BUILD text that points dx at one label and the tools at their sources."""
    lines = []
    for name, label in [("dx", actual)] + sorted(SOURCE_TOOLS.items()) + sorted(GO_TOOLS.items()):
        lines += [
            "alias(",
            '    name = "{}",'.format(name),
            "    actual = " + _source_actual(label) + ",",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
        ]
    return "\n".join(lines)

def _dx_actual(source, assets):
    pinned = [a for a in assets if a.repo]
    if not pinned:
        return _source_actual(source)
    if len(pinned) == len(assets):
        return render_select([(FROM_SOURCE, source)], "//:dx")
    return render_select([("//:" + a.key, "//:dx" if a.repo else source) for a in assets], source)

def dx_subcommand_build(consumer, assets):
    """Returns the hub dx/BUILD.bazel text: per DX_SUBCOMMANDS and DX_ARGV0_TOOLS name, in a consumer an alias of //:dx where dx is pinned and of the tool's own binary elsewhere, else of the tool's own binary."""
    lines = []
    for name, source in sorted((DX_SUBCOMMANDS | DX_ARGV0_TOOLS).items()):
        lines += [
            "alias(",
            '    name = "{}",'.format(name),
            "    actual = " + (_dx_actual(source, assets) if consumer else _source_actual(source)) + ",",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
        ]
    return "\n".join(lines)

def plan_python_tools(version, pins, url_template, overrides):
    """Returns {tool: plan_assets of tool} for every Python tool, one archive repo per pinned tool and platform."""
    return {
        tool: plan_assets(tool, version, pins, url_template, overrides.get(tool, {}), exe = tool, repo_prefix = "dx_{}_prebuilt_".format(tool))
        for tool in PYTHON_BUNDLE_TOOLS
    }

_BUNDLE_LOAD = 'load("@rules_dx//cli/prebuilt:bundle.bzl", "dx_bundle_tool", "dx_bundle_tree")'

_UNAVAILABLE_LOAD = 'load("@rules_dx//core/quality:unavailable_tool.bzl", "dx_unavailable_tool")'

def python_tool_select(name, assets):
    """Returns the (condition, label) branches of python_tool_<name> and its default, the unavailable stub."""
    branches = [(":python_" + a.key, ":python_tool_{}_{}".format(name, a.key)) for a in assets if a.repo]
    return [(FROM_SOURCE, PYTHON_BUNDLE_TOOLS[name].source)] + branches, ":python_tool_{}_unavailable".format(name)

def with_python_tools(build, python_tools):
    """Returns the hub BUILD text build plus python_tool_<name> for each Python tool, each from its own archive."""
    lines = []
    keys = {}
    for name, assets in sorted(python_tools.items()):
        source = PYTHON_BUNDLE_TOOLS[name].source
        pinned = [a for a in assets if a.repo]
        branches, unavailable = python_tool_select(name, assets)
        actual = render_select(branches, unavailable) if pinned else _source_actual(source)
        lines += [
            "",
            "alias(",
            '    name = "python_tool_{}",'.format(name),
            "    actual = " + actual + ",",
            '    visibility = ["//visibility:public"],',
            ")",
        ]
        if pinned:
            lines += [
                "",
                "dx_unavailable_tool(",
                '    name = "{}",'.format(unavailable[1:]),
                '    tool = "{}",'.format(PYTHON_BUNDLE_TOOLS[name].launcher),
                ")",
            ]
        for a in pinned:
            keys[a.key] = a
            lines += [
                "",
                "dx_bundle_tree(",
                '    name = "python_tools_{}_{}",'.format(name, a.key),
                '    srcs = ["@{}//:files"],'.format(a.repo),
                ")",
                "",
                "dx_bundle_tool(",
                '    name = "python_tool_{}_{}",'.format(name, a.key),
                '    launcher = "bin/{}{}",'.format(PYTHON_BUNDLE_TOOLS[name].launcher, ".cmd" if a.os == "windows" else ""),
                '    tree = ":python_tools_{}_{}",'.format(name, a.key),
                ")",
            ]
    if keys:
        lines += ["", _platform_settings("python_", keys)]
    loads = [_BUNDLE_LOAD, _UNAVAILABLE_LOAD] if keys else []
    return "\n".join(loads + [build.rstrip("\n")] + lines + [""])

def _platform_settings(prefix, assets):
    return render_config_settings({prefix + key: ["@platforms//os:" + a.os, "@platforms//cpu:" + a.cpu] for key, a in sorted(assets.items())}, flag_values = {PREBUILT_FLAG: "true"})

def unsupported_message(assets):
    """Returns the failure text for a platform with no dx asset."""
    return (
        "dx: no prebuilt binary for {os} {cpu}. Prebuilt dx exists for: " + _supported(assets) +
        ". In your root MODULE.bazel, add dx_prebuilt.asset(name, url, sha256, os, cpu) for a dx you built," +
        " or build every tool from source with --@rules_dx//config:prebuilt=false, which requires Rust and C toolchains."
    )

def consumer_build(assets, go_assets = []):
    """Returns the hub BUILD text that selects a prebuilt dx and Go lint tools by os and cpu."""
    if not [a for a in assets + go_assets if a.repo]:
        return alias_build(SOURCE_LABEL)
    dx_pinned = [a for a in assets if a.repo]
    lines = [
        'load("@bazel_skylib//rules:native_binary.bzl", "native_binary")',
        'load("@rules_dx//cli/prebuilt:fail.bzl", "dx_unavailable")',
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
        "alias(",
        '    name = "dx",',
        "    actual = " + (render_select([(FROM_SOURCE, SOURCE_LABEL)] + [(":" + a.key, ":dx_" + a.key if a.repo else SOURCE_LABEL) for a in assets], ":unsupported") if dx_pinned else json.encode(SOURCE_LABEL)) + ",",
        ")",
    ]
    for tool, label in sorted(SOURCE_TOOLS.items()):
        lines += [
            "",
            "alias(",
            '    name = "{}",'.format(tool),
            "    actual = " + (render_select([(FROM_SOURCE, label)] + [(":" + a.key, ":{}_{}".format(tool, a.key) if a.repo else label) for a in assets], ":unsupported") if dx_pinned else json.encode(label)) + ",",
            ")",
        ]
    for tool, label in sorted(GO_TOOLS.items()):
        lines += [
            "",
            "alias(",
            '    name = "{}",'.format(tool),
            "    actual = " + render_select([(":" + a.key, ":{}_{}".format(tool, a.key)) for a in go_assets if a.repo], label) + ",",
            ")",
        ]
    platforms = {a.key: a for a in go_assets}
    platforms.update({a.key: a for a in assets})
    if platforms:
        lines += ["", _platform_settings("", platforms)]
    for a in go_assets:
        if a.repo:
            for tool in sorted(GO_TOOLS.keys()):
                lines += [
                    "",
                    "native_binary(",
                    '    name = "{}_{}",'.format(tool, a.key),
                    '    src = "@{}//file:{}",'.format(a.repo, a.exe),
                    '    out = "{}/{}",'.format(a.key, exe_name(tool, a.os == "windows")),
                    ")",
                ]
    for a in assets:
        if a.repo:
            lines += [
                "",
                "native_binary(",
                '    name = "dx_{}",'.format(a.key),
                '    src = "@{}//file:{}",'.format(a.repo, a.exe),
                '    out = "{}/{}",'.format(a.key, a.exe),
                ")",
            ]
            for tool in sorted(SOURCE_TOOLS.keys()):
                lines += [
                    "",
                    "native_binary(",
                    '    name = "{}_{}",'.format(tool, a.key),
                    '    src = "@{}//file:{}",'.format(a.repo, a.exe),
                    '    out = "{}/{}",'.format(a.key, exe_name(tool, a.os == "windows")),
                    ")",
                ]
    lines += [
        "",
        "dx_unavailable(",
        '    name = "unsupported",',
        "    cpu = " + render_select([("@platforms//cpu:" + c, c) for c in KNOWN_CPU], "unknown cpu") + ",",
        "    message = {},".format(json.encode(unsupported_message(assets))),
        "    os = " + render_select([("@platforms//os:" + o, o) for o in KNOWN_OS], "unknown os") + ",",
        ")",
        "",
    ]
    return "\n".join(lines)
