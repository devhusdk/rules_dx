"""PowerShell API reference shards parsed by the pinned pwsh runtime."""

load("//core:rlocation.bzl", "repo_relative_path")
load("//tools/docs/ir:shard.bzl", "extract_shard_action")

visibility(["//tools/docs/powershell"])

def powershell_shard_action(ctx, files, manifest, package, config, stem, pwsh, script, extract_tool):
    """Parses a PowerShell module and extracts its DocIr shard."""
    srcs_manifest = ctx.actions.declare_file(stem + ".srcs.tsv")
    ctx.actions.write(
        output = srcs_manifest,
        content = "".join([f.path + "\t" + repo_relative_path(f.short_path) + "\n" for f in files]),
    )
    api_json = ctx.actions.declare_file(stem + ".api.json")
    arguments = [
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-File",
        script.path,
        "-Sources",
        srcs_manifest.path,
        "-Out",
        api_json.path,
    ]
    inputs = files + [srcs_manifest, script]
    if manifest:
        arguments.extend(["-Manifest", manifest.path, "-ManifestRel", repo_relative_path(manifest.short_path)])
        inputs.append(manifest)
    ctx.actions.run(
        executable = pwsh.pwsh,
        arguments = arguments,
        inputs = depset(inputs),
        tools = pwsh.all_files,
        outputs = [api_json],
        mnemonic = "DxDocsPowershellApi",
        progress_message = "Parsing PowerShell API of %{label}",
        use_default_shell_env = False,
        env = {
            "POWERSHELL_TELEMETRY_OPTOUT": "1",
            "POWERSHELL_UPDATECHECK": "Off",
        },
    )

    flags = [
        ("--api", api_json),
        ("--package", package),
    ] + ([("--config", config)] if config else [])
    shard = extract_shard_action(ctx, extract_tool, stem, "powershell_extract", "PowerShell", flags, [api_json])
    return struct(groups = {"api_json": depset([api_json]), "srcs_manifest": depset([srcs_manifest])}, shard = shard)
