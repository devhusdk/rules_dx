"""The generated main of a ruby_fuzz_test."""

load("//core:rlocation.bzl", "rlocation_path")
load("//ruby/private/coverage:pins.bzl", "RUBY_FUZZ_GEMS", "RUBY_FUZZ_REPOSITORY", "gem_dir")

visibility(["//ruby/private"])

_RUZZY = Label("@%s//:%s/lib/%s" % (RUBY_FUZZ_REPOSITORY, gem_dir(RUBY_FUZZ_GEMS[0]), RUBY_FUZZ_GEMS[0].entry))

def _ruby_fuzz_entry_impl(ctx):
    ctx.actions.expand_template(
        template = ctx.file._template,
        output = ctx.outputs.out,
        substitutions = {
            "%{" + key + "}": rlocation_path(ctx, file)
            for key, file in {
                "cruzzy": ctx.file._cruzzy,
                "driver": ctx.file._driver,
                "harness": ctx.file.harness,
                "ruzzy": ctx.file._ruzzy,
            }.items()
        },
    )

ruby_fuzz_entry = rule(
    implementation = _ruby_fuzz_entry_impl,
    doc = "Writes the main that hands harness to Ruzzy.",
    attrs = {
        "harness": attr.label(doc = "The fuzz harness.", allow_single_file = [".rb"], mandatory = True),
        "out": attr.output(doc = "The generated main.", mandatory = True),
        "_cruzzy": attr.label(default = Label("//ruby/private/fuzz:cruzzy"), allow_single_file = True),
        "_driver": attr.label(default = Label("//ruby/private/fuzz:driver.rb"), allow_single_file = True),
        "_ruzzy": attr.label(default = _RUZZY, allow_single_file = True),
        "_template": attr.label(default = Label("//ruby/private/fuzz:entry.rb.tpl"), allow_single_file = True),
    },
)
