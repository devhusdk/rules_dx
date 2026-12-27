"""The Scala sources that the Twirl compiler writes for templates."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//core/codegen:codegen.bzl", "codegen_srcjar")
load("//core/testing:providers.bzl", "display_label")

visibility(["//scala/private"])

def _template_args(template):
    return [template.staged.path, template.logical, template.file.short_path]

def _twirl_sources_impl(ctx):
    package = ctx.label.package + "/" if ctx.label.package else ""
    prefix = ctx.attr.template_package.replace(".", "/") + "/" if ctx.attr.template_package else ""
    templates = []
    for file in ctx.files.srcs:
        path = file.short_path
        if not path.startswith(package):
            fail("twirl_library %s: %s is not in this package" % (display_label(ctx.label).removesuffix("_sources"), path))
        logical = prefix + path.removeprefix(package)
        staged = ctx.actions.declare_file(ctx.label.name + "_templates/" + logical)
        ctx.actions.symlink(output = staged, target_file = file)
        templates.append(struct(file = file, logical = logical, staged = staged))
    tree = ctx.actions.declare_directory(ctx.label.name + "_twirl")
    args = ctx.actions.args()
    args.add_all([tree], expand_directories = False)
    args.add(ctx.attr._scala_version[BuildSettingInfo].value)
    args.add(len(ctx.attr.imports))
    args.add_all(ctx.attr.imports)
    args.add_all(templates, map_each = _template_args)
    ctx.actions.run(
        executable = ctx.executable._twirl,
        inputs = [template.staged for template in templates],
        outputs = [tree],
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = "Twirl",
        toolchain = None,
        progress_message = "Compiling Twirl templates of " + str(ctx.label),
    )
    return [DefaultInfo(files = depset([codegen_srcjar(ctx, [tree], ctx.label.name + ".srcjar", "TwirlSrcjar")]))]

twirl_sources = rule(
    implementation = _twirl_sources_impl,
    doc = "A srcjar with the Scala source of each Twirl template.",
    attrs = {
        "imports": attr.string_list(doc = "Scala imports that every template gets, such as models._."),
        "srcs": attr.label_list(
            allow_empty = False,
            allow_files = [".scala.html", ".scala.js", ".scala.txt", ".scala.xml"],
            mandatory = True,
            doc = "Templates of this Bazel package, in any of its folders.",
        ),
        "template_package": attr.string(doc = "Scala package of the folder that holds the BUILD file, such as views."),
        "_scala_version": attr.label(default = Label("//scala:scala_version"), providers = [BuildSettingInfo]),
        "_twirl": attr.label(default = Label("//scala/private/twirl"), executable = True, cfg = "exec"),
        "_zipper": attr.label(default = Label("@bazel_tools//tools/zip:zipper"), executable = True, cfg = "exec"),
    },
)
