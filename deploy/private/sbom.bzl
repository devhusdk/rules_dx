"""The automatic <name>.sbom of whatever can be deployed."""

load("@package_metadata//providers:package_metadata_info.bzl", "PackageMetadataInfo")
load("//core:outputs.bzl", "dx_output_tags", "dx_pick_kwargs")

visibility(["//core", "//deploy/private/sbom_demo", "//ocaml/private", "//rust/tests", "//typescript/private"])

DxSbomInfo = provider(
    doc = "The packages in one target's dependency closure.",
    fields = {
        "files": "depset of File: the metadata files and the files they name.",
        "labeled": "depset of strings: external repositories with a labeled target.",
        "metadata": "depset of File: one package metadata document per package.",
        "own": "depset of File: the target's own metadata documents.",
        "seen": "depset of strings: external repositories the closure reaches.",
    },
)

DxSbomFileInfo = provider(
    doc = "The SPDX document a <name>.sbom target wrote.",
    fields = {"file": "File: the .spdx.json document."},
)

_NOT_SHIPPED_REPOS = ["", "bazel_tools"]

_EDGES = [
    "actual",
    "app",
    "base",
    "binary",
    "cdeps",
    "contents",
    "crate",
    "data",
    "deps",
    "dynamic_deps",
    "embed",
    "gems",
    "image",
    "images",
    "layers",
    "libs",
    "mappings",
    "members",
    "native",
    "package",
    "proc_macro_deps",
    "runtime",
    "runtime_deps",
    "src",
    "srcs",
    "stage",
    "tars",
    "target_actual",
    "upstream",
    "venv",
]

_METADATA_ATTRS = ["package_metadata", "applicable_licenses"]

def _external(label):
    return [] if label.repo_name in _NOT_SHIPPED_REPOS else [label.repo_name]

def _targets(value):
    if type(value) == "list":
        return [item for item in value if type(item) == "Target"]
    if type(value) == "dict":
        return [item for item in value.keys() + value.values() if type(item) == "Target"]
    return [value] if type(value) == "Target" else []

def _ships_source(label, ctx):
    for attr in dir(ctx.rule.files):
        if attr.startswith("_"):
            continue
        for file in getattr(ctx.rule.files, attr):
            if file.is_source and file.owner and file.owner.repo_name == label.repo_name:
                return True
    return False

def _sbom_aspect_impl(target, ctx):
    declared = {}
    for attr in _METADATA_ATTRS:
        for holder in _targets(getattr(ctx.rule.attr, attr, [])):
            if PackageMetadataInfo in holder:
                declared[holder[PackageMetadataInfo].metadata] = holder[PackageMetadataInfo].files
    own = [depset(declared.keys())]
    metadata = [depset(declared.keys())]
    files = declared.values()
    seen = [depset(_external(target.label) if _ships_source(target.label, ctx) else [])]
    labeled = [depset(_external(target.label) if declared else [])]
    ships_own_files = declared and _external(target.label)
    for attr in _EDGES:
        for dep in _targets(getattr(ctx.rule.attr, attr, [])):
            if DxSbomInfo not in dep:
                if not ships_own_files:
                    seen.append(depset(_external(dep.label)))
                continue
            info = dep[DxSbomInfo]
            files.append(info.files)
            metadata.append(info.metadata)
            seen.append(info.seen)
            labeled.append(info.labeled)
            if attr in ("upstream", "actual"):
                own.append(info.own)
    return [DxSbomInfo(
        files = depset(transitive = files),
        labeled = depset(transitive = labeled),
        metadata = depset(transitive = metadata),
        own = depset(transitive = own),
        seen = depset(transitive = seen),
    )]

dx_sbom_aspect = aspect(
    implementation = _sbom_aspect_impl,
    attr_aspects = _EDGES,
    apply_to_generating_rules = True,
    doc = "Collects the package metadata of an artifact and its dependencies.",
)

def _artifact_lines(file):
    return [file.short_path.removeprefix("../"), file.path]

def _dx_sbom_impl(ctx):
    infos = [target[DxSbomInfo] for target in ctx.attr.artifacts if DxSbomInfo in target]
    own = {file: None for info in infos for file in info.own.to_list()}
    metadata = [
        file
        for file in depset(transitive = [info.metadata for info in infos]).to_list()
        if file not in own
    ]
    labeled = {repo: None for info in infos for repo in info.labeled.to_list()}
    unlabeled = sorted([
        repo
        for repo in depset(transitive = [info.seen for info in infos]).to_list()
        if repo not in labeled
    ])
    packages = ctx.actions.declare_file(ctx.label.name + "/packages")
    content = ctx.actions.args()
    content.set_param_file_format("multiline")
    content.add_all(metadata, format_each = "metadata %s")
    content.add_all(unlabeled, format_each = "unlabeled %s")
    ctx.actions.write(output = packages, content = content)
    artifacts = depset(transitive = [target[DefaultInfo].files for target in ctx.attr.artifacts])
    listing = ctx.actions.declare_file(ctx.label.name + "/artifacts")
    listed = ctx.actions.args()
    listed.set_param_file_format("multiline")
    listed.add_all(artifacts, map_each = _artifact_lines)
    ctx.actions.write(output = listing, content = listed)
    out = ctx.actions.declare_file("%s/%s.spdx.json" % (ctx.label.name, ctx.attr.package_name))
    args = ctx.actions.args()
    args.add_all(["release_tool", "spdx"])
    args.add(listing, format = "@%s")
    args.add_all([out, ctx.attr.package_name, ctx.attr.supplier])
    args.add(packages, format = "--packages=%s")
    args.add_all(ctx.files._licenses, format_each = "--licenses=%s")
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [args],
        inputs = depset([listing, packages], transitive = [artifacts, depset(ctx.files._licenses)] + [info.files for info in infos]),
        outputs = [out],
        mnemonic = "DxSbom",
        progress_message = "Writing SPDX SBOM " + out.short_path,
    )
    return [DefaultInfo(files = depset([out])), DxSbomFileInfo(file = out)]

_sbom = rule(
    implementation = _dx_sbom_impl,
    doc = "Writes <package_name>.spdx.json, which lists the packages `artifacts` depend on.",
    attrs = {
        "artifacts": attr.label_list(
            mandatory = True,
            allow_empty = False,
            allow_files = True,
            aspects = [dx_sbom_aspect],
            doc = "The files the SBOM describes.",
        ),
        "package_name": attr.string(mandatory = True, doc = "Name of the described package."),
        "supplier": attr.string(default = "NOASSERTION", doc = "Organization that ships the package."),
        "_licenses": attr.label(
            default = Label("@dx_workspace//:license_inventory"),
            allow_files = True,
        ),
        "_dx": attr.label(
            default = Label("@dx_prebuilt//dx:release_tool"),
            executable = True,
            cfg = "exec",
        ),
    },
)

def deploy_sbom(name, artifacts, tags):
    """Returns the label of the deploy's automatic SBOM, or None when it ships no files or is tagged no-sbom."""
    return ":" + name + ".sbom" if artifacts and dx_output_tags("sbom", tags) != None else None

def dx_sbom(name, artifacts, kwargs, options = None, visibility = None):
    """Declares <name>.sbom for `artifacts`, from the kwargs its user gave. Only a build or deploy that needs it does the work."""
    where = " (in " + native.package_name() + ":" + name + ")"
    options = options or {}
    if type(options) != "dict":
        fail("sbom takes a dict of options, such as {\"supplier\": \"Example Org\"}, got %r%s" % (options, where))
    known = ["package_name", "supplier"]
    for option in options:
        if option not in known:
            fail("sbom has no option %r; use %s%s" % (option, ", ".join(sorted(known)), where))
    if not deploy_sbom(name, artifacts, kwargs.get("tags")):
        if options:
            fail("sbom options are set, but there is no SBOM: the target ships no files or is tagged no-sbom%s" % where)
        return
    _sbom(
        name = name + ".sbom",
        artifacts = artifacts,
        tags = dx_output_tags("sbom", kwargs.get("tags")),
        visibility = visibility,
        **({"package_name": name} | options | dx_pick_kwargs(kwargs, ("target_compatible_with", "testonly"))),
    )
