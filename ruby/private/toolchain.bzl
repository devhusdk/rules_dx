"""The Ruby module extension: the portable Ruby toolchain pinned in pins.json and gem hubs built from dx locks."""

load("@dx_langs//:langs.bzl", "LANGS")
load("@rules_ruby//ruby:deps.bzl", "rb_register_toolchains")
load("//core:pins.bzl", "create_hubs", "lock_tag")
load("//core/pins:dx_ruby.bzl", "DATA")
load(":gems.bzl", "ruby_gems_repos")
load(":seven_zip.bzl", "ruby_seven_zip")

visibility(["//ruby"])

_PORTABLE_RUBY = DATA["portable_ruby"]

RUBY_VERSION = _PORTABLE_RUBY["version"]

PORTABLE_RUBY_CHECKSUMS = _PORTABLE_RUBY["sha256"]

_GEMFILE = [hub for hub in LANGS["ruby"]["setup"]["hubs"] if hub["ecosystem"] == "ruby"][0]["manifest"]

def _ruby_impl(module_ctx):
    ruby_seven_zip(name = "dx_ruby_seven_zip")
    rb_register_toolchains(
        name = "ruby",
        version = RUBY_VERSION,
        portable_ruby = True,
        portable_ruby_checksums = PORTABLE_RUBY_CHECKSUMS,
        resolved_version = RUBY_VERSION,
        seven_zip = "@dx_ruby_seven_zip//:7z.exe",
    )
    in_rules_dx = any([mod.name == "rules_dx" and mod.is_root for mod in module_ctx.modules])
    return create_hubs(
        module_ctx,
        "ruby",
        lambda tag: [ruby_gems_repos(module_ctx, tag, _GEMFILE)],
        direct = ["ruby", "dx_ruby_toolchains"] if in_rules_dx else [],
    )

ruby = module_extension(
    doc = "Declares the portable Ruby pinned in ruby/pins.json, and builds a gem hub from the dx lock each `lock` tag names.",
    implementation = _ruby_impl,
    tag_classes = {"lock": lock_tag},
)
