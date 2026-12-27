"""The providers every BEAM language's app forwarder adds to ErlangAppInfo."""

load(":providers.bzl", "BeamInfo", "ErlangAppInfo", "ErlangNifInfo")

visibility(["//elixir/private"])

NIFS_ATTR = {
    "nifs": attr.label_list(
        doc = "erlang_nif targets this app loads from its priv directory.",
        providers = [ErlangNifInfo],
    ),
}

def _distinct(items):
    return {item: None for item in items}.keys()

def beam_providers(ctx, upstream, plts = [], code = [], plt_apps = []):
    """Returns the ErlangNifInfo of the `nifs` attribute and the BeamInfo of an ErlangAppInfo target, with the PLTs and code that its dependencies need."""
    nifs = [nif[ErlangNifInfo] for nif in ctx.attr.nifs]
    info = upstream[ErlangAppInfo]
    beams = [dep[BeamInfo] for dep in info.deps if BeamInfo in dep]
    plt_apps = _distinct(plt_apps + [app for beam in beams for app in beam.plt_apps])
    return [ErlangNifInfo(
        libraries = depset(transitive = [nif.libraries for nif in nifs]),
        objects_lists = depset(transitive = [nif.objects_lists for nif in nifs]),
    ), BeamInfo(
        app_name = info.app_name,
        owned = info.beams,
        deps = depset(transitive = [dep[ErlangAppInfo].beams for dep in info.deps if dep[ErlangAppInfo].app_name not in plt_apps]),
        extra_apps = info.extra_apps,
        plts = _distinct(plts + [plt for beam in beams for plt in beam.plts]),
        plt_apps = plt_apps,
        code = _distinct(code + [f for beam in beams for f in beam.code]),
    )]
