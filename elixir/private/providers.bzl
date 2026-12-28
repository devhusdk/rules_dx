"""Providers of the Elixir rules and the Elixir toolchain."""

visibility(["//elixir/private/toolchain"])

ElixirInfo = provider(
    doc = "One relocatable Elixir installation.",
    fields = {
        "version_file": "The file at the root of the Elixir tree.",
        "tree": "depset of every file of the Elixir tree.",
        "launch_root": "Tree artifact copy of the bin and lib directories, which launchers name as one runfiles key.",
    },
)

ElixirRunInfo = provider(
    doc = "How one elixir_app starts outside tests.",
    fields = {
        "configs": "A struct of env and entry File per Mix configuration to load, dependencies first.",
        "env": "The Mix environment the application is compiled for.",
        "files": "depset of the files those configurations read.",
    },
)

ElixirTestInfo = provider(
    doc = "How tests use one application whose compile or run time reads a Mix configuration.",
    fields = {
        "app": "The application compiled for tests, as a dict of its ErlangAppInfo and DefaultInfo.",
        "configs": "A struct of env and entry File per Mix configuration to load, dependencies first.",
        "files": "depset of the files those configurations read.",
    },
)
