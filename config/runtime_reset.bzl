"""Settings the llvm runtime transitions pin to their exec configuration value, and a different value targets carry for each."""

load("@dx_lang_settings//:defs.bzl", "SETTINGS_OFF")
load("@dx_lang_settings//:scala.bzl", "SCALA_VERSION", "SCALA_VERSIONS")
load("//core/quality/configs/clippy:flags.bzl", "CLIPPY_FLAGS")
load(":config_flag.bzl", "config_flag_default")
load(":config_flags.bzl", "CONFIG_FLAG_DEFAULTS")
load(":python_version.bzl", "PYTHON_VERSION")
load(":tool_defaults.bzl", "TOOL_DEFAULTS")
load(":tool_flag.bzl", "shipped_tool", "tool_flag_default")

visibility(["//config/tests", "//tools/prebuilt", "@llvm//..."])

def transition_settings(table):
    """Returns the table keyed by transition setting names."""
    return {
        ("//command_line_option:" + setting if type(setting) == "string" else str(setting)): value
        for setting, value in table.items()
    }

def runtime_reset_scala(version, versions, carried):
    """Returns the Scala version entry, empty when no second version exists to carry."""
    others = [other for other in versions if other != version]
    if not others:
        return {}
    return {Label("@rules_scala_config//:scala_version"): others[0] if carried else version}

def _other_than(default, values):
    return [value for value in values if value != default][0]

def unknown_langs(tables, off):
    """Returns the names in off that tables has no language for."""
    return [name for name in off if name not in tables]

def runtime_reset_langs(tables, off):
    """Returns the entries of every language in tables that off does not list."""
    unknown = unknown_langs(tables, off)
    if unknown:
        fail("--repo_env=DX_LANG_SETTINGS_OFF takes a comma-separated list of {}, not {}".format(", ".join(sorted(tables)), ", ".join(unknown)))
    return {
        setting: value
        for lang, table in tables.items()
        if lang not in off
        for setting, value in table.items()
    }

LANG_RESET = {
    "go": {
        Label("@rules_go//go/config:pure"): False,
        Label("@rules_go//go/config:race"): False,
        Label("@rules_go//go/private:bootstrap_nogo"): False,
        Label("@rules_go//go/private/rules:original_pure"): "",
        Label("@rules_go//go/private/rules:original_race"): "",
        Label("@rules_go//go/private/rules:pure_attribute"): "",
    },
    "python": {
        Label("@rules_py//py/private/interpreter:python_version"): PYTHON_VERSION,
        Label("@rules_py//uv/private/constraints/dep_group:baseline"): "<unset>",
        Label("@rules_py//uv/private/constraints/dep_group:dep_group"): "",
    },
    "rust": {
        Label("//rust/private/quality:shipped_clippy_flags"): CLIPPY_FLAGS,
        Label("@rules_rust//rust/private:bootstrap_setting"): False,
        Label("@rules_rust//rust/settings:clippy.toml"): str(Label("@rules_rust//rust/settings:.clippy.toml")),
        Label("@rules_rust//rust/settings:clippy_flag"): [],
        Label("@rules_rust//rust/settings:clippy_output_diagnostics"): False,
        Label("@rules_rust//rust/settings:extra_rustc_flags"): [],
        Label("@rules_rust//rust/settings:nested_clippy_configs"): str(Label("@rules_rust//rust/settings:no_nested_clippy_configs")),
        Label("@rules_rust//rust/settings:pipelined_compilation"): False,
        Label("@rules_rust//rust/settings:rustc_output_diagnostics"): True,
        Label("@rules_rust//rust/settings:toolchain_linker_wrapper"): str(Label("//rust:toolchain_linker")),
        Label("//rust/private/quality:cross_lint"): False,
        Label("//rust/private/toolchain:test_browser"): "firefox",
    },
    "scala": runtime_reset_scala(SCALA_VERSION, SCALA_VERSIONS, False),
}

LANG_CARRIED = {
    "go": {
        Label("@rules_go//go/config:pure"): True,
        Label("@rules_go//go/config:race"): True,
        Label("@rules_go//go/private:bootstrap_nogo"): True,
        Label("@rules_go//go/private/rules:original_pure"): "false",
        Label("@rules_go//go/private/rules:original_race"): "false",
        Label("@rules_go//go/private/rules:pure_attribute"): "on",
    },
    "python": {
        Label("@rules_py//py/private/interpreter:python_version"): _other_than(PYTHON_VERSION, ["3.12", "3.13"]),
        Label("@rules_py//uv/private/constraints/dep_group:baseline"): "dev",
        Label("@rules_py//uv/private/constraints/dep_group:dep_group"): "dev",
    },
    "rust": {
        Label("//rust/private/quality:shipped_clippy_flags"): [],
        Label("@rules_rust//rust/private:bootstrap_setting"): True,
        Label("@rules_rust//rust/settings:clippy.toml"): str(Label("//cli:clippy.toml")),
        Label("@rules_rust//rust/settings:clippy_flag"): ["-Dwarnings"],
        Label("@rules_rust//rust/settings:clippy_output_diagnostics"): True,
        Label("@rules_rust//rust/settings:extra_rustc_flags"): ["--deny=warnings"],
        Label("@rules_rust//rust/settings:nested_clippy_configs"): str(Label("//cli:clippy.toml")),
        Label("@rules_rust//rust/settings:pipelined_compilation"): True,
        Label("@rules_rust//rust/settings:rustc_output_diagnostics"): False,
        Label("@rules_rust//rust/settings:toolchain_linker_wrapper"): str(Label("@rules_rust//rust/settings:no_toolchain_linker_wrapper")),
        Label("//rust/private/quality:cross_lint"): True,
        Label("//rust/private/toolchain:test_browser"): "chrome",
    },
    "scala": runtime_reset_scala(SCALA_VERSION, SCALA_VERSIONS, True),
}

RUNTIME_RESET_SETTINGS = {
    Label("//config:" + name): str(tool_flag_default(name))
    for name in TOOL_DEFAULTS
} | {
    Label("//config:" + name): str(config_flag_default(name))
    for name in CONFIG_FLAG_DEFAULTS
} | {
    "extra_toolchains": [],
    Label("//config:buf_breaking_against"): str(Label("//config:buf_breaking_none")),
    Label("//config:target_toolchains"): [],
    Label("//config:workspace"): str(Label("@dx_workspace//:policy")),
    Label("//cuda:gpu_compute_capability"): "",
    Label("//cuda:gpu_driver"): "",
    Label("//cuda/private/settings:static_runtime"): False,
    Label("//d/private/settings:bootstrap"): False,
    Label("//fortran:kcov"): False,
    Label("//haskell/private/toolchain:ghc_mingw"): False,
    Label("//julia/private/settings:stock"): False,
    Label("//ocaml/private/toolchain:emitter"): "vm",
    Label("//dart/private/toolchain:analysis_summaries"): True,
    Label("//dart/private/toolchain:track_creation_locations"): False,
    Label("//dart/private/toolchain:import_check"): True,
    Label("//flutter/private/toolchain:profile"): False,
    Label("//zig:kcov"): False,
    Label("//zig/private/toolchain:mode"): "auto",
} | runtime_reset_langs(LANG_RESET, SETTINGS_OFF)

RUNTIME_RESET_CARRIED = {
    Label("//config:" + name): str(_other_than(tool_flag_default(name), [Label("//config:off_tool"), shipped_tool(name)]))
    for name in TOOL_DEFAULTS
} | {
    Label("//config:" + name): str(_other_than(config_flag_default(name), [Label("//config:no_config"), Label("//config:default_workspace_policy")]))
    for name in CONFIG_FLAG_DEFAULTS
} | {
    "extra_toolchains": [str(Label("//msix/tests:fake_toolchain"))],
    Label("//config:buf_breaking_against"): str(Label("//core/quality/tests/fixtures/buf_breaking:base.binpb")),
    Label("//config:target_toolchains"): [str(Label("//msix/tests:fake_toolchain"))],
    Label("//config:workspace"): str(Label("//config:default_workspace_policy")),
    Label("//cuda:gpu_compute_capability"): "12.0",
    Label("//cuda:gpu_driver"): "13.4",
    Label("//cuda/private/settings:static_runtime"): True,
    Label("//d/private/settings:bootstrap"): True,
    Label("//fortran:kcov"): True,
    Label("//haskell/private/toolchain:ghc_mingw"): True,
    Label("//julia/private/settings:stock"): True,
    Label("//ocaml/private/toolchain:emitter"): "sys",
    Label("//dart/private/toolchain:analysis_summaries"): False,
    Label("//dart/private/toolchain:track_creation_locations"): True,
    Label("//dart/private/toolchain:import_check"): False,
    Label("//flutter/private/toolchain:profile"): True,
    Label("//zig:kcov"): True,
    Label("//zig/private/toolchain:mode"): "release_fast",
} | runtime_reset_langs(LANG_CARRIED, SETTINGS_OFF)
