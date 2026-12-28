"""The Ruby module extension: the portable Ruby toolchain pinned in pins.json and gem hubs built from dx locks."""

load("@dx_langs//:langs.bzl", "LANGS")
load("@rules_ruby//ruby:deps.bzl", "rb_register_toolchains")
load("//cli/prebuilt:hub.bzl", "read_prebuilt")
load("//core:module_tags.bzl", "root_tags", "unique_tags")
load("//core:pins.bzl", "create_hubs", "lock_tag")
load(":gems.bzl", "ruby_gems_repos")
load(":portable.bzl", "PORTABLE_RUBY_CHECKSUMS", "RUBY_VERSION", "portable_ruby_downloads")
load(":stdlib.bzl", "ruby_stdlib_repo")

visibility(["//ruby"])

_GEMFILE = [hub for hub in LANGS["ruby"]["setup"]["hubs"] if hub["ecosystem"] == "ruby"][0]["manifest"]

def _ruby_impl(module_ctx):
    prebuilt = json.decode(module_ctx.read(Label("//cli/prebuilt:prebuilt.json")))
    error = read_prebuilt(prebuilt).error
    if error:
        fail(error)
    downloads = portable_ruby_downloads(prebuilt)
    rb_register_toolchains(
        name = "ruby",
        version = RUBY_VERSION,
        portable_ruby = True,
        portable_ruby_checksums = downloads.sha256,
        portable_ruby_urls = downloads.urls,
        resolved_version = RUBY_VERSION,
        seven_zip = Label("@dx_seven_zip_host//:7z.exe"),
    )
    stdlib_archive = "ruby-{}.x86_64_linux.tar.gz".format(RUBY_VERSION)
    ruby_stdlib_repo(
        name = "dx_ruby_stdlib",
        sha256 = downloads.sha256[stdlib_archive],
        urls = downloads.urls[stdlib_archive],
        version = RUBY_VERSION,
    )
    in_rules_dx = any([mod.name == "rules_dx" and mod.is_root for mod in module_ctx.modules])
    native_gems = unique_tags(module_ctx.modules, "ruby", "native_gem", lambda tag: "gem %s of hub %s" % (tag.gem, tag.hub))
    hubs = [tag.name for tag in root_tags(module_ctx.modules, "lock")]
    for native_gem in native_gems:
        if native_gem.hub not in hubs:
            fail("no ruby.lock tag has the name %r; found" % native_gem.hub, native_gem)
    return create_hubs(
        module_ctx,
        "ruby",
        lambda tag: [ruby_gems_repos(module_ctx, tag, _GEMFILE, [native_gem for native_gem in native_gems if native_gem.hub == tag.name])],
        direct = ["ruby", "dx_ruby_stdlib", "dx_ruby_toolchains"] if in_rules_dx else [],
    )

_native_gem_tag = tag_class(
    doc = "Gives one gem that compiles C or C++ code the libraries it links with.",
    attrs = {
        "gem": attr.string(mandatory = True, doc = "The name of the gem, such as `pg`."),
        "hub": attr.string(mandatory = True, doc = "The `name` of the `lock` tag that locks the gem."),
        "libs": attr.string_keyed_label_dict(doc = "The C or C++ library per name the gem links with, such as `pq` for `-lpq`."),
        "options": attr.string_list(doc = "More options for the `extconf.rb` of the gem, such as `--use-system-libraries`."),
    },
)

ruby = module_extension(
    doc = "Declares the portable Ruby pinned in ruby/pins.json, and builds a gem hub from the dx lock each `lock` tag names. A `native_gem` tag gives a gem of a hub its C or C++ libraries.",
    implementation = _ruby_impl,
    tag_classes = {"lock": lock_tag, "native_gem": _native_gem_tag},
)
