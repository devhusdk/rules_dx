"""Kubernetes manifest ownership and schema staging for dx lint."""

load("//core:wrapper.bzl", "SCHEMAS_ATTRS", "dx_quality_sources")
load("//core/quality:native_config.bzl", "DxNativeConfigInfo")

visibility(["//kubernetes"])

def _version_error(version):
    parts = version.split(".")
    if len(parts) != 3:
        return "kubernetes_version '" + version + "' must look like X.Y.Z"
    for part in parts:
        if part == "" or not part.isdigit():
            return "kubernetes_version '" + version + "' must look like X.Y.Z"
    return ""

def _kubernetes_library_impl(ctx):
    return [
        DefaultInfo(files = depset(
            ctx.files.srcs,
            transitive = [dep[DefaultInfo].files for dep in ctx.attr.deps],
        )),
        dx_quality_sources(ctx.files.srcs, [("kubernetes", ["yaml", "yml", "json"])], str(ctx.label)),
    ]

kubernetes_library = rule(
    implementation = _kubernetes_library_impl,
    doc = "Owns the Kubernetes manifests of one package for dx lint (kubeconform).",
    attrs = SCHEMAS_ATTRS | {
        "srcs": attr.label_list(
            allow_files = [".yaml", ".yml", ".json"],
            doc = "Kubernetes manifest files of this package; every document needs apiVersion and kind.",
        ),
        "deps": attr.label_list(providers = [DefaultInfo], doc = "Other manifest libraries this package depends on."),
    },
)

def _lowercase_error(what, basename):
    """kubeconform lowercases the kind in schema paths, so a capital letter matches only on case-insensitive filesystems."""
    if basename != basename.lower():
        return what + " '" + basename + "' must be lowercase; kubeconform looks schemas up by lowercased kind"
    return ""

def _crd_name_error(basename):
    case_error = _lowercase_error("CRD schema", basename)
    if case_error != "":
        return case_error
    stem = basename[:-len(".json")] if basename.endswith(".json") else ""
    if stem == "" or "_" not in stem:
        return "CRD schema '" + basename + "' must be named <kind>_<version>.json"
    kind, version = stem.rsplit("_", 1)
    if kind == "" or version == "":
        return "CRD schema '" + basename + "' must be named <kind>_<version>.json"
    return ""

def _kubernetes_schemas_impl(ctx):
    version_error = _version_error(ctx.attr.kubernetes_version)
    if version_error != "":
        fail("kubernetes_schemas " + str(ctx.label) + ": " + version_error)
    root = ctx.label.name + ".kubeconform"
    links = []
    seen = {}
    for f in ctx.files.schemas:
        case_error = _lowercase_error("schema", f.basename)
        if case_error != "":
            fail("kubernetes_schemas " + str(ctx.label) + ": " + case_error)
        if f.basename in seen:
            fail("kubernetes_schemas " + str(ctx.label) + ": duplicate schema basename '" + f.basename + "'")
        seen[f.basename] = True
        link = ctx.actions.declare_file(root + "/core/" + f.basename)
        ctx.actions.symlink(output = link, target_file = f)
        links.append(link)
    seen_crd = {}
    for f, group in ctx.attr.crd_schemas.items():
        files = f.files.to_list()
        if len(files) != 1:
            fail("kubernetes_schemas " + str(ctx.label) + ": CRD schema " + str(f.label) + " must be exactly one file, got " + str(len(files)))
        file = files[0]
        error = _crd_name_error(file.basename)
        if error != "":
            fail("kubernetes_schemas " + str(ctx.label) + ": " + error)
        if group == "" or "/" in group:
            fail("kubernetes_schemas " + str(ctx.label) + ": CRD API group '" + group + "' must be a non-empty group name")
        key = group + "/" + file.basename
        if key in seen_crd:
            fail("kubernetes_schemas " + str(ctx.label) + ": duplicate CRD schema '" + key + "'")
        seen_crd[key] = True
        link = ctx.actions.declare_file(root + "/crd/" + group + "/" + file.basename)
        ctx.actions.symlink(output = link, target_file = file)
        links.append(link)
    config = ctx.actions.declare_file(ctx.label.name + ".kubeconform.json")
    ctx.actions.write(config, json.encode({
        "core_dir": root + "/core",
        "crd_dir": root + "/crd",
        "kubernetes_version": ctx.attr.kubernetes_version,
        "skip_kinds": sorted(ctx.attr.skip_kinds),
    }) + "\n")
    closure = depset([config] + links)
    return [
        DefaultInfo(files = closure),
        DxNativeConfigInfo(
            closure = closure,
            config = config,
            nested = [],
            packages = [],
            tool_id = "kubeconform",
        ),
    ]

kubernetes_schemas = rule(
    implementation = _kubernetes_schemas_impl,
    doc = "Stages offline JSON schemas and the kubeconform settings for dx lint.",
    attrs = {
        "crd_schemas": attr.label_keyed_string_dict(
            allow_files = [".json"],
            doc = "CRD schema files named <kind>_<version>.json in lowercase, mapped to their API group.",
            default = {},
        ),
        "kubernetes_version": attr.string(
            mandatory = True,
            doc = "Label for the version the schema files describe, as X.Y.Z; the files decide it.",
        ),
        "schemas": attr.label_list(
            allow_files = [".json"],
            doc = "Core schema files named in lowercase like kubernetes-json-schema, such as deployment-apps-v1.json.",
            default = [],
        ),
        "skip_kinds": attr.string_list(doc = "Resource kinds kubeconform skips.", default = []),
    },
)
