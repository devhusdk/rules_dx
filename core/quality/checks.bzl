"""Rules that run the quality checks of one target, for the languages to declare next to it."""

load("//core/quality:real_core.bzl", "real_make_bundle_aspect", "real_merged_output_groups")

visibility(["//android/...", "//ansible/...", "//avro/...", "//bicep/...", "//capnproto/...", "//cc/...", "//cloudformation/...", "//cmake/...", "//core/...", "//d/...", "//dart/...", "//dockerfile/...", "//dotnet/...", "//erlang/...", "//flatbuffers/...", "//fortran/...", "//go/...", "//haskell/...", "//java/...", "//javascript/...", "//julia/...", "//kotlin/...", "//kubernetes/...", "//lua/...", "//make/...", "//ocaml/...", "//perl/...", "//php/...", "//powershell/...", "//python/...", "//rego/...", "//ruby/...", "//rust/...", "//scala/...", "//sql/...", "//swift/...", "//terraform/...", "//thrift/...", "//zig/..."])

def dx_check_aspect(kind, members):
    """Builds the aspect that runs one kind of check with the tools of the members, and fails for a tool they lack."""
    return real_make_bundle_aspect(kind, members, require_tools = True)

def _check_impl(ctx):
    target = ctx.attr.target
    checked = [target[OutputGroupInfo]] if OutputGroupInfo in target else []
    return [DefaultInfo(), OutputGroupInfo(**real_merged_output_groups(checked))]

def dx_check_rule(kind, check_aspect):
    """Makes the rule whose targets give the results of check_aspect on another target."""
    return rule(
        implementation = _check_impl,
        doc = "Gives the " + kind + " results of a target. Building it runs nothing; its output groups hold the results.",
        attrs = {
            "owner": attr.string(doc = "The name of the target, in this package, that dx reports the results under.", mandatory = True),
            "target": attr.label(aspects = [check_aspect], doc = "The target to check.", mandatory = True),
        },
    )
