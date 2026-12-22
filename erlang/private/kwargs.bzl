"""Keyword helpers for the Erlang wrappers."""

load("//core:platform_support.bzl", "compatible_with", "lang_cells", "lang_support")
load("//core:wrapper.bzl", "dx_language_kwargs", "dx_warnings_as_errors", "dx_without_warnings_attr")
load("//erlang/private/toolchain:pins.bzl", "CELLS")

visibility(["//elixir/private", "//erlang/private/tools", "//erlang/tests"])

PLATFORM_SUPPORT = lang_support("erlang", CELLS, lang_cells("erlang"), "//erlang/private/toolchain")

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
    out = {"testonly": True} if testonly else {}
    if nifs:
        out["nifs"] = nifs
    if tags != None:
        out["tags"] = tags
    if kwargs.get("target_compatible_with", None) != None:
        out["target_compatible_with"] = kwargs["target_compatible_with"]
    return out

def erlang_kwargs(kwargs):
    """Returns kwargs with the Erlang platform guard appended."""
    return dx_language_kwargs(dx_without_warnings_attr(kwargs), [], ERLANG_COMPATIBLE_WITH)

_WERROR = ["-Werror"]

_WARNINGS = _WERROR + ["+warn_untyped_record", "+warn_unused_import", "+warn_export_vars"]

_APP_WARNINGS = _WARNINGS + ["+warn_export_all", "+warn_missing_spec"]

_TEST_WARNINGS = _WARNINGS + ["+nowarn_export_all"]

def erlc_warning_flags(test):
    """Returns the erlc flags warnings_as_errors turns on: test code may export_all and leave out specs."""
    return _TEST_WARNINGS if test else _APP_WARNINGS

def _without_werror(opts):
    return [opt for opt in opts if opt not in _WERROR]

def erlang_erlc_kwargs(kwargs, defaults, test = False):
    """Returns erlang_kwargs with the strict erlc flags on erlc_opts following warnings_as_errors."""
    if kwargs.get("beam_files") != None:
        return erlang_kwargs(kwargs)
    rest, flag = dx_warnings_as_errors(kwargs, erlc_warning_flags(test))
    opts = rest.get("erlc_opts")
    if opts == None:
        opts = _without_werror(defaults)
    elif type(opts) == "list":
        opts = _without_werror(opts)
    rest["erlc_opts"] = opts + flag
    return erlang_kwargs(rest)

def erlang_bytecode_kwargs(kwargs):
    """Returns the erlang_bytecode kwargs without erlc_opts, the erlc_opts target it named, and the strict erlc flags."""
    rest, flag = dx_warnings_as_errors(kwargs, erlc_warning_flags(kwargs.get("testonly", False)))
    base = rest.pop("erlc_opts", None)
    return erlang_kwargs(rest), base, flag

def nif_library_name(name):
    """Returns the name of the shared library target one NIF links."""
    return "_lib" + name + ".so"

def release_priv_path(package_path, short_path):
    """Returns where one priv file lands below priv in a release: its path below the app's priv directory."""
    rel = short_path.removeprefix(package_path + "/") if package_path else short_path
    if rel.startswith("priv/"):
        return rel.removeprefix("priv/")
    return short_path.rpartition("/")[2]
