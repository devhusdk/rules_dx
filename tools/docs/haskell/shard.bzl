"""Haskell API reference shards from the pinned GHC bindist's haddock Hoogle text."""

load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest_row")

visibility(["//tools/docs/haskell"])

HASKELL_TOOLCHAIN = "@rules_haskell//haskell:toolchain"

def haskell_shard_action(ctx, info, package, config, stem, extract_tool):
    """Runs `haddock --hoogle` over a Haskell library's own sources and extracts its DocIr shard."""
    toolchain = ctx.toolchains[HASKELL_TOOLCHAIN]
    own = info.source_files
    manifest = ctx.actions.declare_file(stem + ".srcs.tsv")
    lines = ctx.actions.args()
    lines.set_param_file_format("multiline")
    lines.add_all(own, map_each = srcs_manifest_row)
    ctx.actions.write(manifest, lines)

    css = ctx.actions.declare_file(stem + ".haddock.css")
    ctx.actions.write(css, "")
    hoogle = ctx.actions.declare_directory(stem + ".hoogle")
    args = ctx.actions.args()
    args.add("--package-name=" + package)
    args.add("--hoogle")
    args.add("-o", hoogle.path)
    args.add("-v0")
    args.add("--css", css)
    for flag in info.compile_flags:
        args.add_all(["--optghc", flag])
    args.add_all(own)
    args.add_all(toolchain.haddock_flags)

    env = {
        "LANG": toolchain.locale,
        "RULES_HASKELL_DOCDIR_PATH": toolchain.docdir_path,
        "RULES_HASKELL_GHC_PATH": toolchain.tools.ghc.path,
        "RULES_HASKELL_GHC_PKG_PATH": toolchain.tools.ghc_pkg.path,
        "RULES_HASKELL_LIBDIR_PATH": toolchain.libdir_path,
        "TEMP": hoogle.path,
        "TMP": hoogle.path,
        "TMPDIR": hoogle.path,
    }
    if toolchain.locale_archive != None:
        env["LOCALE_ARCHIVE"] = toolchain.locale_archive.path
    ctx.actions.run(
        executable = toolchain.tools.haddock,
        arguments = [args],
        inputs = depset([css], transitive = [
            own,
            info.package_databases,
            info.interface_dirs,
            info.boot_files,
            info.extra_source_files,
            info.hs_libraries,
            depset([toolchain.tools.ghc_pkg, toolchain.tools.haddock]),
            depset(toolchain.bindir),
            depset(toolchain.docdir),
            depset(toolchain.libdir),
            depset([toolchain.locale_archive] if toolchain.locale_archive != None else []),
        ]),
        outputs = [hoogle],
        env = env,
        mnemonic = "DxDocsHaddock",
        toolchain = HASKELL_TOOLCHAIN,
        progress_message = "Reading Haskell API docs for %{label}",
        use_default_shell_env = False,
    )

    flags = [
        ("--hoogle", hoogle.path),
        ("--sources", manifest),
        ("--package", package),
    ] + ([("--config", config)] if config else [])
    shard = extract_shard_action(ctx, extract_tool, stem, "haskell_extract", "Haskell", flags, depset([hoogle, manifest], transitive = [own]))
    return struct(groups = {"hoogle": depset([hoogle]), "srcs_manifest": depset([manifest])}, shard = shard)
