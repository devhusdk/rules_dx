"""The rule that gives one native gem the C and C++ libraries of the build."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")

visibility("public")

def build_variable(gem):
    """Returns the environment variable that holds the build options Bundler reads for `gem`."""
    return "BUNDLE_BUILD__" + gem.replace(".", "__").replace("-", "___").upper()

def _ruby_string(value):
    return "\"%s\"" % "".join(["\\" + char if char in "\\\"#" else char for char in value.elems()])

def _ruby_value(value):
    return _ruby_string(value) if type(value) == "string" else "[%s]" % ", ".join([_ruby_string(item) for item in value])

def _archives(linking_context):
    return [
        library.pic_static_library or library.static_library
        for linker_input in linking_context.linker_inputs.to_list()
        for library in linker_input.libraries
        if library.pic_static_library or library.static_library
    ]

def _native_gem_impl(ctx):
    folder = ctx.label.name + ".lib"
    links = []
    lib = None
    for name, target in ctx.attr.libs.items():
        archives = _archives(target[CcInfo].linking_context)
        if not archives:
            fail("%s: %s has no static library for -l%s" % (ctx.label, target.label, name))
        link = ctx.actions.declare_file("%s/lib%s.a" % (folder, name))
        ctx.actions.symlink(output = link, target_file = archives[0])
        links.append(link)
        lib = link.dirname
    merged = cc_common.merge_cc_infos(cc_infos = [target[CcInfo] for target in ctx.attr.libs.values()])
    compilation = merged.compilation_context
    archives = _archives(merged.linking_context)
    script = ctx.actions.declare_file(ctx.label.name + ".rb")
    settings = {
        "archives": [archive.path for archive in archives],
        "defines": compilation.defines.to_list(),
        "includes": depset(transitive = [compilation.includes, compilation.system_includes, compilation.external_includes]).to_list(),
        "lib": lib or script.dirname,
        "linkopts": [flag for linker_input in merged.linking_context.linker_inputs.to_list() for flag in linker_input.user_link_flags],
        "options": ctx.attr.options,
        "path": script.path,
        "quote_includes": compilation.quote_includes.to_list(),
        "variable": build_variable(ctx.attr.gem),
    }
    ctx.actions.expand_template(
        template = ctx.file._template,
        output = script,
        substitutions = {"{settings}": "{\n%s}" % "".join(["  %s => %s,\n" % (_ruby_string(key), _ruby_value(value)) for key, value in settings.items()])},
    )
    return [DefaultInfo(
        files = depset([script]),
        runfiles = ctx.runfiles(links + archives, transitive_files = compilation.headers),
    )]

native_gem = rule(
    implementation = _native_gem_impl,
    doc = "Writes the Ruby file that `rb_bundle_install` preloads so that the `extconf.rb` of one gem finds the libraries of `libs`.",
    attrs = {
        "gem": attr.string(mandatory = True, doc = "The name of the gem."),
        "libs": attr.string_keyed_label_dict(providers = [CcInfo], doc = "The library per name the gem links with, such as `pq` for `-lpq`."),
        "options": attr.string_list(doc = "More options for the `extconf.rb` of the gem."),
        "_template": attr.label(default = ":native_gem_settings.rb.tpl", allow_single_file = True),
    },
)
