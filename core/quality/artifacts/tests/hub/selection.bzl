"""Selection tests for standalone tool artifact repositories."""

load("//core:cells.bzl", "unsupported")
load("//core:quality_pins_data.bzl", "quality_data")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/quality/artifacts:hub.bzl", "ARTIFACT_PLATFORMS", "EMULATED_TOOLS", "PARTIAL_TOOL_PLATFORMS", "PLATFORM_CONSTRAINTS", "PLATFORM_FALLBACKS", "TOOL_PLATFORMS", "UNAVAILABLE_TARGET", "UNSUPPORTED_TOOLS")
load("//core/quality/artifacts:hub_render.bzl", "artifact_map_errors", "artifact_metadata_errors", "branch_labels", "hub_build", "no_match_error", "ordered_platforms", "platform_repeat_message", "resolved_entries", "unsupported_platforms")
load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "expect_false", "expect_true", "starlark_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")

visibility("private")

_TOOL_ARTIFACTS = [a for t in quality_data()["dx_quality_tools"].values() for a in t.values()]

_CONSTRAINT_LABELS = {
    "cpu_arm64": "@platforms//cpu:arm64",
    "cpu_x86_64": "@platforms//cpu:x86_64",
    "os_linux": "@platforms//os:linux",
    "os_macos": "@platforms//os:macos",
    "os_windows": "@platforms//os:windows",
}

_FIXTURE_TOOL = "taplo"

_FIXTURE_REPOS = {
    "linux_x86_64": "dx_hub_fixture_taplo_linux_x86_64",
    "linux_arm64": "dx_hub_fixture_taplo_linux_arm64",
    "macos_arm64": "dx_hub_fixture_taplo_macos_arm64",
    "windows_x86_64": "dx_hub_fixture_taplo_windows_x86_64",
}

_SPARSE = {
    _FIXTURE_TOOL: {
        "linux_x86_64": _FIXTURE_REPOS["linux_x86_64"],
        "macos_arm64": _FIXTURE_REPOS["macos_arm64"],
        "macos_x86_64": "dx_hub_fixture_taplo_macos_x86_64",
        "windows_x86_64": _FIXTURE_REPOS["windows_x86_64"],
    },
}

_COMPLETE = {_FIXTURE_TOOL: dict(_FIXTURE_REPOS)}

_HOSTS = {_FIXTURE_TOOL: dict(_FIXTURE_REPOS, macos_x86_64 = "dx_hub_fixture_taplo_macos_x86_64")}

_NATIVE = {_FIXTURE_TOOL: dict(_FIXTURE_REPOS, windows_arm64 = _FIXTURE_REPOS["linux_arm64"])}

def _artifact_repo(artifact):
    """Returns the tool repository name one artifact is fetched into."""
    return "dx_%s_%s_%s" % (artifact["tool"], artifact["os"], artifact["cpu"])

def _released_map():
    """Returns the released tool-to-platform repository map."""
    by_tool = {}
    for artifact in _TOOL_ARTIFACTS:
        by_tool.setdefault(artifact["tool"], {})[artifact["os"] + "_" + artifact["cpu"]] = _artifact_repo(artifact)
    return by_tool

def _platform_branches(tool, platforms):
    return {
        ":" + platform: "@dx_%s_%s//:tool" % (tool, platform)
        for platform in platforms
    }

def _unit_checks():
    released = _released_map()
    rendered = hub_build(released, _CONSTRAINT_LABELS)
    sparse_rendered = hub_build(_SPARSE, _CONSTRAINT_LABELS)
    sample = dict(_TOOL_ARTIFACTS[0])
    sample_tool = sample["tool"]
    sample_platform = sample["os"] + "_" + sample["cpu"]
    checks = [
        expect_equal("the platform table is the supported set", TOOL_PLATFORMS, ["linux_x86_64", "linux_arm64", "macos_arm64", "windows_x86_64"]),
        expect_equal("the selectable platforms are the supported set plus intel macos and windows arm64", ARTIFACT_PLATFORMS, TOOL_PLATFORMS + ["macos_x86_64", "windows_arm64"]),
        expect_equal("a sparse map keeps the platforms it declares", ordered_platforms(_SPARSE[_FIXTURE_TOOL]), ["linux_x86_64", "macos_arm64", "windows_x86_64", "macos_x86_64"]),
        expect_equal("a sparse map names the repository of every platform it declares", branch_labels(_SPARSE[_FIXTURE_TOOL]), {
            ":linux_x86_64": "@dx_hub_fixture_taplo_linux_x86_64//:tool",
            ":macos_arm64": "@dx_hub_fixture_taplo_macos_arm64//:tool",
            ":windows_x86_64": "@dx_hub_fixture_taplo_windows_x86_64//:tool",
            ":macos_x86_64": "@dx_hub_fixture_taplo_macos_x86_64//:tool",
        }),
        expect_false("a sparse map selects no repository for the platform it lacks", '":linux_arm64": "@' in sparse_rendered),
        expect_contains("a sparse map selects its unqualified platform", sparse_rendered, '":macos_x86_64": "@dx_hub_fixture_taplo_macos_x86_64//:tool",'),
        expect_false("a complete map selects nothing outside the qualified set", '":macos_x86_64": "@' in hub_build(_COMPLETE, _CONSTRAINT_LABELS)),
        expect_equal("a sparse map diagnostic names the tool and the platforms it has", no_match_error(_SPARSE[_FIXTURE_TOOL], _FIXTURE_TOOL), "rules_dx: no taplo artifact for this execution platform; want one of linux_x86_64, macos_arm64, windows_x86_64, macos_x86_64."),
        expect_equal("the execution fixture resolves every selectable platform", [p for p in ARTIFACT_PLATFORMS if p not in resolved_entries(_HOSTS[_FIXTURE_TOOL])], []),
        expect_equal("a sparse map is a valid repository map", artifact_map_errors(_SPARSE), []),
        expect_equal("a complete map keeps every supported platform", ordered_platforms(_COMPLETE[_FIXTURE_TOOL]), TOOL_PLATFORMS),
        expect_equal("a complete map names the repository of every platform", branch_labels(_COMPLETE[_FIXTURE_TOOL]), {
            ":linux_x86_64": "@dx_hub_fixture_taplo_linux_x86_64//:tool",
            ":linux_arm64": "@dx_hub_fixture_taplo_linux_arm64//:tool",
            ":macos_arm64": "@dx_hub_fixture_taplo_macos_arm64//:tool",
            ":windows_x86_64": "@dx_hub_fixture_taplo_windows_x86_64//:tool",
        }),
        expect_equal("the platform fallbacks are the expected table", PLATFORM_FALLBACKS, {"windows_arm64": "windows_x86_64"}),
        expect_equal("every fallback key is selectable but unqualified", [p for p in PLATFORM_FALLBACKS if p in ARTIFACT_PLATFORMS and p not in TOOL_PLATFORMS], list(PLATFORM_FALLBACKS.keys())),
        expect_equal("every fallback source is qualified", [p for p in PLATFORM_FALLBACKS.values() if p in TOOL_PLATFORMS], list(PLATFORM_FALLBACKS.values())),
        expect_equal("windows_arm64 falls back to the windows_x86_64 repository", resolved_entries(_SPARSE[_FIXTURE_TOOL]).get("windows_arm64"), "dx_hub_fixture_taplo_windows_x86_64"),
        expect_equal("no windows_x86_64 means no windows_arm64 fallback", "windows_arm64" in resolved_entries({"linux_x86_64": "dx_a"}), False),
        expect_equal("a native windows_arm64 artifact keeps its repository", resolved_entries(_NATIVE[_FIXTURE_TOOL])["windows_arm64"], "dx_hub_fixture_taplo_linux_arm64"),
        expect_contains("the sparse hub renders the windows_arm64 fallback branch", sparse_rendered, '":windows_arm64": "@dx_hub_fixture_taplo_windows_x86_64//:tool",'),
        expect_equal("a repeated platform tag names both modules", platform_repeat_message("a 1", "b 2"), "dx_tools.platform may be declared at most once; declared by a 1, then again by b 2"),
        expect_equal("the released artifacts carry valid metadata", artifact_metadata_errors(_TOOL_ARTIFACTS), []),
        expect_equal("the released tool map is valid", artifact_map_errors(released), []),
        expect_equal("one repository cannot serve two platforms", artifact_map_errors({"taplo": {"linux_x86_64": "dx_a", "macos_arm64": "dx_a"}}), ["repository 'dx_a' is selected by both 'taplo/linux_x86_64' and 'taplo/macos_arm64'"]),
        expect_equal("an unsupported platform key is rejected", artifact_map_errors({"taplo": {"solaris_x86_64": "dx_a"}}), ["tool 'taplo' names unsupported platform 'solaris_x86_64'; want one of linux_x86_64, linux_arm64, macos_arm64, windows_x86_64, macos_x86_64, windows_arm64"]),
        expect_equal("a platform without a repository is rejected", artifact_map_errors({"taplo": {"macos_arm64": ""}}), ["tool 'taplo' platform 'macos_arm64' has no repository name"]),
        expect_equal("a tool without a platform map is rejected", artifact_map_errors({"taplo": ["dx_a"]}), ["tool 'taplo' maps platforms to a list, want an object keyed by platform"]),
        expect_equal("a tool without an artifact is rejected", artifact_map_errors({"taplo": {}}), ["tool 'taplo' has no artifact for any platform"]),
        expect_equal("an artifact without metadata is rejected", artifact_metadata_errors([dict(sample, executable_sha256 = "")]), ["artifact '" + sample_tool + "' is missing executable_sha256"]),
        expect_equal("an artifact without an archive format is rejected", artifact_metadata_errors([dict(sample, archive = {})]), ["artifact '" + sample_tool + "' is missing archive.format"]),
        expect_equal("an artifact on an unsupported platform is rejected", artifact_metadata_errors([dict(sample, os = "solaris")]), ["artifact '" + sample_tool + "' names unsupported platform 'solaris_" + sample["cpu"] + "'; want one of linux_x86_64, linux_arm64, macos_arm64, windows_x86_64, macos_x86_64, windows_arm64"]),
        expect_equal("two artifacts for one platform are rejected", artifact_metadata_errors([sample, dict(sample, url = "https://example.invalid/other")]), ["artifact '" + sample_tool + "/" + sample_platform + "' is declared twice: '" + sample["url"] + "' and 'https://example.invalid/other'"]),
    ]
    checks.append(expect_contains("the rendered hub declares the unavailable target for partial tools", rendered, 'name = "%s",' % UNAVAILABLE_TARGET))
    checks.append(expect_false("a hub without partial tools renders no unavailable target", 'name = "%s",' % UNAVAILABLE_TARGET in sparse_rendered))
    for tool in sorted(PARTIAL_TOOL_PLATFORMS.keys()):
        checks.append(expect_true(tool + " is released when allowlisted as partial", tool in released))
        checks.append(expect_true(tool + " really lacks a qualified platform", len([p for p in TOOL_PLATFORMS if p not in PARTIAL_TOOL_PLATFORMS[tool]]) > 0))
        checks.append(expect_equal(tool + " partial platforms equal its released qualified platforms", [p for p in ordered_platforms(released[tool]) if p in TOOL_PLATFORMS], PARTIAL_TOOL_PLATFORMS[tool]))
    for platform in ARTIFACT_PLATFORMS:
        checks.append(expect_contains("the rendered hub declares the " + platform + " config_setting", rendered, '    name = "%s",' % platform))
    checks.append(expect_equal("every rules_dx host is a selectable platform", [p for p in HOST_PLATFORMS if p not in ARTIFACT_PLATFORMS], []))
    checks.append(expect_false("a hub without unsupported tools renders no unsupported target", 'name = "dx_unsupported' in sparse_rendered))
    for platform in sorted(UNSUPPORTED_TOOLS.keys()):
        tools = UNSUPPORTED_TOOLS[platform]
        checks.append(expect_equal("the " + platform + " unsupported inventory is sorted", tools.keys(), sorted(tools.keys())))
        for tool in tools:
            checks.append(expect_true(tool + " names why it is unsupported on " + platform, bool(tools[tool].strip())))
            checks.append(expect_true(tool + " is released, so marking it unsupported on " + platform + " is meaningful", tool in released))
            checks.append(expect_false(tool + " is unsupported on " + platform + " so it resolves no artifact there", tool in released and platform in resolved_entries(released[tool])))
            checks.append(expect_false(tool + " is unsupported on " + platform + " so it is not partial", tool in PARTIAL_TOOL_PLATFORMS))
            tool_hub = hub_build({tool: released.get(tool, {})}, _CONSTRAINT_LABELS)
            checks.append(expect_contains(tool + " routes " + platform + " to its unsupported target", tool_hub, '        ":%s": ":dx_unsupported_%s",' % (platform, tool)))
            checks.append(expect_contains(tool + " has an unsupported target that names the tool", tool_hub, 'filegroup(\n    name = "dx_unsupported_%s",\n    target_compatible_with = %s,\n)' % (tool, repr(unsupported("tool_" + tool)))))
    emulated = EMULATED_TOOLS["windows_arm64"]
    checks.append(expect_equal("the emulated windows_arm64 inventory is sorted", emulated, sorted(emulated)))
    for tool in sorted(released.keys()):
        if "windows_x86_64" in released[tool]:
            native = "windows_arm64" in released[tool]
            checks.append(expect_true(tool + " is natively pinned or listed as emulated on windows_arm64, not both", native != (tool in emulated)))
    for tool in emulated:
        checks.append(expect_true(tool + " is emulated on windows_arm64 so it has a windows_x86_64 pin", tool in released and "windows_x86_64" in released[tool]))
        checks.append(expect_false(tool + " is emulated on windows_arm64 so it has no native pin", tool in released and "windows_arm64" in released[tool]))
    for tool in sorted(released.keys()):
        platforms = ordered_platforms(released[tool])
        checks.append(expect_equal(tool + " keeps one branch per supported platform", [platform for platform in platforms if platform in TOOL_PLATFORMS], PARTIAL_TOOL_PLATFORMS.get(tool, TOOL_PLATFORMS)))
        if tool not in PARTIAL_TOOL_PLATFORMS:
            checks.append(expect_equal(tool + " resolves on every selectable platform it is not marked unsupported on", [p for p in ARTIFACT_PLATFORMS if p not in resolved_entries(released[tool]) and p not in unsupported_platforms(tool)], []))
        checks.append(expect_equal(tool + " keeps the repository of every platform", branch_labels(released[tool]), _platform_branches(tool, platforms)))
        if tool in PARTIAL_TOOL_PLATFORMS:
            checks.append(expect_contains(tool + " renders the unavailable default branch", rendered, '"//conditions:default": ":%s",' % UNAVAILABLE_TARGET))
        else:
            checks.append(expect_contains(tool + " keeps its no_match_error", rendered, "}, no_match_error = "))
        arm64_repo = "dx_%s_windows_arm64" % tool if "windows_arm64" in released[tool] else "dx_%s_windows_x86_64" % tool
        if "windows_x86_64" in released[tool] or "windows_arm64" in released[tool]:
            checks.append(expect_contains(tool + " resolves windows_arm64", rendered, '":windows_arm64": "@%s//:tool",' % arm64_repo))
        if "linux_x86_64" in released[tool]:
            checks.append(expect_contains(tool + " renders its linux_x86_64 branch", rendered, '":linux_x86_64": "@dx_%s_linux_x86_64//:tool",' % tool))
    return checks

def _platform_transition_impl(_settings, attr):
    """Selects the fixture platform named by another attribute."""
    return {"//command_line_option:platforms": str(attr.platform_target)}

_platform_transition = transition(
    implementation = _platform_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _dep_files(dep):
    """Returns the files behind one transitioned label attribute."""
    targets = dep if type(dep) == "list" else [dep]
    files = []
    for target in targets:
        files.extend(target[DefaultInfo].files.to_list())
    return files

def _hub_branch_probe_impl(ctx):
    """Fails unless the configured platform selects the expected tool repository."""
    got = sorted([f.short_path for f in _dep_files(ctx.attr.branch)])
    want = sorted([f.short_path for f in _dep_files(ctx.attr.expected)])
    if got != want:
        fail("hub selection: " + ctx.attr.platform + " selected " + str(got) + ", want " + str(want))
    return [DxSubjectInfo(fields = {
        "branch": ",".join(got),
        "platform": ctx.attr.platform,
    })]

hub_branch_probe = rule(
    implementation = _hub_branch_probe_impl,
    doc = "Fails unless the platform selects the expected tool repository.",
    attrs = {
        "branch": attr.label(
            doc = "Target built under the platform transition and compared to expected.",
            cfg = _platform_transition,
            mandatory = True,
        ),
        "expected": attr.label(
            doc = "Tool repository target whose files the branch must select.",
            mandatory = True,
        ),
        "platform": attr.string(
            doc = "Platform name reported in the probe result and failure message.",
            mandatory = True,
        ),
        "platform_target": attr.label(
            doc = "Platform the transition on branch selects.",
            mandatory = True,
        ),
    },
)

def _selection_fixture(fixture, tool_map):
    native.alias(
        name = fixture + "_" + _FIXTURE_TOOL,
        actual = select(
            branch_labels(resolved_entries(tool_map[_FIXTURE_TOOL])),
            no_match_error = no_match_error(resolved_entries(tool_map[_FIXTURE_TOOL]), _FIXTURE_TOOL),
        ),
        tags = ["manual"],
        visibility = ["//visibility:public"],
    )

def _hub_exec_middle_impl(ctx):
    """Exposes the execution-resolved tool files behind a target transition."""
    files = _dep_files(ctx.attr.tool)
    return [
        DefaultInfo(files = depset(files)),
        DxSubjectInfo(fields = {
            "exec": ",".join(sorted([f.short_path for f in files])),
            "role": "execution",
        }),
    ]

hub_exec_middle = rule(
    doc = "Resolves one tool in the execution configuration behind a target transition.",
    implementation = _hub_exec_middle_impl,
    attrs = {
        "tool": attr.label(
            cfg = "exec",
            doc = "Tool alias resolved for the execution platform.",
            mandatory = True,
        ),
    },
)

def _hub_exec_probe_impl(ctx):
    """Fails unless the execution tool ignores the Windows target transition."""
    target = sorted([f.short_path for f in _dep_files(ctx.attr.target)])
    expected = sorted([f.short_path for f in _dep_files(ctx.attr.expected)])
    if target != expected:
        fail("hub execution selection: " + ctx.attr.platform + " target selected " + str(target) + ", want " + str(expected))
    middle = sorted([f.short_path for f in _dep_files(ctx.attr.middle)])
    control = sorted([f.short_path for f in _dep_files(ctx.attr.control)])
    if middle != control:
        fail("hub execution selection: execution tool followed the " + ctx.attr.platform + " target (" + str(middle) + "), want execution selection " + str(control))
    return [DxSubjectInfo(fields = {
        "exec": ",".join(middle),
        "platform": ctx.attr.platform,
        "target": ",".join(target),
    })]

hub_exec_probe = rule(
    doc = "Checks execution tool selection stays off the user target platform.",
    implementation = _hub_exec_probe_impl,
    attrs = {
        "control": attr.label(
            cfg = "exec",
            doc = "Tool alias resolved for the execution platform without a transition.",
            mandatory = True,
        ),
        "expected": attr.label(
            doc = "Tool repository files the transitioned target must select.",
            mandatory = True,
        ),
        "middle": attr.label(
            cfg = _platform_transition,
            doc = "Middle rule resolving the tool for the execution platform.",
            mandatory = True,
        ),
        "platform": attr.string(
            doc = "Transitioned target platform key under test.",
            mandatory = True,
        ),
        "platform_target": attr.label(
            doc = "Platform the target transition selects.",
            mandatory = True,
        ),
        "target": attr.label(
            cfg = _platform_transition,
            doc = "Tool alias resolved for the transitioned target platform.",
            mandatory = True,
        ),
    },
)

def _platform_label(platform):
    """Returns the shared platform label with the same constraints as the artifact platform."""
    return "//tools/platforms:" + platform + ("_no_msvc" if platform.startswith("windows_") else "")

def hub_selection_tests(name):
    """Declares the standalone tool artifact selection tests."""
    for platform in ARTIFACT_PLATFORMS:
        constraint_values = [_CONSTRAINT_LABELS[attr] for attr in PLATFORM_CONSTRAINTS[platform]]
        native.config_setting(
            name = platform,
            constraint_values = constraint_values,
            visibility = ["//visibility:public"],
        )
    subjects = []
    for fixture, tool_map in [("sparse", _SPARSE), ("complete", _COMPLETE), ("native", _NATIVE)]:
        _selection_fixture(fixture, tool_map)
        resolved = resolved_entries(tool_map[_FIXTURE_TOOL])
        for platform in ordered_platforms(resolved):
            probe = fixture + "_" + _FIXTURE_TOOL + "_" + platform
            hub_branch_probe(
                name = probe,
                branch = ":" + fixture + "_" + _FIXTURE_TOOL,
                expected = "@" + resolved[platform] + "//:tool",
                platform = platform,
                platform_target = _platform_label(platform),
            )
            subjects.append(":" + probe)
    _selection_fixture("host", _HOSTS)
    hub_exec_middle(
        name = "exec_middle",
        tool = ":host_" + _FIXTURE_TOOL,
    )
    hub_exec_probe(
        name = "complete_" + _FIXTURE_TOOL + "_exec_windows",
        control = ":host_" + _FIXTURE_TOOL,
        expected = "@" + _HOSTS[_FIXTURE_TOOL]["windows_x86_64"] + "//:tool",
        middle = ":exec_middle",
        platform = "windows_x86_64",
        platform_target = _platform_label("windows_x86_64"),
        target = ":host_" + _FIXTURE_TOOL,
    )
    subjects.append(":complete_" + _FIXTURE_TOOL + "_exec_windows")
    starlark_test(
        name = name + "_analysis",
        mode = "analysis",
        subjects = subjects,
    )
    starlark_test(
        name = name + "_unit",
        mode = "unit",
        checks = _unit_checks(),
    )
