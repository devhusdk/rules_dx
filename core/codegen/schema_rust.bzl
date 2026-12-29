"""The Rust crate macro shared by the schema codegen rules of thrift, capnproto and flatbuffers."""

load("@rules_rust//rust:defs.bzl", "rust_library")
load("@rules_rust//rust:rust_common.bzl", "CrateInfo")
load("//core/testing:providers.bzl", "display_label")

visibility(["//capnproto/private", "//flatbuffers/private", "//thrift/private"])

def schema_rust_module(rule, path, module):
    """Returns module, the Rust module rule generates from the schema at path, and fails when it is not a Rust identifier."""
    if module[:1].isdigit() or not module.replace("_", "a").isalnum():
        fail(rule + ": " + path + " generates module " + module + ", which is not a Rust identifier; rename the schema")
    return module

SchemaRustCrateInfo = provider(
    doc = "The Rust crate generated for one schema library.",
    fields = {
        "library": "string: label of the schema library the crate was generated from.",
        "schemas": "dict[string, string]: Rust path, from the crate, of the crate that owns each schema of the library and its dependencies, by the import path of the schema.",
    },
)

def _schema_rust_aspect_impl(_target, ctx):
    return [src[SchemaRustCrateInfo] for src in getattr(ctx.rule.attr, "srcs", []) if SchemaRustCrateInfo in src][:1]

_schema_rust_aspect = aspect(
    implementation = _schema_rust_aspect_impl,
    required_providers = [CrateInfo],
    doc = "Gives a rust_library the SchemaRustCrateInfo of the generated sources it compiles, and any other crate nothing.",
)

SCHEMA_RUST_ATTRS = {
    "crate_deps": attr.label_keyed_string_dict(
        aspects = [_schema_rust_aspect],
        doc = "deps of the Rust library, with the alias it gives each, or \"\" for the name of the crate. Those without SchemaRustCrateInfo are ordinary crates.",
    ),
}

def schema_rust_crates(ctx, rule, info):
    """Returns struct(name, schemas) for each schema crate of crate_deps, with the Rust paths of the schemas it has, and fails when a direct dep of the library has none or two have one name."""
    crates = {}
    labels = {}
    for dep, alias in ctx.attr.crate_deps.items():
        if SchemaRustCrateInfo not in dep:
            continue
        name = alias or dep[CrateInfo].name
        if name in labels:
            fail(
                rule + " " + display_label(ctx.label) + ": " + display_label(labels[name]) + " and " +
                display_label(dep.label) + " are both crate " + name + "; name one of them in aliases",
            )
        labels[name] = dep.label
        schema_crate = dep[SchemaRustCrateInfo]
        crates[schema_crate.library] = struct(
            name = name,
            schemas = {path: "::" + name + owner for path, owner in schema_crate.schemas.items()},
        )
    for direct in info.direct_deps:
        if direct not in crates:
            fail(
                rule + " " + display_label(ctx.label) + ": " + display_label(ctx.attr.library.label) +
                " depends on " + direct + ", which has no " + rule + " in deps. Rust sees only " +
                "direct dependencies, so add a " + rule + " of " + direct + " to deps",
            )
    return crates.values()

def schema_rust_modules(ctx, rule, info, module):
    """Returns module(import path) of each schema the library owns, by import path, and fails when two are the same."""
    modules = {}
    for entry in info.direct_imports:
        name = module(entry.path)
        if name in modules.values():
            fail(
                rule + " " + display_label(ctx.label) + ": two schemas of " + display_label(ctx.attr.library.label) +
                " generate module " + name + "; rename one or split the library",
            )
        modules[entry.path] = name
    return modules

def schema_rust_includes(info, crates, modules):
    """Returns struct(path, staged, crate) for each schema of the closure that modules lacks, with the Rust path of the crate that owns it."""
    owners = {}
    for crate in crates:
        owners = crate.schemas | owners
    return [
        struct(path = entry.path, staged = entry.staged, crate = owners[entry.path])
        for entry in info.transitive_imports.to_list()
        if entry.path not in modules
    ]

def schema_rust_reexports(crates):
    """Returns the source in the crate root that gives dependents the crates of the transitive includes."""
    if not crates:
        return ""
    return "#[doc(hidden)]\npub mod __crates {\n" + "".join(["    pub use ::" + crate.name + ";\n" for crate in crates]) + "}\n"

def schema_rust_crate_info(ctx, modules, reexported = []):
    """Returns the SchemaRustCrateInfo of a crate that owns modules and has the schema_rust_reexports of reexported."""
    schemas = {}
    for crate in reexported:
        schemas = {path: "::__crates" + owner for path, owner in crate.schemas.items()} | schemas
    return SchemaRustCrateInfo(
        library = str(ctx.attr.library.label),
        schemas = schemas | {path: "" for path in modules},
    )

def _crate_aliases(runtimes, deps, aliases):
    """Returns the alias of each of deps, by label: the one aliases has, a unique one when the target name starts with a digit or is the name of a runtime or an earlier dep, and "" otherwise."""
    given = {str(native.package_relative_label(dep)): alias for dep, alias in aliases.items()}
    labels = [native.package_relative_label(dep) for dep in deps]
    taken = {name: True for name in runtimes.keys() + given.values()}
    result = {}
    for label in labels:
        stem = "".join([c if c.isalnum() else "_" for c in label.name.elems()])
        if stem[0].isdigit():
            stem = "_" + stem
        name = stem
        for i in range(2, len(labels) + len(taken) + 2):
            if name not in taken:
                break
            name = stem + "_" + str(i)
        key = str(label)
        if key in given:
            result[key] = given[key]
            continue
        taken[name] = True
        result[key] = "" if name == stem and not label.name[0].isdigit() else name
    return result

def schema_rust_library(srcs_rule, runtimes, name, library, crate_name, deps, codegen_path, kwargs):
    """Declares NAME_generated, the crate sources srcs_rule generates from library, and the rust_library compiling them against runtimes, by crate name, and deps, which has the Rust libraries of the deps of library and any other crate."""
    if deps != None and type(deps) != "list":
        fail(display_label(native.package_relative_label(name)) + ": deps must be a plain list, not select(), because the macro reads each dep while the package loads")
    generated = name + "_generated"
    aliases = kwargs.get("aliases") or {}
    names = _crate_aliases(runtimes, deps or [], aliases)
    srcs_rule(
        name = generated,
        crate_deps = names,
        library = library,
        codegen_path = codegen_path,
        tags = kwargs.get("tags"),
        target_compatible_with = kwargs.get("target_compatible_with"),
        testonly = kwargs.get("testonly"),
        visibility = kwargs.get("visibility"),
    )
    rust_library(**({
        "crate_name": (crate_name or name).replace("-", "_"),
        "crate_root": None,
        "edition": "2021",
        "rustc_flags": ["--cap-lints=allow"],
    } | kwargs | {
        "aliases": {label: alias for label, alias in names.items() if alias} | {
            dep: alias
            for dep, alias in aliases.items()
            if str(native.package_relative_label(dep)) not in names
        },
        "deps": runtimes.values() + (deps or []),
        "name": name,
        "srcs": [":" + generated] + kwargs.get("srcs", []),
    }))
