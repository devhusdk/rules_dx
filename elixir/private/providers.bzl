"""Providers of the Elixir rules and the Elixir toolchain."""

visibility(["//elixir/private/toolchain"])

ElixirInfo = provider(
    doc = "One relocatable Elixir installation.",
    fields = {
        "version_file": "The file at the root of the Elixir tree.",
        "tree": "depset of every file of the Elixir tree.",
        "launch_root": "Tree artifact copy of the bin and lib directories, which launchers name as one runfiles key.",
        "release_dir": "Always None.",
        "elixir_home": "Always None.",
    },
)
