"""Tests for the @dx_gazelle language list, source decision and hub BUILD text."""

load("//core/private/testing:build_text.bzl", "build_strings", "build_targets", "parse_build")
load("//core/private/testing:defs.bzl", "expect_contains", "expect_equal", "expect_false", "expect_true", "starlark_test")
load(":gazelle_hub.bzl", "DISPATCH", "builds_from_source", "hub_languages", "prebuilt_build", "render_hub_build")
load(":hub.bzl", "plan_assets", "plan_root", "release_pins")
load(":pins.bzl", "URL_TEMPLATE")
load(":tools.bzl", "TOOLS")

visibility("private")

_HASH = "0123456789abcdef" * 4

def _names(labels):
    return [label.name for label in labels]

def _mod(name, is_root, languages = [], assets = [], from_source = False):
    return struct(name = name, is_root = is_root, tags = struct(
        asset = assets,
        from_source = [struct()] if from_source else [],
        language = [struct(library = label) for label in languages],
    ))

def _plan(pins, overrides = {}):
    return plan_assets(
        "gazelle",
        "1.2.3",
        {"gazelle": pins},
        URL_TEMPLATE,
        overrides,
        exe = "gazelle",
        repo_prefix = "dx_gazelle_",
    )

def _source(mods):
    return builds_from_source(plan_root(mods, "dx_gazelle"), mods)

def _checks():
    python = Label("//gazelle/python")
    astro = Label("//gazelle/astro")
    some = {key: _HASH for key in TOOLS["gazelle"].platforms if key.startswith("linux_x86_64")}
    all_pinned = _plan({key: _HASH for key in TOOLS["gazelle"].platforms})
    full = prebuilt_build(all_pinned, [python])
    partial = prebuilt_build(_plan(some), [python])
    full_targets = build_targets(full)
    partial_targets = build_targets(partial)
    windows = [a for a in all_pinned if a.os == "windows" and a.cpu == "x86_64"][0]
    badsha = plan_root([_mod("app", True, assets = [struct(cpu = "x86_64", name = "gazelle", os = "linux", sha256 = "abc", url = "file:///g")])], "dx_gazelle", ["gazelle"])
    return [
        expect_equal("a python-only input renders python and dispatch", _names(hub_languages([python])), ["python", "dispatch"]),
        expect_equal("duplicates collapse", _names(hub_languages([python, python, astro, python])), ["astro", "python", "dispatch"]),
        expect_equal("order is by name", _names(hub_languages([python, astro])), ["astro", "python", "dispatch"]),
        expect_equal("dispatch stays last when listed", _names(hub_languages([DISPATCH, astro])), ["astro", "dispatch"]),
        expect_equal("the build is one gazelle binary of each language", {name: (call.kind, call.kwargs["languages"]) for name, call in build_targets(render_hub_build([python])).items()}, {"gazelle": ("gazelle_binary", [str(python), str(DISPATCH)])}),
        expect_equal("gazelle ships on every dx platform", TOOLS["gazelle"].platforms, TOOLS["dx"].platforms),
        expect_true("rules_dx as root builds from source", _source([_mod("rules_dx", True, [python])])),
        expect_equal("from_source drops the release pins", release_pins(plan_root([_mod("app", True, from_source = True)], "dx_gazelle", ["gazelle"]), {"gazelle": {"linux_x86_64": _HASH}}), {}),
        expect_equal("from_source keeps a root gazelle asset", plan_root([_mod("app", True, assets = [struct(cpu = "x86_64", name = "gazelle", os = "linux", sha256 = _HASH, url = "file:///g")], from_source = True)], "dx_gazelle", ["gazelle"]).overrides["gazelle"].keys(), ["linux_x86_64"]),
        expect_equal("rules_dx as root drops the release pins", release_pins(plan_root([_mod("rules_dx", True, [python])], "dx_gazelle", ["gazelle"]), {"gazelle": {"linux_x86_64": _HASH}}), {}),
        expect_false("a consumer of rules_dx languages uses the release", _source([_mod("app", True), _mod("rules_dx", False, [python])])),
        expect_true("a consumer language forces source", _source([_mod("app", True, [Label("//gazelle/zig")]), _mod("rules_dx", False, [python])])),
        expect_true("a language from a middle module forces source", _source([_mod("app", True), _mod("middle", False, [astro]), _mod("rules_dx", False, [python])])),
        expect_contains("a non-root module cannot set tags", plan_root([_mod("app", True), _mod("middle", False, from_source = True)], "dx_gazelle").error, "dx_gazelle: only the root module"),
        expect_contains("a bad sha names the gazelle asset", badsha.error, 'dx_gazelle.asset(name = "gazelle", os = "linux", cpu = "x86_64")'),
        expect_equal("repo names drop the asset prefix", windows.repo, "dx_gazelle_windows_x86_64"),
        expect_equal("windows runs gazelle.exe", windows.exe, "gazelle.exe"),
        expect_equal("a pinned asset downloads its release", windows.url, "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/dx-gazelle-windows-x86_64"),
        expect_equal("the hub selects a platform", full_targets["gazelle"].kwargs["actual"].args[0][":linux_x86_64"], ":gazelle_linux_x86_64"),
        expect_equal("the hub runs the download", full_targets["gazelle_linux_x86_64"].kwargs["src"], "@dx_gazelle_linux_x86_64//file:gazelle"),
        expect_equal("windows keeps .exe", full_targets["gazelle_windows_x86_64"].kwargs["out"], "windows_x86_64/gazelle.exe"),
        expect_equal("other platforms fail", full_targets["gazelle"].kwargs["actual"].args[0]["//conditions:default"], ":unsupported"),
        expect_equal("the unsupported target is dx_unavailable", full_targets["unsupported"].kind, "dx_unavailable"),
        expect_contains("the failure names the remedies", full_targets["unsupported"].kwargs["message"], "dx_gazelle.asset(name, url, sha256, os, cpu)"),
        expect_contains("the failure names from_source", full_targets["unsupported"].kwargs["message"], "dx_gazelle.from_source(), which requires a Go toolchain"),
        expect_true("the alias keeps its visibility", "@rules_dx//gazelle:__subpackages__" in full_targets["gazelle"].kwargs["visibility"]),
        expect_equal("a fully pinned hub names no @gazelle or rules_go", [value for value in build_strings(full) if "@gazelle//" in value or "rules_go" in value], []),
        expect_equal("a fully pinned hub builds no source gazelle", [name for name, call in full_targets.items() if call.kind == "gazelle_binary"], []),
        expect_equal("an unpinned platform builds from source", partial_targets["gazelle"].kwargs["actual"].args[0][":linux_aarch64"], ":gazelle_source"),
        expect_equal("the source gazelle lists the languages", (partial_targets["gazelle_source"].kind, partial_targets["gazelle_source"].kwargs["languages"]), ("gazelle_binary", [str(python), str(DISPATCH)])),
        expect_true("a partial hub loads gazelle_binary", ["@gazelle//:def.bzl", "gazelle_binary"] in [call.args for call in parse_build(partial).calls if call.kind == "load"]),
    ]

def dx_gazelle_hub_tests(name):
    """Declares the @dx_gazelle hub test."""
    starlark_test(
        name = name,
        mode = "load",
        checks = _checks(),
    )
