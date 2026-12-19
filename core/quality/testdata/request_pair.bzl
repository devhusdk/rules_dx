"""Runs one quality aspect on one fixture in two configurations that differ only in a setting the fixture never reads, and exposes the request and results of each."""

load("//python:defs.bzl", "python_test")
load(":all_languages.bzl", "real_protobuf_lint_aspect")

visibility(["//core/quality/testdata/..."])

_UNREAD_SETTING = str(Label(":request_pair_unread"))

def _unread_transition(value):
    """Returns a transition that sets a setting no fixture reads to value."""
    return transition(
        implementation = lambda _settings, _attr: {_UNREAD_SETTING: value},
        inputs = [],
        outputs = [_UNREAD_SETTING],
    )

def _side(ctx, which, target):
    """Links the quality request and results of target under a directory named which and writes a manifest naming them and the configuration they came from."""
    requests = [f for f in target[OutputGroupInfo].dx_inputs.to_list() if f.basename.endswith("-request.json")]
    results = target[OutputGroupInfo].dx_results.to_list()
    links = []
    for f in requests + results:
        link = ctx.actions.declare_file("%s/%s/%s" % (ctx.label.name, which, f.basename))
        ctx.actions.symlink(output = link, target_file = f)
        links.append(link)
    manifest = ctx.actions.declare_file("%s/%s.json" % (ctx.label.name, which))
    ctx.actions.write(manifest, json.encode({
        "requests": [link.short_path for link in links[:len(requests)]],
        "results": [link.short_path for link in links[len(requests):]],
        "roots": sorted({f.root.path: None for f in requests + results}.keys()),
    }))
    return manifest, depset(links + [manifest])

def _request_pair_impl(ctx):
    first_manifest, first = _side(ctx, "first", ctx.attr.first[0])
    second_manifest, second = _side(ctx, "second", ctx.attr.second[0])
    return [
        DefaultInfo(files = depset(transitive = [first, second])),
        OutputGroupInfo(first_manifest = depset([first_manifest]), second_manifest = depset([second_manifest])),
    ]

_request_pair = rule(
    implementation = _request_pair_impl,
    doc = "Applies the protobuf lint aspect to one fixture in two configurations.",
    attrs = {
        "first": attr.label(cfg = _unread_transition("first"), aspects = [real_protobuf_lint_aspect], mandatory = True, doc = "The fixture in the first configuration."),
        "second": attr.label(cfg = _unread_transition("second"), aspects = [real_protobuf_lint_aspect], mandatory = True, doc = "The fixture in the second configuration."),
    },
)

def request_pair_test(name, target, **kwargs):
    """Fails when the protobuf lint of target writes a different request or result in a second configuration, so its spawns could not share a cache entry."""
    _request_pair(name = name + "_pair", first = target, second = target, testonly = True, tags = ["manual"])
    for which in ["first", "second"]:
        native.filegroup(name = "%s_%s_manifest" % (name, which), srcs = [name + "_pair"], output_group = which + "_manifest", testonly = True, tags = ["manual"])
    python_test(
        name = name,
        size = "small",
        srcs = ["request_pair_test.py"],
        data = [name + "_pair", name + "_first_manifest", name + "_second_manifest"],
        dep_group = "dx-python-tools-test",
        env = {
            "FIRST": "$(rootpath %s_first_manifest)" % name,
            "SECOND": "$(rootpath %s_second_manifest)" % name,
        },
        deps = ["@dx_quality_pypi//pytest"],
        **kwargs
    )
