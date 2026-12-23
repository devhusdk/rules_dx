"""Creates a rule set's native launcher hub: the pinned rules_dx launcher for each host, built from source where none is pinned."""

load("//core:repo.bzl", "hub_repo")
load(":extension.bzl", "declare_downloads")
load(":hub.bzl", "plan_assets", "with_native_tools")
load(":pins.bzl", "DX_VERSION", "PINS", "URL_TEMPLATE")

visibility("public")

def launcher_hub(name, modules, pins):
    """Returns struct(assets, build): the launcher downloads of hub name and its BUILD text."""
    root = any([mod.name == "rules_dx" and mod.is_root for mod in modules])
    assets = plan_assets("launcher", DX_VERSION, {} if root else pins, [URL_TEMPLATE], {}, exe = "launcher", repo_prefix = name + "_")
    build = with_native_tools("", {"launcher": assets}, consumer = not root)
    return struct(assets = assets, build = build)

def native_launcher_repos(name, modules):
    """Declares hub name, whose :launcher is the native launcher, and its pinned downloads name_<os>_<cpu>."""
    hub = launcher_hub(name, modules, PINS)
    declare_downloads(hub.assets)
    hub_repo(name = name, files = {"BUILD.bazel": hub.build})
