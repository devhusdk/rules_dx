"""The `rust` module extension: the Rust toolchains a build can use."""

load("@rules_rs//rs/toolchains:module_extension.bzl", "toolchains_impl")
load("//core:module_tags.bzl", "only_tag", "unique_tags")
load("//core:repo.bzl", "hub_repo")
load("//core/modules:versions.bzl", "RUST_EDITION")

visibility("//rust")

_DEFAULT = "default"

_HUB = """load("@rules_dx//rust/private/toolchain:hub.bzl", "toolchain_hub")

toolchain_hub(
    name = "rust_toolchain",
    default = {default},
    versions = {versions},
)
"""

def _repo_name(name):
    return name + "_rust_toolchains"

def _upstream_tag(tag):
    return struct(
        name = _repo_name(tag.name),
        version = tag.version,
        use_rust_redist = True,
        rustfmt_version = tag.rustfmt_version,
        rust_analyzer_version = tag.rust_analyzer_version,
        edition = tag.edition,
        extra_rustc_flags = tag.extra_rustc_flags,
        extra_exec_rustc_flags = tag.extra_exec_rustc_flags,
    )

def _rust_impl(mctx):
    tags = {tag.name: tag for module in mctx.modules if module.name == "rules_dx" for tag in module.tags.toolchain}
    tags |= {tag.name: tag for tag in unique_tags(mctx.modules, "rust", "toolchain", lambda tag: tag.name)}
    chosen = only_tag(mctx.modules, "rust", "use_toolchain")
    if chosen and chosen.name not in tags:
        fail("rust.use_toolchain names no toolchain the root module declares; the declared toolchains are", ", ".join(sorted(tags)), "; found", chosen)
    hub_repo(
        name = "rust_toolchains",
        files = {
            "BUILD.bazel": _HUB.format(
                default = repr(chosen.name if chosen else _DEFAULT),
                versions = repr({name: tag.version for name, tag in tags.items()}),
            ),
        },
    )
    return toolchains_impl(struct(
        download = mctx.download,
        extension_metadata = lambda facts, **_: mctx.extension_metadata(reproducible = True, facts = facts),
        facts = mctx.facts,
        getenv = mctx.getenv,
        is_dev_dependency = lambda _: False,
        modules = [struct(
            is_root = True,
            name = "rules_dx",
            tags = struct(
                experimental_miri = [],
                host_cargo = [],
                toolchain = [_upstream_tag(tag) for tag in tags.values()],
            ),
        )],
        os = mctx.os,
        read = mctx.read,
    ))

rust = module_extension(
    implementation = _rust_impl,
    tag_classes = {
        "toolchain": tag_class(
            doc = "A Rust version a build can use.",
            attrs = {
                "edition": attr.string(default = RUST_EDITION, doc = "The edition of targets that set none."),
                "extra_exec_rustc_flags": attr.string_list_dict(doc = "Flags for rustc when it builds tools, by the triple they run on."),
                "extra_rustc_flags": attr.string_list_dict(doc = "Flags for rustc, by target triple."),
                "name": attr.string(default = _DEFAULT, doc = "The name `use_toolchain` and `--@rules_dx//rust:toolchain` take."),
                "rust_analyzer_version": attr.string(doc = "The version of rust-analyzer; `version` when unset."),
                "rustfmt_version": attr.string(doc = "The version of rustfmt; `version` when unset."),
                "version": attr.string(mandatory = True, doc = "A release such as `1.99.1`, or `nightly/2026-12-01`."),
            },
        ),
        "use_toolchain": tag_class(
            doc = "The toolchain a build uses when no flag names one.",
            attrs = {
                "name": attr.string(mandatory = True, doc = "The name of a `toolchain` tag."),
            },
        ),
    },
)
