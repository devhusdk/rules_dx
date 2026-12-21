"""Vendored offline/airgap bundle trees."""

load("@bazel_skylib//rules:copy_file.bzl", "copy_file")

visibility(["//deploy"])

_LAUNCHERS = [
    "bazelisk-darwin-amd64",
    "bazelisk-darwin-arm64",
    "bazelisk-linux-amd64",
    "bazelisk-linux-arm64",
    "bazelisk-windows-amd64.exe",
    "bazelisk-windows-arm64.exe",
]

def offline_launcher_error(basename):
    """Validates one launcher file name the bootstrap can pick for a host."""
    if basename in _LAUNCHERS:
        return ""
    return ("offline_bundle: invalid launcher '" + str(basename) +
            "': want one of " + ", ".join(_LAUNCHERS))

def offline_srcs_error(srcs):
    """Validates one manifest input list."""
    if len(srcs) == 0:
        return "offline_bundle: need at least one bundle file"
    return ""

def _basename(label):
    """Returns the file basename for one label string."""
    return str(label).rsplit(":", 1)[-1].rsplit("/", 1)[-1]

def _stem_key(basename):
    """Returns the target stem fragment for one basename."""
    return basename.replace(".", "_")

def offline_basenames_error(srcs):
    """Rejects bundle files that share a basename or target stem."""
    seen = {}
    for src in srcs:
        base = _basename(src)
        key = _stem_key(base)
        if key in seen:
            (prev_base, prev_src) = seen[key]
            if prev_base == base:
                return ("offline_bundle: duplicate bundle basename '" + base + "': " +
                        prev_src + " and " + str(src))
            return ("offline_bundle: bundle basenames '" + prev_base + "' and '" + base +
                    "' both make target stem '" + key + "': " + prev_src + " and " + str(src))
        seen[key] = (base, str(src))
    return ""

def offline_bundle_layout(launchers):
    """Returns the sorted (dir, dest, src) entries of one bundle tree."""
    return sorted([("bazelisk", _basename(src), src) for src in launchers])

def offline_bundle(name, launchers):
    """Assembles one vendored offline bundle tree pinned by a manifest."""
    where = " (in " + native.package_name() + ":" + name + ")"
    launchers_err = offline_srcs_error(launchers)
    if launchers_err != "":
        fail(launchers_err + where)
    for src in launchers:
        launcher_err = offline_launcher_error(_basename(src))
        if launcher_err != "":
            fail(launcher_err + where)
    basenames_err = offline_basenames_error(launchers)
    if basenames_err != "":
        fail(basenames_err + where)
    tree = []
    sidecars = {}
    for (dir, dest, src) in offline_bundle_layout(launchers):
        stem = name + "_" + dir + "_" + _stem_key(dest)
        out = name + "/" + dir + "/" + dest
        copy_file(name = stem + "_copy", src = src, out = out)
        sidecar = stem + ".sha256"
        native.genrule(
            name = stem + "_line",
            srcs = [":" + out],
            outs = [sidecar],
            tools = [Label("@dx_prebuilt//dx:hasher")],
            cmd = "$(execpath " + str(Label("@dx_prebuilt//dx:hasher")) + ") hasher $(execpath :" + out + ") $(OUTS)",
        )
        tree.append(":" + out)
        sidecars.setdefault(dir, []).append(":" + sidecar)
    for dir in sorted(sidecars):
        manifest = name + "/" + dir + "/SHA256SUMS"
        native.genrule(
            name = name + "_" + dir + "_manifest",
            srcs = sidecars[dir],
            outs = [manifest],
            cmd = "cat $(SRCS) > $(OUTS)",
        )
        tree.append(":" + manifest)
    native.filegroup(name = name, srcs = tree)
