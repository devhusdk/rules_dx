"""Plans the @dx_prebuilt repos and renders the hub BUILD file."""

load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core:module_tags.bzl", "unique_tags")
load("//core:pins.bzl", "is_sha256")
load("//core:platform_key.bzl", "exe_name")
load(":tools.bzl", "ARCHIVES", "DEV_SOURCE_FALLBACK", "DX_ARCHIVE", "DX_ARGV0_TOOLS", "DX_SUBCOMMANDS", "JAR_TOOLS", "NATIVE_TOOLS", "PREBUILT_TOOLS", "PYTHON_BUNDLE_TOOLS", "TOOLS", "asset_name", "deploy_jar", "dx_archive_name", "release_parts")

visibility(["//android/private/sdk", "//cli/...", "//d/private/...", "//fortran/private/...", "//ruby/private/..."])

KNOWN_OS = ["android", "freebsd", "ios", "linux", "macos", "openbsd", "windows"]

KNOWN_CPU = ["aarch64", "arm", "i386", "ppc64le", "riscv64", "s390x", "x86_32", "x86_64"]

SOURCE_LABEL = TOOLS["dx"].source

PREBUILT_FLAG = "@rules_dx//config:prebuilt"

FROM_SOURCE = "@rules_dx//config:from_source"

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
    """Reads the asset tags of the root module: returns struct(error, root, overrides); fails when two are for one tool, os and cpu."""
    overrides = {}
    for tag in unique_tags(modules, ext, "asset", lambda tag: "{} on {} {}".format(tag.name, tag.os, tag.cpu)):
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
        if error:
            return struct(error = error, root = False, overrides = {})
        overrides.setdefault(tag.name, {})[_override_key(tag)] = struct(cpu = tag.cpu, os = tag.os, sha256 = tag.sha256, urls = [tag.url])
    if any([mod.name == "rules_dx" and mod.is_root for mod in modules]):
        return struct(error = "", root = True, overrides = {})
    return struct(error = "", root = False, overrides = overrides)

def _is_release_url(url):
    if type(url) != "string" or not url.startswith("https://") or "{release}" not in url or "{asset}" not in url:
        return False
    rest = url.replace("{release}", "").replace("{asset}", "")
    return "{" not in rest and "}" not in rest

def read_prebuilt(prebuilt):
    """Checks decoded prebuilt.json: returns struct(error, entries, pins, unpublished, urls), the checked entries, the sha256 by tool and platform key, the issue by tool and platform key of each file not published yet and the {asset} URL templates of each tool's release."""
    if type(prebuilt) != "dict" or sorted([key for key in prebuilt if key != "unpublished"]) != ["tools", "urls"] or type(prebuilt["tools"]) != "dict":
        return _prebuilt_error("cli/prebuilt/prebuilt.json: takes tools, an entry by tool, urls and an optional unpublished")
    templates = prebuilt["urls"]
    if type(templates) != "list" or not templates or [url for url in templates if not _is_release_url(url)]:
        return _prebuilt_error("cli/prebuilt/prebuilt.json: urls is a non-empty list of https URLs with {release} and {asset}")
    pins = {}
    urls = {}
    for tool, entry in sorted(prebuilt["tools"].items()):
        where = "cli/prebuilt/prebuilt.json: " + tool
        archive = ARCHIVES.get(tool)
        fields = ["inputs_sha256", "release", "sha256"] if archive and archive.keyed else ["release", "sha256"]
        platforms = _prebuilt_platforms(tool)
        fingerprint = entry.get("fingerprint", {})
        error = ""
        if tool not in PREBUILT_TOOLS and not archive:
            error = where + ": not a prebuilt tool or archive of cli/prebuilt/tools.bzl, one of " + json.encode(PREBUILT_TOOLS + sorted(ARCHIVES))
        elif sorted([field for field in entry if field != "fingerprint"]) != fields or [field for field in fields if not entry[field]]:
            error = where + ": takes " + ("an inputs_sha256, " if archive and archive.keyed else "") + "a release name and a non-empty sha256 by platform key"
        elif [key for key in entry["sha256"].keys() + fingerprint.keys() if key not in platforms]:
            error = where + ": platform keys are among " + json.encode(platforms)
        elif [sha256 for sha256 in entry["sha256"].values() + fingerprint.values() if not is_sha256(sha256)]:
            error = where + ": each sha256 is 64 lowercase hex digits"
        if error:
            return _prebuilt_error(error)
        if not archive:
            pins[tool] = entry["sha256"]
            urls[tool] = [url.replace("{release}", entry["release"]) for url in templates]
    unpublished = prebuilt.get("unpublished", {})
    error = _unpublished_error(unpublished, prebuilt["tools"])
    if error:
        return _prebuilt_error(error)
    return struct(error = "", entries = prebuilt["tools"], pins = pins, unpublished = unpublished, urls = urls)

def _prebuilt_error(error):
    return struct(error = error, entries = {}, pins = {}, unpublished = {}, urls = {})

def _prebuilt_platforms(tool):
    if tool in ARCHIVES:
        return ARCHIVES[tool].platforms
    return TOOLS[tool].platforms if tool in PREBUILT_TOOLS else []

def _unpublished_error(unpublished, entries):
    where = "cli/prebuilt/prebuilt.json: unpublished"
    if type(unpublished) != "dict" or [by_platform for by_platform in unpublished.values() if type(by_platform) != "dict" or not by_platform]:
        return where + " takes an issue number by tool and platform key"
    for tool, by_platform in sorted(unpublished.items()):
        platforms = _prebuilt_platforms(tool)
        for platform, issue in sorted(by_platform.items()):
            if platform not in platforms:
                return "{} {} {}: not a platform of a prebuilt tool or archive".format(where, tool, platform)
            if type(issue) != "int" or issue <= 0:
                return "{} {} {}: names the number of an open issue".format(where, tool, platform)
            if platform in entries.get(tool, {}).get("sha256", {}):
                return "{} {} {}: has a sha256 in tools, so it is published".format(where, tool, platform)
    return ""

def asset_pin(prebuilt, name, platform):
    """Returns struct(sha256, urls) of the release asset that decoded, checked prebuilt.json pins for an archive or tool on platform, or None without a pin."""
    entry = prebuilt["tools"].get(name, {})
    if platform not in entry.get("sha256", {}):
        return None
    asset = ARCHIVES[name].asset.format(platform = platform) if name in ARCHIVES else asset_name(name, platform)
    return struct(sha256 = entry["sha256"][platform], urls = [url.format(asset = asset, release = entry["release"]) for url in prebuilt["urls"]])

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
    assets = plan_assets("dx", version, pins, [url_template], plan.overrides.get("dx", {}), archives = pins.get(DX_ARCHIVE, {}))
    go_assets = plan_assets("go", version, pins, [url_template], plan.overrides.get("go", {}), exe = "dx-go", repo_prefix = "dx_go_prebuilt_")
    jars = plan_jars(version, pins, url_template, plan.overrides, prebuilt.urls)
    native_tools = plan_native_tools(version, pins, url_template, plan.overrides, prebuilt.urls)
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
            "jvm/BUILD.bazel": jvm_build(jars),
            "prebuilt.bzl": prebuilt_bzl(prebuilt.entries, prebuilt.unpublished),
        },
    )

def _supported(assets):
    return ", ".join(["{} {}".format(a.os, a.cpu) for a in assets])

def _planned(os, cpu, exe, repo_prefix, asset, sha256, urls, library = "", archive = ""):
    key = "{}_{}".format(os, cpu)
    if library:
        exe = library
    else:
        exe = exe_name(exe, os == "windows")
    return struct(
        archive = archive,
        asset = asset,
        cpu = cpu,
        exe = exe,
        executable = not library,
        key = key,
        os = os,
        repo = repo_prefix + key if sha256 else "",
        sha256 = sha256,
        urls = urls if sha256 else [],
    )

def _urls(templates, version, asset):
    return [template.format(version = version, asset = asset) for template in templates]

def plan_assets(tool, version, pins, url_templates, overrides, exe = "dx", repo_prefix = "dx_prebuilt_", library = "", archives = None):
    """Returns one struct per platform of tool, sorted by key: its platform and, when pinned, a verified download; archives holds the sha256 by platform key of the archive a pinned tool downloads in."""
    entry = TOOLS[tool]
    tool_pins = pins.get(tool, {})
    planned = {}
    for release_key in entry.platforms:
        os, cpu = release_parts(release_key)
        asset = asset_name(tool, release_key)
        sha256 = tool_pins.get(release_key, "")
        archive = archives[release_key] if sha256 and archives != None else ""
        download = dx_archive_name(release_key) if archive else asset
        planned["{}_{}".format(os, cpu)] = _planned(os, cpu, exe, repo_prefix, asset, sha256, _urls(url_templates, version, download), library, archive)
    for key, override in overrides.items():
        planned[key] = _planned(override.os, override.cpu, exe, repo_prefix, "", override.sha256, override.urls, library)
    for release_key, fallback_key in entry.fallbacks.items():
        os, cpu = release_parts(release_key)
        key = "{}_{}".format(os, cpu)
        own = planned.get(key) or _planned(os, cpu, exe, repo_prefix, "", "", [], library)
        fallback_os, fallback_cpu = release_parts(fallback_key)
        fallback = planned["{}_{}".format(fallback_os, fallback_cpu)]
        if not own.repo and fallback.repo:
            own = struct(
                archive = fallback.archive,
                asset = fallback.asset,
                cpu = own.cpu,
                exe = own.exe,
                executable = own.executable,
                key = key,
                os = own.os,
                repo = fallback.repo,
                sha256 = fallback.sha256,
                urls = fallback.urls,
            )
        if own.repo or key in planned:
            planned[key] = own
    return [planned[key] for key in sorted(planned.keys())]

def plan_jars(version, pins, url_template, overrides = {}, prebuilt_urls = {}):
    """Returns one struct per jar tool, sorted by tool: its source and, when pinned or overridden, a verified download; prebuilt_urls holds the URL templates of each prebuilt tool."""
    planned = []
    for tool in JAR_TOOLS:
        asset = asset_name(tool, "any")
        sha256 = pins.get(tool, {}).get("any", "")
        urls = _urls(prebuilt_urls.get(tool, [url_template]), version, asset)
        override = overrides.get(tool, {}).get("any")
        if override:
            sha256, urls = override.sha256, override.urls
        planned.append(struct(
            asset = asset,
            jvm_flags = TOOLS[tool].jvm_flags,
            main_class = TOOLS[tool].main_class,
            repo = "dx_prebuilt_" + tool if sha256 else "",
            sha256 = sha256,
            source = TOOLS[tool].source,
            tool = tool,
            urls = urls if sha256 else [],
        ))
    return planned

def _source_actual(source):
    return '"{}"'.format(source)

def with_jars(build, jars):
    """Returns the hub BUILD text build plus `<tool>` and `<tool>_deploy.jar` per jar tool."""
    lines = []
    for jar in jars:
        if not jar.repo:
            if jar.main_class:
                lines += [
                    "",
                    "alias(",
                    '    name = "{}",'.format(jar.tool),
                    "    actual = " + _source_actual(jar.source) + ",",
                    '    visibility = ["//visibility:public"],',
                    ")",
                ]
            lines += [
                "",
                "alias(",
                '    name = "{}_deploy.jar",'.format(jar.tool),
                "    actual = " + _source_actual("@rules_dx" + deploy_jar(jar.tool)) + ",",
                '    visibility = ["//visibility:public"],',
                ")",
            ]
            continue
        source = render_select([(FROM_SOURCE, jar.source)], "//jvm:" + jar.tool)
        deploy = render_select([(FROM_SOURCE, "@rules_dx" + deploy_jar(jar.tool))], "@{}//file:{}".format(jar.repo, jar.asset))
        if jar.main_class:
            lines += [
                "",
                "alias(",
                '    name = "{}",'.format(jar.tool),
                "    actual = " + source + ",",
                '    visibility = ["//visibility:public"],',
                ")",
            ]
        lines += [
            "",
            "alias(",
            '    name = "{}_deploy.jar",'.format(jar.tool),
            "    actual = " + deploy + ",",
            '    visibility = ["//visibility:public"],',
            ")",
        ]
    return "\n".join([build.rstrip("\n")] + lines + [""])

def jvm_build(jars):
    """Returns the hub jvm/BUILD.bazel text: a java_binary per pinned jar tool, apart from the root package so that only a build that runs one loads @rules_java."""
    lines = []
    for jar in jars:
        if not jar.repo or not jar.main_class:
            continue
        flags = ["    jvm_flags = {},".format(json.encode(jar.jvm_flags))] if jar.jvm_flags else []
        lines += [
            "",
            "java_import(",
            '    name = "{}_jar",'.format(jar.tool),
            '    jars = ["@{}//file:{}"],'.format(jar.repo, jar.asset),
            ")",
            "",
            "java_binary(",
            '    name = "{}",'.format(jar.tool),
            '    main_class = "{}",'.format(jar.main_class),
        ] + flags + [
            '    runtime_deps = [":{}_jar"],'.format(jar.tool),
            '    visibility = ["//:__pkg__"],',
            ")",
        ]
    loads = ['load("@rules_java//java:defs.bzl", "java_binary", "java_import")'] if lines else []
    return "\n".join(loads + lines + [""])

def plan_native_tools(version, pins, url_template, overrides, prebuilt_urls = {}):
    """Returns {tool: plan_assets of tool} for every native tool of the registry; prebuilt_urls holds the URL templates of each prebuilt tool."""
    return {
        tool: plan_assets(tool, version, pins, prebuilt_urls.get(tool, [url_template]), overrides.get(tool, {}), exe = tool, repo_prefix = "dx_{}_prebuilt_".format(tool), library = TOOLS[tool].library)
        for tool in NATIVE_TOOLS
    }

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

def prebuilt_bzl(entries, unpublished):
    """Returns the hub prebuilt.bzl text: PREBUILT is entries and UNPUBLISHED is unpublished, both of the decoded cli/prebuilt/prebuilt.json, which a .bzl file cannot read itself."""
    return '"""The pins of cli/prebuilt/prebuilt.json."""\n\nPREBUILT = {}\n\nUNPUBLISHED = {}\n'.format(json.encode_indent(entries, indent = "    "), json.encode_indent(unpublished, indent = "    "))

def alias_build(actual):
    """Returns the hub BUILD text that points dx at one label and the tools at their sources."""
    lines = []
    for name, label in [("dx", actual)] + sorted(GO_TOOLS.items()):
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
        tool: plan_assets(tool, version, pins, [url_template], overrides.get(tool, {}), exe = tool, repo_prefix = "dx_{}_prebuilt_".format(tool))
        for tool in PYTHON_BUNDLE_TOOLS
    }

_BUNDLE_LOAD = 'load("@rules_dx//cli/prebuilt:bundle.bzl", "dx_bundle_tool")'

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
                "dx_bundle_tool(",
                '    name = "python_tool_{}_{}",'.format(name, a.key),
                '    srcs = ["@{}//:files"],'.format(a.repo),
                '    main = "site-packages/{}_main.py",'.format(PYTHON_BUNDLE_TOOLS[name].launcher),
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

def _download_label(asset):
    return "@{}//{}:{}".format(asset.repo, "" if asset.archive else "file", asset.exe)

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
                '    src = "{}",'.format(_download_label(a)),
                '    out = "{}/{}",'.format(a.key, a.exe),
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
