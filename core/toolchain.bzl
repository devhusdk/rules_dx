"""Pinned-toolchain factory: one repository per cell, plus the checks every pin table shares."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/private/testing:defs.bzl", "expect_equal", "expect_true")
load(":ghcr.bzl", "ghcr_headers")
load(":pins.bzl", "is_sha256")
load(":platform_key.bzl", "platform_constraints", "platform_key")
load(":repo.bzl", "fetch_pinned", "gem_extract")

visibility(["//cc/...", "//core/...", "//cuda/...", "//d/...", "//deploy/...", "//elixir/...", "//erlang/...", "//fortran/...", "//haskell/...", "//lua/...", "//msix/...", "//ocaml/...", "//powershell/...", "//python/...", "//qt/...", "//rust/...", "//scala/...", "//swift/...", "//tools/..."])

_WALK_LIMIT = 1000000

def _fetch(rctx, tool, pin, build):
    build = build or rctx.read(rctx.attr.build_file)
    binary = pin["binary"]
    if "stub" in pin:
        rctx.file(binary, pin["stub"], executable = True)
    elif pin.get("type") == "gem":
        gem_extract(
            rctx,
            url = pin["urls"],
            sha256 = pin["sha256"],
            canonical_id = "dx-gem:" + pin["urls"][0],
            output = ".",
            required = [binary],
        )
    else:
        archive_type = pin.get("type", "")
        strip_prefix = pin.get("strip_prefix", "")
        canonical_id = " ".join(pin["urls"])
        if not pin.get("ghcr_scope") or not fetch_pinned(rctx, urls = pin["urls"], sha256 = pin["sha256"], canonical_id = canonical_id, type = archive_type, strip_prefix = strip_prefix, allow_fail = True).success:
            headers = ghcr_headers(rctx, pin["ghcr_scope"]) if pin.get("ghcr_scope") else {}
            fetch_pinned(rctx, urls = pin["urls"], sha256 = pin["sha256"], canonical_id = canonical_id, type = archive_type, strip_prefix = strip_prefix, headers = headers)
        if not rctx.path(binary).exists:
            fail("{} archive {} has no {}".format(tool, pin["urls"][0], binary))
        if pin.get("executable"):
            rctx.file(binary, rctx.read(binary), executable = True)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", build.replace("{binary}", binary))
    return rctx.repo_metadata(reproducible = True)

def _cell_archive_impl(rctx):
    return _fetch(rctx, rctx.attr.tool, json.decode(rctx.attr.pin), rctx.attr.build)

cell_archive_rule = repository_rule(
    implementation = _cell_archive_impl,
    doc = "Downloads the pinned archive of one cell and writes its BUILD file.",
    attrs = {
        "build": attr.string(doc = "BUILD file content; {binary} is replaced by the cell's binary path. Set this or build_file."),
        "build_file": attr.label(allow_single_file = True, doc = "BUILD file read by the repository rule, so the extension records no file; {binary} is replaced by the cell's binary path."),
        "pin": attr.string(mandatory = True, doc = "JSON object of the cell's urls, sha256, binary and optional strip_prefix, type and ghcr_scope."),
        "tool": attr.string(mandatory = True, doc = "Tool name used in failure messages."),
    },
)

def pin_checks(cells, version, archive_attr = "archive"):
    """Returns the checks every archive pin table shares."""
    pins = cells.values()
    return [
        expect_true("digests are sha256", all([is_sha256(p.sha256) for p in pins])),
        expect_true("urls name the version and archive", all([version in p.urls[0] and p.urls[0].endswith(getattr(p, archive_attr)) for p in pins])),
        expect_equal("cells are host cells", [c for c in cells if c not in HOST_PLATFORMS], []),
    ]

def digest_problems(name, value):
    """Returns the sorted "<path>: <problem>" strings for every sha256 and urls nested in value."""
    problems = []
    stack = [(name, value)]
    for _ in range(_WALK_LIMIT):
        if not stack:
            return sorted(problems)
        path, node = stack.pop()
        if type(node) == "list":
            stack.extend([("{}[{}]".format(path, i), item) for i, item in enumerate(node)])
        elif type(node) == "dict":
            if "sha256" in node:
                digest = node["sha256"]
                if not (is_sha256(digest) or (type(digest) == "dict" and len(digest) > 0 and all([is_sha256(d) for d in digest.values()]))):
                    problems.append(path + ": sha256 is not 64 lowercase hex characters")
            if "urls" in node:
                urls = node["urls"]
                if type(urls) != "list" or len(urls) == 0 or not all([type(url) == "string" and url.startswith("https://") for url in urls]):
                    problems.append(path + ": urls is not a non-empty list of https urls")
            stack.extend([(path + "." + key, item) for key, item in node.items()])
    fail("{}: more than {} nested values".format(name, _WALK_LIMIT))

def toolchain_target(name, toolchain, toolchain_type, exec_compatible_with = None, target_compatible_with = None, target_settings = None, visibility = None):
    """Returns one toolchain() target; attributes left as None are omitted."""
    lines = ["toolchain(", "    name = {},".format(repr(name))]
    for attr, value in [
        ("exec_compatible_with", exec_compatible_with),
        ("target_compatible_with", target_compatible_with),
        ("target_settings", target_settings),
    ]:
        if value != None:
            lines.append("    {} = {},".format(attr, repr(list(value))))
    lines.append("    toolchain = {},".format(repr(toolchain)))
    lines.append("    toolchain_type = {},".format(repr(toolchain_type)))
    if visibility != None:
        lines.append("    visibility = {},".format(repr(list(visibility))))
    lines.append(")")
    return "\n".join(lines) + "\n"

def hub_checks(hub, toolchain_type, count, forbidden = []):
    """Returns the checks every toolchain hub BUILD file shares."""
    return [
        expect_true("hub loads nothing", "load(" not in hub),
        expect_true("hub names the toolchain type", toolchain_type in hub),
        expect_equal("hub toolchain count", hub.count("toolchain("), count),
    ] + [expect_true("hub does not name " + repo, repo not in hub) for repo in forbidden]

def cell_repo(name, cell):
    """Returns the name of the repository holding one cell of a pin."""
    return name + "__" + cell

def _exec_constraints(cells, os_constraints, cell_constraints):
    return {
        cell: platform_constraints(cell) + os_constraints.get(platform_key(cell)[0], [])
        for cell in cells
        if cell not in cell_constraints
    } | {cell: cell_constraints[cell].exec_compatible_with for cell in cells if cell in cell_constraints}

def exec_alias_hub(name, cells, exec_aliases, os_constraints = {}, alias_defaults = {}, repository = None, cell_constraints = {}, served_by = {}):
    """Returns an alias per exec_aliases target selecting the exec platform's cell, with the config_setting of each cell; served_by maps more platform keys to the pinned cell they use."""
    serving = {cell: cell for cell in cells} | served_by
    cells = serving.keys()
    constraints = _exec_constraints(cells, os_constraints, cell_constraints)
    parts = [
        'config_setting(\n    name = "{}_exec",\n    constraint_values = {},\n)\n'.format(cell, repr(constraints[cell]))
        for cell in sorted(cells)
    ]
    aliases = exec_aliases if type(exec_aliases) == "dict" else {target: "//:" + target for target in exec_aliases}

    # An alias without a default is incompatible off the cells, so Bazel skips its dependents there.
    incompatible = repr({":{}_exec".format(cell): [] for cell in sorted(cells)} | {"//conditions:default": ["@platforms//:incompatible"]})
    parts.extend([
        'alias(\n    name = "{}",\n    actual = select({}),\n{}    visibility = ["//visibility:public"],\n)\n'.format(
            alias,
            repr(
                {":{}_exec".format(cell): "@{}{}".format(repository or cell_repo(name, serving[cell]), aliases[alias]) for cell in sorted(cells)} |
                ({"//conditions:default": alias_defaults[alias]} if alias in alias_defaults else {}),
            ),
            "" if alias in alias_defaults else "    target_compatible_with = select({}),\n".format(incompatible),
        )
        for alias in aliases
    ])
    return "\n".join(parts)

def pins_hub(name, cells, toolchain_type, compatible_with = "exec", exec_aliases = [], os_constraints = {}, exec_toolchain_type = None, variants = {}, companion_types = {}, alias_defaults = {}, repository = None, target = "toolchain", target_settings = None, cell_constraints = {}):
    """Returns the hub BUILD file of a pin: one toolchain() per cell and the exec_alias_hub of exec_aliases."""
    constraints = _exec_constraints(cells, os_constraints, cell_constraints)
    target_constraints = constraints | {cell: cell_constraints[cell].target_compatible_with for cell in cells if cell in cell_constraints}
    sides = ["exec", "target"] if compatible_with == "both" else [compatible_with]
    parts = []
    for cell in sorted(cells):
        repo = repository or cell_repo(name, cell)
        for variant in sorted(variants) or [""]:
            compatible = {
                side + "_compatible_with": (constraints if side == "exec" else target_constraints)[cell] + (getattr(variants[variant], side + "_compatible_with") if variant else [])
                for side in sides
            }
            toolchain = cell_repo(name, cell) + ("_" + variant if variant else "")
            cell_target = variant or target
            parts.append(toolchain_target(
                name = toolchain,
                toolchain = "@{}//:{}".format(repo, cell_target),
                toolchain_type = toolchain_type,
                target_settings = target_settings,
                visibility = ["//visibility:public"],
                **compatible
            ))
            parts.extend([
                toolchain_target(
                    name = toolchain + "_" + suffix,
                    toolchain = "@{}//:{}_{}".format(repo, cell_target, suffix),
                    toolchain_type = companion_types[suffix],
                    target_settings = target_settings,
                    visibility = ["//visibility:public"],
                    **compatible
                )
                for suffix in sorted(companion_types)
            ])
    if exec_toolchain_type:
        parts.extend([
            toolchain_target(
                name = cell_repo(name, cell) + "_exec",
                exec_compatible_with = constraints[cell],
                toolchain = "@{}//:{}".format(repository or cell_repo(name, cell), target),
                toolchain_type = exec_toolchain_type,
                target_settings = target_settings,
                visibility = ["//visibility:public"],
            )
            for cell in sorted(cells)
        ])
    if exec_aliases:
        parts.append(exec_alias_hub(name, cells, exec_aliases, os_constraints, alias_defaults, repository, cell_constraints))
    return "\n".join(parts)
