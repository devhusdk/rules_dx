"""SPDX SBOM for one deployable artifact."""

load("@rules_rust//rust:defs.bzl", "rust_common")

visibility(["//deploy/private/sbom_demo", "//rust/tests"])

DxSbomInfo = provider(
    doc = "Inventory lines for the crates in one target's dependency closure.",
    fields = {
        "lines": "depset of strings: package|cargo|version|NOASSERTION||",
        "own": "String: the target's own crate line, or empty.",
    },
)

DxSbomFileInfo = provider(
    doc = "The SPDX document a sbom target wrote.",
    fields = {"file": "File: the <name>.spdx.json document."},
)

_LOCAL_VERSION = "0.0.0"

_PNPM_LOCK = "pnpm-lock.yaml"

_EDGES = ["deps", "proc_macro_deps", "srcs", "crate", "upstream", "actual"]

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
        for dep in deps if type(deps) == "list" else [deps]:
            if dep != None and DxSbomInfo in dep:
                transitive.append(dep[DxSbomInfo].lines)
                if attr in ("upstream", "actual") and own == "":
                    own = dep[DxSbomInfo].own
    return [DxSbomInfo(own = own, lines = depset([own] if own else [], transitive = transitive))]

dx_sbom_aspect = aspect(
    implementation = _sbom_aspect_impl,
    attr_aspects = _EDGES,
    doc = "Collects the SBOM inventory lines of an artifact and its dependencies.",
)

def _dx_sbom_impl(ctx):
    artifact = ctx.file.artifact
    pnpm_lock = ctx.file.pnpm_lock
    if pnpm_lock and pnpm_lock.basename != _PNPM_LOCK:
        fail("%s: pnpm_lock is %s, but sbom reads only %s. Point it at the %s beside package.json; `pnpm import` writes one from a package-lock.json or yarn.lock." % (
            ctx.label,
            pnpm_lock.short_path,
            _PNPM_LOCK,
            _PNPM_LOCK,
        ))
    info = ctx.attr.artifact[DxSbomInfo]
    lines = [line for line in info.lines.to_list() if line != info.own]
    inventory = ctx.actions.declare_file(ctx.label.name + ".inventory")
    ctx.actions.write(
        output = inventory,
        content = "".join([line + "\n" for line in sorted(lines)]),
    )
    out = ctx.actions.declare_file((ctx.attr.package_name or ctx.label.name) + ".spdx.json")
    locks = []
    for kind, label in [("npm", pnpm_lock), ("go", ctx.file.go_mod), ("maven", ctx.file.maven_lock), ("pip", ctx.file.pip_lock)]:
        if label:
            locks.append((kind, label))
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = ["release_tool", "spdx", artifact.path, out.path, ctx.attr.package_name or ctx.label.name, ctx.attr.supplier, inventory.path] +
                    ["--lock=%s:%s" % (kind, file.path) for kind, file in locks],
        inputs = [artifact, inventory] + [file for _, file in locks],
        outputs = [out],
        mnemonic = "DxSbom",
        progress_message = "Writing SPDX SBOM " + out.short_path,
    )
    return [DefaultInfo(files = depset([out])), DxSbomFileInfo(file = out)]

sbom = rule(
    implementation = _dx_sbom_impl,
    doc = "Writes <name>.spdx.json listing the crates in the dependency closure of `artifact`.",
    attrs = {
        "artifact": attr.label(
            mandatory = True,
            allow_single_file = True,
            aspects = [dx_sbom_aspect],
            doc = "The deployable the SBOM describes.",
        ),
        "package_name": attr.string(doc = "Name of the described package; defaults to the rule name."),
        "pnpm_lock": attr.label(allow_single_file = True, doc = "pnpm-lock.yaml whose packages are added to the SBOM."),
        "go_mod": attr.label(allow_single_file = True, doc = "Go module file whose requirements are added to the SBOM."),
        "maven_lock": attr.label(allow_single_file = True, doc = "Maven lock whose artifacts are added to the SBOM."),
        "pip_lock": attr.label(allow_single_file = True, doc = "Python lock whose packages are added to the SBOM."),
        "supplier": attr.string(default = "rules_dx", doc = "Supplier recorded on the described package."),
        "_dx": attr.label(
            default = Label("@dx_prebuilt//dx:release_tool"),
            executable = True,
            cfg = "exec",
        ),
    },
)
