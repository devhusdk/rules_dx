"""Keyword-argument defaults shared by the elixir wrappers."""

load("//core:platform_support.bzl", "compatible_with", "lang_support")
load("//core:wrapper.bzl", "dx_language_kwargs", "dx_warnings_as_errors")
load("//erlang/private:compile.bzl", "DEFAULT_ERLC_OPTS")
load("//erlang/private/toolchain:pins.bzl", OTP_CELLS = "CELLS")

visibility(["//elixir/private/tools", "//elixir/tests", "//tools/docs/elixir"])

PLATFORM_SUPPORT = lang_support("elixir", OTP_CELLS, "//erlang/private/toolchain")

ELIXIR_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

_ERLC_WERROR = "-Werror"

_WARNINGS_AS_ERRORS_ELIXIRC_OPTS = ["--warnings-as-errors"]

def elixir_app_mod_entry(module):
    """Returns the .app mod entry that starts one Elixir application module."""
    return "{mod, {'Elixir." + module + "', []}}"

def elixir_app_kwargs(kwargs, srcs):
    """Returns the upstream elixir_app kwargs with dx defaults filled in."""
    _, erlc_flags = dx_warnings_as_errors(kwargs, [_ERLC_WERROR])
    upstream, warning_flags = dx_warnings_as_errors(kwargs, _WARNINGS_AS_ERRORS_ELIXIRC_OPTS)
    upstream["srcs"] = srcs
    upstream["elixirc_opts"] = list(upstream.get("elixirc_opts") or []) + warning_flags
    upstream["erlc_opts"] = [opt for opt in DEFAULT_ERLC_OPTS if opt != _ERLC_WERROR] + erlc_flags
    module = upstream.pop("app_module", None)
    if module != None:
        extra = upstream.get("app_extra_keys")
        upstream["app_extra_keys"] = elixir_app_mod_entry(module) + (",\n" + extra if extra else "")
    return upstream

def elixir_kwargs(kwargs):
    """Returns kwargs with the Elixir platform guard appended."""
    return dx_language_kwargs(kwargs, ELIXIR_COMPATIBLE_WITH)

COVER_LOAD = "if path = System.get_env(~s(DX_ELIXIR_COVER_SCRIPT)), do: Code.require_file(path, System.fetch_env!(~s(TEST_SRCDIR)))"

def elixir_cover_opts(opts):
    """Returns the elixir options that load the coverage script when a coverage run names one."""
    return ["-e", COVER_LOAD] + (opts or [])
