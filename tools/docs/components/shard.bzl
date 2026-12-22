"""Component API reference shard action, free of any JavaScript rule set."""

load("//core/modules:versions.bzl", "ASTRO_COMPILER_VERSION", "MDX_VERSION", "SVELTE2TSX_VERSION", "SVELTE_VERSION", "TYPESCRIPT_VERSION", "VUE_COMPONENT_META_VERSION")
load("//tools/docs/ir:shard.bzl", "extract_shard_action")

visibility("private")

_META_SCHEMA = "dx-component-meta/1"

COMPONENT_LANGUAGES = {
    "astro": struct(extension = "astro", framework = "astro", mnemonic = "DxAstroComponentMeta", tools = "astro-compiler=" + ASTRO_COMPILER_VERSION),
    "mdx": struct(extension = "mdx", framework = None, mnemonic = "DxMdxComponentMeta", tools = "mdx=" + MDX_VERSION),
    "svelte": struct(extension = "svelte", framework = "svelte", mnemonic = "DxSvelteComponentMeta", tools = "svelte2tsx=" + SVELTE2TSX_VERSION + ";svelte=" + SVELTE_VERSION),
    "vue": struct(extension = "vue", framework = "vue", mnemonic = "DxVueComponentMeta", tools = "vue-component-meta=" + VUE_COMPONENT_META_VERSION),
}

def component_config(language, tsconfig, entry_points):
    """Returns the configuration identity recorded on every symbol of one project."""
    return "tsconfig=" + tsconfig + ";entry=" + ",".join(entry_points) + ";meta-json=" + _META_SCHEMA + ";" + COMPONENT_LANGUAGES[language].tools + ";typescript=" + TYPESCRIPT_VERSION

def component_shard_action(ctx, extract, stem, meta, language, package, source_prefix, config):
    """Converts one dx-component-meta/1 JSON into the DocIr shard it returns."""
    return extract_shard_action(ctx, extract, stem, "component_extract", "component", [("--meta", meta), ("--language", language), ("--package", package), ("--source-prefix", source_prefix), ("--config", config)], [meta])
