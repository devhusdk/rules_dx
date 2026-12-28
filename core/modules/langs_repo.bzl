"""The @dx_langs repository, which holds what Starlark and the generators read from every lang.json."""

load(":lang_data.bzl", "cc_bzl", "core_families_error", "langs_bzl", "lock_files", "lock_registry", "lock_registry_error", "names_error", "platform_table_bzl", "with_defaults")

visibility("private")

def _read(rctx, labels):
    """Returns the manifests, defaults filled in, keyed by language directory."""
    return {label.package: with_defaults(json.decode(rctx.read(label))) for label in labels}

def _langs_repo_impl(rctx):
    languages = _read(rctx, rctx.attr.languages)
    non_languages = _read(rctx, rctx.attr.non_languages)
    core = json.decode(rctx.read(rctx.attr.core_aspects))
    error = names_error(languages) or names_error(non_languages) or core_families_error(core) or lock_registry_error(languages)
    if error:
        fail(error)
    files = {
        "cc.bzl": cc_bzl(languages),
        "langs.bzl": langs_bzl(languages, core, non_languages),
        "languages.json": json.encode(languages),
        "lock_files.json": json.encode(lock_files(languages)),
        "lock_registry.json": json.encode_indent(lock_registry(languages, ["declares", "ecosystem", "extension", "hub", "imports", "lock", "manifest", "resolver", "tag"]).values(), indent = "  "),
        "platform_table.bzl": platform_table_bzl(json.decode(rctx.read(rctx.attr.platforms))),
    }
    for name, text in files.items():
        rctx.file(name, text, executable = False)
    rctx.file("BUILD.bazel", "exports_files({})\n".format(json.encode(files.keys())), executable = False)
    return rctx.repo_metadata(reproducible = True)

langs_repo = repository_rule(
    implementation = _langs_repo_impl,
    attrs = {
        "core_aspects": attr.label(doc = "The core_aspects.json file.", mandatory = True),
        "languages": attr.label_list(doc = "The lang.json of each language.", mandatory = True),
        "non_languages": attr.label_list(doc = "The lang.json of each directory that is no language.", mandatory = True),
        "platforms": attr.label(doc = "The platforms.json file.", mandatory = True),
    },
    doc = "Writes langs.bzl, cc.bzl and platform_table.bzl for Starlark, languages.json, the lang.json files with their defaults, for the generators, and lock_files.json and lock_registry.json for programs.",
)
