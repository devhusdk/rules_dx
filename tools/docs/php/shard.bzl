"""PHP API reference shards parsed by the pinned phpDocumentor on the registered PHP toolchain."""

load("@dx_pins_data//:pins_data.bzl", "PINS")
load("//php/private/toolchain:php.bzl", "EXEC_TOOLCHAIN_TYPE")
load("//tools/docs/ir:shard.bzl", "extract_shard_action", "scratch_path", "srcs_manifest")

visibility(["//tools/docs/php"])

def php_shard_action(ctx, own, package, stem, phar, driver, extract_tool):
    """Runs phpDocumentor and the extractor for one PHP library."""
    own = sorted(own, key = lambda f: f.path)
    manifest = srcs_manifest(ctx, stem, own)

    php = ctx.toolchains[EXEC_TOOLCHAIN_TYPE].php
    php_json = ctx.actions.declare_file(stem + ".php.json")
    args = ctx.actions.args()
    args.add("-n")
    args.add("-d", "memory_limit=2G")
    args.add("-d", "display_errors=stderr")
    args.add("-d", "error_reporting=8191")
    args.add(driver)
    args.add("--phar", phar)
    args.add("--tool-version", PINS["dx_php"]["tools"]["phpdocumentor"]["version"])
    args.add("--own", manifest)
    args.add("--scratch", scratch_path(php_json, stem, ".php_home"))
    args.add("--out", php_json)
    ctx.actions.run(
        executable = php.interpreter,
        arguments = [args],
        inputs = depset(own + [manifest, driver, phar]),
        tools = php.files,
        outputs = [php_json],
        mnemonic = "DxDocsPhpDocumentor",
        toolchain = EXEC_TOOLCHAIN_TYPE,
        progress_message = "Reading PHP API docs for %{label}",
        use_default_shell_env = False,
        env = {"LANG": "C.UTF-8", "LC_ALL": "C.UTF-8", "TZ": "UTC"},
    )

    shard = extract_shard_action(ctx, extract_tool, stem, "php_extract", "PHP", [("--json", php_json), ("--package", package)], [php_json])
    return struct(groups = {"php_json": depset([php_json]), "srcs_manifest": depset([manifest])}, shard = shard)
