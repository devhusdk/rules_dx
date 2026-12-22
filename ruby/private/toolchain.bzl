"""The Ruby module extension: the portable Ruby toolchain pinned in pins.json and gem hubs built from dx locks."""

load("@rules_ruby//ruby:deps.bzl", "rb_register_toolchains")
load("//core:pins.bzl", "lock_tag")
load("//core/modules:langs.bzl", "LANGS")
load("//core/pins:dx_ruby.bzl", "DATA")
load(":gems.bzl", "ruby_gems_repos")
load(":seven_zip.bzl", "ruby_seven_zip")

visibility(["//ruby"])

_PORTABLE_RUBY = DATA["portable_ruby"]

RUBY_VERSION = _PORTABLE_RUBY["version"]

PORTABLE_RUBY_CHECKSUMS = _PORTABLE_RUBY["sha256"]

_GEMFILE = [hub for hub in LANGS["ruby"]["setup"]["hubs"] if hub["ecosystem"] == "ruby"][0]["manifest"]

def _ruby_impl(module_ctx):
    direct = []
    direct_dev = []
    toolchains = []
    for mod in module_ctx.modules:
        for tag in mod.tags.lock:
            hub = ruby_gems_repos(module_ctx, tag, _GEMFILE)
            if mod.is_root:
                (direct_dev if module_ctx.is_dev_dependency(tag) else direct).append(hub)
        for toolchain in mod.tags.toolchain:
            if toolchain.name in toolchains:
                continue
            if not mod.is_root and toolchain.name != "ruby":
                fail("ruby.toolchain: only the root module may name the toolchain, got " + toolchain.name)
            toolchains.append(toolchain.name)
            if mod.is_root:
                names = [toolchain.name, "dx_%s_toolchains" % toolchain.name]
                (direct_dev if module_ctx.is_dev_dependency(toolchain) else direct).extend(names)
    ruby_seven_zip(name = "dx_ruby_seven_zip")
    for name in toolchains:
        rb_register_toolchains(
            name = name,
            version = RUBY_VERSION,
            portable_ruby = True,
            portable_ruby_checksums = PORTABLE_RUBY_CHECKSUMS,
            resolved_version = RUBY_VERSION,
            seven_zip = "@dx_ruby_seven_zip//:7z.exe",
        )
    return module_ctx.extension_metadata(
        reproducible = True,
        root_module_direct_deps = direct,
        root_module_direct_dev_deps = direct_dev,
    )

ruby = module_extension(
    doc = "Registers the portable Ruby pinned in ruby/pins.json, and builds a gem hub from the dx lock each `lock` tag names.",
    implementation = _ruby_impl,
    tag_classes = {
        "lock": lock_tag,
        "toolchain": tag_class(
            doc = "The pinned portable Ruby toolchain, as @<name> and @dx_<name>_toolchains.",
            attrs = {
                "name": attr.string(default = "ruby", doc = "Base name of the toolchain repositories."),
            },
        ),
    },
)
