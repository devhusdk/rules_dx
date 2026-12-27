"""Hermetic Elixir acquisition and toolchain registration."""

load("//core:fetch.bzl", "fetch_pin")
load("//elixir/private:hex.bzl", "hex_extract", "hex_tarball_url")

visibility(["//elixir/tests"])

DIST_NAME = "dx_elixir"

CREDO_NAME = "dx_credo"

VERSION_FILE = "DX_ELIXIR_VERSION"

_APPLICATIONS = ["eex", "elixir", "ex_unit", "iex", "logger", "mix"]

_DIALYZER_PLT = ["elixir", "logger"]

DROPPED_PATHS = ["man", "Makefile", "bin/iex.bat", "bin/mix.bat", "bin/mix.ps1"]

ERL_OPTIONS_MARKER = "$ELIXIR_ERL_OPTIONS $ERL"

SCRIPT_PATH_CYGWIN = 'if [ "$OSTYPE" = "cygwin" ]; then SCRIPT_PATH'

UNICODE_ERL_OPTIONS = "+fnu -kernel standard_io_encoding unicode "

def elixir_script(source):
    """Returns the elixir launcher with Unicode file names and stdio whatever the locale."""
    if source.count(ERL_OPTIONS_MARKER) != 1:
        fail("bin/elixir no longer passes ELIXIR_ERL_OPTIONS once")
    source = source.replace(ERL_OPTIONS_MARKER, UNICODE_ERL_OPTIONS + ERL_OPTIONS_MARKER)
    if SCRIPT_PATH_CYGWIN not in source:
        fail("bin/elixir no longer converts SCRIPT_PATH on cygwin")
    return source.replace(SCRIPT_PATH_CYGWIN, SCRIPT_PATH_CYGWIN.replace('= "cygwin" ]', '= "cygwin" ] || [ "$OSTYPE" = "msys" ]'))

BAT_ERL_OPTIONS_MARKER = '  "%ERTS_BIN%erl.exe" %ELIXIR_ERL_OPTIONS%'

def elixir_bat(source):
    """Returns the Windows elixir launcher with Unicode file names and stdio whatever the code page."""
    if source.count(BAT_ERL_OPTIONS_MARKER) != 1:
        fail("bin/elixir.bat no longer passes ELIXIR_ERL_OPTIONS once")
    return source.replace(BAT_ERL_OPTIONS_MARKER, '  "%ERTS_BIN%erl.exe" ' + UNICODE_ERL_OPTIONS.strip() + " %ELIXIR_ERL_OPTIONS%")

_DIST_BUILD = """load("@rules_dx//elixir/private/toolchain:elixir.bzl", "dx_elixir", "elixir_toolchain")

package(default_visibility = ["//visibility:public"])

dx_elixir(
    name = "elixir_tree",
    srcs = glob(["**"], exclude = ["BUILD.bazel", "REPO.bazel"]),
    root = "{version_file}",
)

elixir_toolchain(
    name = "toolchain",
    elixir = ":elixir_tree",
)

filegroup(
    name = "stdlib_beams",
    srcs = glob([
        "lib/%s/ebin/Elixir.*.beam" % app
        for app in ["eex", "elixir", "ex_unit", "iex", "logger", "mix"]
    ]),
)
{dialyzer_beams}"""

_DIALYZER_BEAMS = """
filegroup(
    name = "dialyzer_beams_{app}",
    srcs = glob(["lib/{app}/ebin/*.beam"]),
)
"""

_CREDO_ROOT = '"../../../../"'

CREDO_REWRITES = {
    "bunt": {
        "lib/bunt.ex": [("@version Mix.Project.config()[:version]", '@version "{version}"')],
    },
    "credo": {
        "lib/credo.ex": [("@version Mix.Project.config()[:version]", '@version "{version}"')],
        "lib/credo/check.ex": [
            ("app = Mix.Project.config()[:app]", "app = :credo"),
            ('Code.eval_file(".credo.exs")', 'Code.eval_file(Path.expand("../../.credo.exs", __DIR__))'),
        ],
        "lib/credo/cli/command/gen.check.ex": [("File.read!(@check_template_filename)", "File.read!(Path.expand(" + _CREDO_ROOT + " <> @check_template_filename, __DIR__))")],
        "lib/credo/cli/command/gen.config.ex": [("File.read!(@config_filename)", "File.read!(Path.expand(" + _CREDO_ROOT + " <> @config_filename, __DIR__))")],
        "lib/credo/cli/output/ui.ex": [("if Mix.env() == :test do", "if false do")],
        "lib/credo/execution/task/append_default_config.ex": [("File.read!(@default_config_filename)", "File.read!(Path.expand(" + _CREDO_ROOT + " <> @default_config_filename, __DIR__))")],
        "lib/credo/execution/task/write_debug_report.ex": [('File.read!(".template.debug.html")', "File.read!(Path.expand(" + _CREDO_ROOT + ' <> ".template.debug.html", __DIR__))')],
    },
}

def credo_rewrites(package, path, text, version):
    """Returns one Credo-family source with its compile-time Mix reads pinned; fails unless each marker appears once."""
    for old, new in CREDO_REWRITES.get(package, {}).get(path, []):
        if text.count(old) != 1:
            fail("{} {} no longer has exactly one `{}`".format(package, path, old))
        text = text.replace(old, new.replace("{version}", version))
    return text

_CREDO_BUILD = """load("@rules_dx//elixir/private:defs.bzl", "ELIXIR_COMPATIBLE_WITH", "elixir_app")

package(default_visibility = ["//visibility:public"])

elixir_app(
    name = "{package}",
    app_version = "{version}",
    data = glob([".*", "LICENSE*"], allow_empty = True),
    deps = [{deps}],
    warnings_as_errors = False,
    srcs = glob(["lib/**/*.ex"], exclude = ["lib/mix/**"]),
    target_compatible_with = ELIXIR_COMPATIBLE_WITH,
)
"""

_CREDO_DEPS = {
    "bunt": [],
    "credo": ["bunt", "file_system", "jason"],
    "file_system": [],
    "jason": [],
}

def credo_build(package, version):
    """Returns the BUILD file of one vendored Credo-family package."""
    deps = ", ".join(['"//{}"'.format(dep) for dep in _CREDO_DEPS[package]])
    return _CREDO_BUILD.format(package = package, version = version, deps = deps)

def _credo_impl(rctx):
    packages = json.decode(rctx.attr.packages)
    hex_extract(rctx, [struct(
        output = package,
        package = package,
        sha256 = pin["sha256"],
        urls = [hex_tarball_url(package, pin["version"])],
        version = pin["version"],
    ) for package, pin in packages.items()])
    for package, pin in packages.items():
        version = pin["version"]
        for path in CREDO_REWRITES.get(package, {}):
            rctx.file(package + "/" + path, credo_rewrites(package, path, rctx.read(package + "/" + path), version))
        rctx.file(package + "/BUILD.bazel", credo_build(package, version))
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", "")
    return rctx.repo_metadata(reproducible = True)

credo_repo = repository_rule(
    implementation = _credo_impl,
    doc = "Builds the pinned Credo and its dependencies from Hex sources.",
    attrs = {
        "packages": attr.string(mandatory = True, doc = "JSON object of each package's sha256 and version."),
    },
)

def _dist_impl(rctx):
    fetch_pin(rctx, rctx.attr, type = "zip")
    if rctx.read("VERSION").strip() != rctx.attr.version:
        fail("Elixir archive is not release " + rctx.attr.version)
    for app in _APPLICATIONS:
        if not rctx.path("lib/" + app + "/ebin/" + app + ".app").exists:
            fail("Elixir archive has no " + app + " application")
    for path in DROPPED_PATHS:
        rctx.delete(path)
    rctx.file("bin/elixir", elixir_script(rctx.read("bin/elixir")), executable = True)
    rctx.file("bin/elixir.bat", elixir_bat(rctx.read("bin/elixir.bat")), executable = True)
    rctx.file(VERSION_FILE, rctx.attr.version + "\n")
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", _DIST_BUILD.format(version_file = VERSION_FILE, dialyzer_beams = "".join([_DIALYZER_BEAMS.format(app = app) for app in _DIALYZER_PLT])))
    return rctx.repo_metadata(reproducible = True)

dist_repo = repository_rule(
    implementation = _dist_impl,
    doc = "Acquires the pinned precompiled Elixir distribution.",
    attrs = {
        "sha256": attr.string(mandatory = True, doc = "Digest of the release archive."),
        "urls": attr.string_list(mandatory = True, doc = "URLs of the release archive."),
        "version": attr.string(mandatory = True, doc = "Elixir release the archive must contain."),
    },
)
