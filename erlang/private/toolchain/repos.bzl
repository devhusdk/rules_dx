"""The Erlang/OTP toolchain hub and cell repository names."""

load("//core:cell_archive.bzl", "cell_repo")
load("//core:jammy_runtime.bzl", "jammy_closure")
load(":pins.bzl", "CELLS")

visibility(["//erlang/tests"])

HUB_NAME = "dx_erlang_toolchains"

_HUB_NIF = """cc_library(
    name = "erl_nif",
    target_compatible_with = select({compatible}),
    deps = select({deps}),
)
"""

def otp_pin(cell):
    """Returns the JSON of one OTP cell and its runtime closure, as otp_repo reads it."""
    info = CELLS[cell]
    return json.encode({field: getattr(info, field) for field in dir(info)} | {"runtime": jammy_closure(info.runtime)})

def nif_header_cases(cells):
    """Returns the hub select cases that map each target cell to its erl_nif header library."""
    cases = {"@rules_dx//erlang/private/toolchain:cell_" + cell: ["@" + cell_repository_name(cell) + "//:erl_nif"] for cell in sorted(cells)}
    cases["//conditions:default"] = []
    return cases

def nif_compatible_cases(cells):
    """Returns the hub select cases that make erl_nif incompatible outside the pinned cells."""
    cases = {"@rules_dx//erlang/private/toolchain:cell_" + cell: [] for cell in sorted(cells)}
    cases["//conditions:default"] = ["@platforms//:incompatible"]
    return cases

HEX_BUILD = """load("@rules_dx//erlang/private:app.bzl", "erlang_app")

package(default_visibility = ["//visibility:public"])

erlang_app(
    app_name = "{app}",
    app_version = "{version}",
    extra_apps = {extra_apps},
    deps = {deps},
)
"""

def cell_repository_name(cell):
    """Returns the repository name one qualified cell is acquired into."""
    return cell_repo(HUB_NAME, cell)

def hub_build():
    """Returns the hub BUILD file: the erl_nif library of the target cell."""
    return "\n".join([
        'load("@rules_cc//cc:defs.bzl", "cc_library")\n\npackage(default_visibility = ["//visibility:public"])\n',
        _HUB_NIF.format(
            compatible = repr(nif_compatible_cases(CELLS.keys())),
            deps = repr(nif_header_cases(CELLS.keys())),
        ),
    ])
