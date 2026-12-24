"""The Rust crate macro shared by the schema codegen rules of thrift, capnproto and flatbuffers."""

load("@rules_rust//rust:defs.bzl", "rust_library")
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
        "crate_name": "string: the crate name dependents import.",
        "library": "string: label of the schema library the crate was generated from.",
        "schemas": "dict[string, string]: Rust path of the crate that owns each schema of the library and its dependencies, by the import path of the schema.",
    },
)

SCHEMA_RUST_ATTRS = {
    "crate_deps": attr.label_list(
        providers = [SchemaRustCrateInfo],
        doc = "NAME_generated targets of the Rust library of every direct dep of library.",
    ),
    "crate_name": attr.string(mandatory = True, doc = "Name of the crate the sources are compiled into."),
}

def schema_rust_crates(ctx, rule, info):
    """Returns the SchemaRustCrateInfo of each of crate_deps and fails when a direct dep of the library has none."""
    crates = {dep[SchemaRustCrateInfo].library: dep[SchemaRustCrateInfo] for dep in ctx.attr.crate_deps}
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
    return "#[doc(hidden)]\npub mod __crates {\n" + "".join(["    pub use ::" + crate.crate_name + ";\n" for crate in crates]) + "}\n"

def schema_rust_crate_info(ctx, modules, reexported = []):
    """Returns the SchemaRustCrateInfo of a crate that owns modules and has the schema_rust_reexports of reexported."""
    root = "::" + ctx.attr.crate_name
    schemas = {}
    for crate in reexported:
        schemas = {path: root + "::__crates" + owner for path, owner in crate.schemas.items()} | schemas
    return SchemaRustCrateInfo(
        crate_name = ctx.attr.crate_name,
        library = str(ctx.attr.library.label),
        schemas = schemas | {path: root for path in modules},
    )

def schema_rust_library(srcs_rule, runtime, name, library, crate_name, deps, codegen_path, kwargs, srcs_attrs = {}):
    """Declares NAME_generated, the crate sources srcs_rule generates from library with srcs_attrs, and the rust_library compiling them against runtime and deps, the Rust libraries of the deps of library."""
    generated = name + "_generated"
    crate = (crate_name or name).replace("-", "_")
    srcs_rule(
        name = generated,
        crate_deps = [str(native.package_relative_label(dep)) + "_generated" for dep in deps or []],
        crate_name = crate,
        library = library,
        codegen_path = codegen_path,
        tags = kwargs.get("tags"),
        testonly = kwargs.get("testonly"),
        visibility = kwargs.get("visibility"),
        **srcs_attrs
    )
    rust_library(**({
        "crate_name": crate,
        "crate_root": None,
        "edition": "2021",
        "rustc_flags": ["--cap-lints=allow"],
    } | kwargs | {
        "deps": [runtime] + (deps or []),
        "name": name,
        "srcs": [":" + generated] + kwargs.get("srcs", []),
    }))
