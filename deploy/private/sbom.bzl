"""The automatic <name>.sbom of whatever can be deployed."""

load("@rules_rust//rust:defs.bzl", "rust_common")
load("//core:wrapper.bzl", "dx_pick_kwargs", "dx_with_tag")

visibility(["//deploy/private/sbom_demo", "//rust/private", "//rust/tests"])

DxSbomInfo = provider(
    doc = "Inventory lines for the crates in one target's dependency closure.",
    fields = {
        "lines": "depset of strings: package|cargo|version|NOASSERTION||",
        "own": "String: the target's own crate line, or empty.",
    },
)

DxSbomFileInfo = provider(
    doc = "The SPDX document a <name>.sbom target wrote.",
    fields = {"file": "File: the .spdx.json document."},
)

_LOCAL_VERSION = "0.0.0"

_PNPM_LOCK = "pnpm-lock.yaml"

_EDGES = [
    "actual",
    "app",
    "base",
    "binary",
    "cdeps",
    "contents",
    "crate",
    "deps",
    "dynamic_deps",
    "embed",
    "image",
    "images",
    "layers",
    "mappings",
    "proc_macro_deps",
    "runtime",
    "runtime_deps",
    "srcs",
    "stage",
    "tars",
    "upstream",
]

_LOCKS = {"go_mod": "go", "maven_lock": "maven", "pip_lock": "pip", "pnpm_lock": "npm"}

_NO_SBOM_TAG = "no-sbom"

def sbom_crate_line(name, repo):
    """Returns the inventory line for one crate; `repo` is the label's repository name."""
    version = _LOCAL_VERSION
    if repo:
        tail = repo.rsplit("-", 1)
        if len(tail) == 2 and tail[1][:1].isdigit():
            version = tail[1]
    return "|".join([name, "cargo", version, "NOASSERTION", "", ""])

def _sbom_aspect_impl(target, ctx):
    own = ""
    if rust_common.crate_info in target:
        info = target[rust_common.crate_info]
        if not getattr(info, "is_test", False):
            own = sbom_crate_line(info.name, target.label.repo_name)
    transitive = []
    for attr in _EDGES:
        deps = getattr(ctx.rule.attr, attr, [])
        for dep in deps if type(deps) in ("dict", "list") else [deps]:
            if type(dep) == "Target" and DxSbomInfo in dep:
                transitive.append(dep[DxSbomInfo].lines)
                if attr in ("upstream", "actual") and own == "":
                    own = dep[DxSbomInfo].own
    return [DxSbomInfo(own = own, lines = depset([own] if own else [], transitive = transitive))]

dx_sbom_aspect = aspect(
    implementation = _sbom_aspect_impl,
    attr_aspects = _EDGES,
    doc = "Collects the SBOM inventory lines of an artifact and its dependencies.",
)

def _artifact_lines(file):
    return [file.short_path.removeprefix("../"), file.path]

def _dx_sbom_impl(ctx):
    pnpm_lock = ctx.file.pnpm_lock
    if pnpm_lock and pnpm_lock.basename != _PNPM_LOCK:
        fail("%s: pnpm_lock is %s, but sbom reads only %s. Point it at the %s beside package.json; `pnpm import` writes one from a package-lock.json or yarn.lock." % (
            ctx.label,
            pnpm_lock.short_path,
            _PNPM_LOCK,
            _PNPM_LOCK,
        ))
    infos = [target[DxSbomInfo] for target in ctx.attr.artifacts if DxSbomInfo in target]
    own = {info.own: None for info in infos}
    inventory = ctx.actions.declare_file(ctx.label.name + "/inventory")
    ctx.actions.write(
        output = inventory,
        content = "".join([
            line + "\n"
            for line in sorted(depset(transitive = [info.lines for info in infos]).to_list())
            if line not in own
        ]),
    )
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
    args.add_all([out, ctx.attr.package_name, ctx.attr.supplier, inventory])
    locks = []
    for attribute, kind in _LOCKS.items():
        lock = getattr(ctx.file, attribute)
        if lock:
            args.add(lock, format = "--lock=" + kind + ":%s")
            locks.append(lock)
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [args],
        inputs = depset([listing, inventory] + locks, transitive = [artifacts]),
        outputs = [out],
        mnemonic = "DxSbom",
        progress_message = "Writing SPDX SBOM " + out.short_path,
    )
    return [DefaultInfo(files = depset([out])), DxSbomFileInfo(file = out)]

_sbom = rule(
    implementation = _dx_sbom_impl,
    doc = "Writes <package_name>.spdx.json, which lists the Rust crates `artifacts` depend on and the packages of the lock files.",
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
        "_dx": attr.label(
            default = Label("@dx_prebuilt//dx:release_tool"),
            executable = True,
            cfg = "exec",
        ),
    } | {
        attribute: attr.label(allow_single_file = True, doc = "Lock file whose %s packages the SBOM lists." % kind)
        for attribute, kind in _LOCKS.items()
    },
)

def deploy_sbom(name, artifacts, tags):
    """Returns the label of the deploy's automatic SBOM, or None when it ships no files or is tagged no-sbom."""
    return ":" + name + ".sbom" if artifacts and _NO_SBOM_TAG not in (tags or []) else None

def dx_sbom(name, artifacts, kwargs, options = None, visibility = None):
    """Declares <name>.sbom for `artifacts`, from the kwargs its user gave. It is manual, so only a build or deploy that needs it does the work."""
    where = " (in " + native.package_name() + ":" + name + ")"
    options = options or {}
    if type(options) != "dict":
        fail("sbom takes a dict of options, such as {\"supplier\": \"Example Org\"}, got %r%s" % (options, where))
    known = ["package_name", "supplier"] + _LOCKS.keys()
    for option in options:
        if option not in known:
            fail("sbom has no option %r; use %s%s" % (option, ", ".join(sorted(known)), where))
    if not deploy_sbom(name, artifacts, kwargs.get("tags")):
        if options:
            fail("sbom options are set, but there is no SBOM: the target ships no files or is tagged %s%s" % (_NO_SBOM_TAG, where))
        return
    _sbom(
        name = name + ".sbom",
        artifacts = artifacts,
        tags = dx_with_tag(kwargs.get("tags"), "manual"),
        visibility = visibility,
        **({"package_name": name} | options | dx_pick_kwargs(kwargs, ("target_compatible_with", "testonly")))
    )
