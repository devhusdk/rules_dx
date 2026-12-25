"""Forwards targets built under other build settings."""

visibility(["//cc/tests/...", "//core/tests/fixtures/warnings", "//gazelle/protobuf/tests/grpc", "//rust/tests", "//typescript/tests/fixtures/proto"])

def _forward_impl(ctx):
    return [DefaultInfo(
        files = depset(transitive = [src[DefaultInfo].files for src in ctx.attr.srcs]),
        runfiles = ctx.runfiles().merge_all([src[DefaultInfo].default_runfiles for src in ctx.attr.srcs]),
    )]

def _srcs_attrs(cfg):
    return {"srcs": attr.label_list(doc = "Targets to build and forward.", mandatory = True, cfg = cfg)}

def configured_srcs_rule(settings):
    """Returns a rule that forwards the files and runfiles of its srcs, built with settings, a dict of build setting names to values."""
    return rule(
        implementation = _forward_impl,
        doc = "Forwards srcs built with the settings of the rule.",
        attrs = _srcs_attrs(transition(
            implementation = lambda _settings, _attr: settings,
            inputs = [],
            outputs = settings.keys(),
        )),
    )

exec_srcs = rule(
    implementation = _forward_impl,
    doc = "Forwards srcs built in the exec configuration.",
    attrs = _srcs_attrs("exec"),
)
