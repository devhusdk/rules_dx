"""The providers every BEAM language's app forwarder adds to ErlangAppInfo."""

load(":providers.bzl", "BeamInfo", "ErlangAppInfo", "ErlangNifInfo")

visibility(["//elixir/private"])

def _beams(info):
    """The beams of one ErlangAppInfo: listed .beam files and ebin directories."""
    return [f for f in info.beam if f.is_directory or f.extension == "beam"]

NIFS_ATTR = {
    "nifs": attr.label_list(
        doc = "erlang_nif targets this app loads from its priv directory.",
        providers = [ErlangNifInfo],
    ),
}

def beam_providers(ctx, upstream, plts = [], code = []):
    """Returns the ErlangNifInfo of the `nifs` attribute and the BeamInfo of an ErlangAppInfo target."""
    nifs = [nif[ErlangNifInfo] for nif in ctx.attr.nifs]
    info = upstream[ErlangAppInfo]
    return [ErlangNifInfo(
        libraries = depset(transitive = [nif.libraries for nif in nifs]),
        objects_lists = depset(transitive = [nif.objects_lists for nif in nifs]),
    ), BeamInfo(
        app_name = info.app_name,
        owned = depset(_beams(info)),
        deps = depset([b for dep in info.deps for b in _beams(dep[ErlangAppInfo])]),
        extra_apps = info.extra_apps,
        plts = plts,
        code = code,
    )]
