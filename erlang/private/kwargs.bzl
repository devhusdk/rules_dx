"""Keyword helpers for the Erlang wrappers."""

load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:platform_support.bzl", "compatible_with", "lang_support")
load("//core:wrapper.bzl", "dx_language_kwargs", "dx_platform_kwargs", "dx_prepend_flags", "dx_warnings_as_errors", "dx_without_warnings_attr")
load("//erlang/private/toolchain:pins.bzl", "CELLS")
load(":compile.bzl", "erlc_opts_kwargs")

visibility("public")

PLATFORM_SUPPORT = lang_support("erlang", CELLS)

ERLANG_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

def is_label(entry):
    """Returns whether an attribute entry names a target instead of a file of the package."""
    return entry.startswith((":", "//", "@"))

def nif_priv(kwargs, nifs, glob = None):
    """Returns the full priv list: globbed priv files, extra_priv, then the NIF libraries."""
    glob = glob if glob != None else native.glob
    extra = list(kwargs.get("extra_priv", []))
    return glob(["priv/**/*"], exclude = [entry for entry in extra if not is_label(entry)], allow_empty = True) + extra + nifs

def beam_app_forward_kwargs(testonly, nifs, tags, kwargs):
    """Returns the kwargs the public erlang_app and elixir_app forwarders keep."""
    return dx_pick_kwargs(
        {"nifs": nifs or None, "tags": tags, "testonly": testonly or None},
        ("nifs", "tags", "testonly"),
    ) | dx_pick_kwargs(kwargs, ("deprecation",)) | dx_platform_kwargs(kwargs)

def erlang_kwargs(kwargs):
    """Returns kwargs with the Erlang platform guard appended."""
    return dx_language_kwargs(kwargs, ERLANG_COMPATIBLE_WITH)

_WARNINGS = ["+warn_untyped_record", "+warn_unused_import", "+warn_export_vars"]

_APP_WARNINGS = _WARNINGS + ["+warn_export_all", "+warn_missing_spec"]

_TEST_WARNINGS = _WARNINGS + ["+nowarn_export_all"]

def _split_warning_flags(kwargs, test):
    """Returns kwargs without warnings_as_errors, and the strict erlc flags: test code may export_all and leave out specs."""
    rest, werror = dx_warnings_as_errors(kwargs, ["-Werror"])
    return rest, werror + (_TEST_WARNINGS if test else _APP_WARNINGS)

def erlang_erlc_kwargs(kwargs, defaults, test = False):
    """Returns erlang_kwargs with the strict erlc flags before and the defaults around the user's erlc_opts."""
    if kwargs.get("beam_files") != None:
        return erlang_kwargs(dx_without_warnings_attr(kwargs))
    rest, flags = _split_warning_flags(erlc_opts_kwargs(kwargs, defaults), test)
    return erlang_kwargs(dx_prepend_flags(rest, "erlc_opts", flags))

def erlang_bytecode_kwargs(kwargs):
    """Returns the erlang_bytecode kwargs without erlc_opts, the erlc_opts target it named, and the strict erlc flags."""
    rest, flags = _split_warning_flags(kwargs, kwargs.get("testonly", False))
    base = rest.pop("erlc_opts", None)
    return erlang_kwargs(rest), base, flags

def release_priv_path(package_path, short_path):
    """Returns where one priv file lands below priv in a release: its path below the app's priv directory."""
    rel = short_path.removeprefix(package_path + "/") if package_path else short_path
    if rel.startswith("priv/"):
        return rel.removeprefix("priv/")
    return short_path.rpartition("/")[2]
