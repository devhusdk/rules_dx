"""Generates @dx_workspace: the quality policy, tool configs and unused tools of the workspace being built."""

load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load("//core/quality:curated_defaults.bzl", "CURATED_DEFAULTS")
load("//core/quality:tools.bzl", "TOOLS")

visibility(["//core/..."])

_CAPABILITIES = ["format", "lint", "typecheck"]

_FLAG_RUNNERS = {
    "golint": ["errcheck", "govet", "staticcheck"],
    "kubeconform": ["helm", "kubeconform"],
    "shellcheck": ["actionlint", "shellcheck"],
    "trivy": ["trivy_config", "trivy_image_config"],
}

_ALWAYS_ON = ["ast_grep", "avro", "helm", "opa", "tombi"]

CLIPPY_FILES = [".clippy.toml", "clippy.toml"]

_SKIPPED_DIRS = [".cache/dx", ".dx"]

_SKIPPED_NAMES = [".git", "BUILD", "BUILD.bazel", "node_modules"]

_MAX_ENTRIES = 1000000

def flag_tools(flag):
    """Returns the tool ids that run the binary of a //config:tool_<name> flag, or None for a flag that is never off."""
    name = flag.removeprefix("tool_")
    if name in _ALWAYS_ON:
        return None
    return _FLAG_RUNNERS.get(name, [name])

def selected_tools(families, policy, defaults = CURATED_DEFAULTS):
    """Lists the ids of the tools the policy runs for the detected families."""
    customized = policy.get("families", {})
    disabled = policy.get("disabled", [])
    found = {}
    for family in families:
        selection = customized.get(family, {} if family in disabled else defaults.get(family, {}))
        for capability in _CAPABILITIES:
            for tool in selection.get(capability, []):
                found[tool] = True
    return sorted(found)

def off_flags(selected):
    """Lists the //config:tool_<name> flags whose binary no selected tool runs."""
    return [
        flag
        for flag in sorted(TOOL_DEFAULTS)
        if flag_tools(flag) != None and not [tool for tool in flag_tools(flag) if tool in selected]
    ]

def config_candidates(config):
    """Lists the root file names a tool reads its own config from, in the order the tool prefers."""
    return [
        name
        for name in config.files
        if "*" not in name and [suffix for suffix in config.suffixes if name.endswith(suffix)]
    ]

def normalized(value):
    """Returns the workspace-relative form of a referenced path, or None when it leaves the workspace."""
    value = value.replace("\\", "/")
    if value.startswith("/") or ":" in value:
        return None
    parts = []
    for part in value.split("/"):
        if part in ["", "."]:
            continue
        if part != "..":
            parts.append(part)
        elif parts:
            parts.pop()
        else:
            return None
    return "/".join(parts) or None

def _values(syntax, value):
    if syntax == "ini":
        return [part.strip() for part in value.split(",") if part.strip()]
    quote = value[:1]
    if quote not in ["\"", "'"]:
        return []
    inner, closed, _ = value[1:].partition(quote)
    return [inner] if closed else []

def _json_paths(key, text):
    config = json.decode(text, default = None)
    value = config.get(key) if type(config) == "dict" else None
    return [
        item
        for item in (value if type(value) == "list" else [value])
        if type(item) == "string" and (item.startswith(".") or item.endswith(".json") or item.endswith(".jsonc"))
    ]

def referenced_paths(spec, text):
    """Lists the values of a `toml:<key>`, `ini:<key>` or `json:<key>` reference spec in a config file; TOML keys count above the first table, JSON values that name a package do not count."""
    syntax, _, key = spec.partition(":")
    if syntax == "json":
        return _json_paths(key, text)
    found = []
    for line in text.splitlines():
        line = line.strip()
        if line.startswith("#") or line.startswith(";"):
            continue
        if syntax == "toml" and line.startswith("["):
            break
        name, assigned, value = line.partition("=")
        if assigned and name.strip().lower() == key.lower():
            found += _values(syntax, value.strip())
    return found

def _list(items, indent):
    if len(items) < 2:
        return json.encode(items)
    pad = " " * indent
    return "[\n" + "".join(["%s    %s,\n" % (pad, json.encode(item)) for item in items]) + pad + "]"

def _family_entry(family, selection):
    fields = {capability: selection[capability] for capability in _CAPABILITIES if selection.get(capability)}
    disabled = [capability for capability in _CAPABILITIES if not selection.get(capability)]
    if disabled:
        fields["disabled"] = disabled
    lines = ["            %s: %s,\n" % (json.encode(key), _list(fields[key], 12)) for key in sorted(fields)]
    return "        %s: {\n%s        },\n" % (json.encode(family), "".join(lines))

def workspace_build(configs, policy, clippy_toml):
    """Renders the BUILD file; configs maps a tool id to its config file, the files that one references and why its other references are unbound."""
    text = """load("@rules_dx//core:defs.bzl", "dx_generated_policy", "dx_tool_config")
load("@rules_dx//core/quality:unbound_reference.bzl", "unbound_reference")

package(default_visibility = ["//visibility:public"])
"""
    for tool in sorted(configs):
        src, data, problems = configs[tool]
        unbound = [tool + "_unbound"] if problems else []
        text += "\ndx_tool_config(\n    name = %s,\n    src = %s,\n" % (json.encode(tool), json.encode(src))
        if unbound:
            text += "    allow_generated = True,\n"
        if data or unbound:
            text += "    data = %s,\n" % _list(data + unbound, 4)
        text += "    tool = %s,\n)\n" % json.encode(tool)
        for name in unbound:
            text += "\nunbound_reference(\n    name = %s,\n    message = %s,\n)\n" % (json.encode(name), json.encode("\n".join(problems)))
    text += "\nfilegroup(\n    name = \"clippy_config\",\n    srcs = %s,\n)\n" % _list([clippy_toml] if clippy_toml else [], 4)
    text += "\ndx_generated_policy(\n    name = \"policy\",\n"
    if policy.get("disabled"):
        text += "    disabled = %s,\n" % _list(sorted(policy["disabled"]), 4)
    families = policy.get("families", {})
    entries = [_family_entry(family, families[family]) for family in sorted(families)]
    if entries:
        text += "    families = {\n%s    },\n" % "".join(entries)
    return text + ")\n"

def workspace_defs(configs, off):
    """Renders defs.bzl: the tools with a config of their own and the tool flags to turn off."""
    return '''"""What this workspace changes in the defaults of @rules_dx//config."""

CONFIG_TOOLS = %s

OFF_TOOL_FLAGS = %s
''' % (_list(sorted(configs), 0), _list(off, 0))

def _is_skipped(path):
    name = path.rpartition("/")[2]
    return path in _SKIPPED_DIRS or name in _SKIPPED_NAMES or name.startswith("bazel-")

def _files_under(rctx, path):
    """Lists the files at or below a workspace path, without BUILD files and local state."""
    found = []
    pending = [path]
    for _ in range(_MAX_ENTRIES):
        if not pending:
            return sorted(found)
        current = pending.pop()
        entry = rctx.workspace_root.get_child(current)
        if entry.is_dir:
            children = ["%s/%s" % (current, child.basename) for child in entry.readdir()]
            pending += [child for child in children if not _is_skipped(child)]
        elif entry.exists:
            found.append(current)
    fail("%s holds more than %d files" % (path, _MAX_ENTRIES))

def _referenced_files(rctx, tool, file):
    """Returns the workspace files a root config names, and an error for each path that a fresh clone cannot read."""
    if not tool.config.references:
        return [], []
    text = rctx.read(rctx.workspace_root.get_child(file))
    found = {}
    problems = []
    for spec in tool.config.references:
        for value in referenced_paths(spec, text):
            path = normalized(value)
            problem = ""
            files = []
            if path == None:
                problem = "it points outside the repo"
            elif (path + "/").startswith(".cache/dx/"):
                problem = "it is local state that a fresh clone does not have; run `dx config override`"
            else:
                rctx.watch(rctx.workspace_root.get_child(path))
                files = _files_under(rctx, path)
                if not files:
                    problem = "no such file or directory in the workspace"
            if problem:
                problems.append("%s: the %s reference `%s` cannot be bound: %s" % (file, tool.id, value, problem))
            found.update({path: True for path in files})
    return sorted(found), problems

def _root_file(rctx, names):
    """Returns the first of the names that is a file in the workspace root, or None."""
    for name in names:
        path = rctx.workspace_root.get_child(name)
        rctx.watch(path)
        if path.exists and not path.is_dir:
            return name
    return None

def _dx_workspace_repo_impl(rctx):
    families = rctx.getenv("DX_FAMILIES")
    policy = json.decode(rctx.attr.policy)
    configs = {}
    off = []
    clippy_toml = None
    if families != None:
        selected = selected_tools(families.split(","), policy)
        off = off_flags(selected)
        for tool in TOOLS:
            if tool.id not in selected:
                continue
            if tool.config.kind == "flags":
                clippy_toml = _root_file(rctx, CLIPPY_FILES)
            file = _root_file(rctx, config_candidates(tool.config))
            if file:
                data, problems = _referenced_files(rctx, tool, file)
                configs[tool.id] = (file, data, problems)
    linked = {clippy_toml: True} if clippy_toml else {}
    for src, data, _ in configs.values():
        linked.update({path: True for path in [src] + data})
    for path in sorted(linked):
        rctx.symlink(rctx.workspace_root.get_child(path), path)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", workspace_build(configs, policy, clippy_toml))
    rctx.file("defs.bzl", workspace_defs(configs, off))
    return rctx.repo_metadata(reproducible = False)

dx_workspace_repo = repository_rule(
    implementation = _dx_workspace_repo_impl,
    attrs = {
        "policy": attr.string(default = "{}", doc = "JSON of the disabled families and of the tools of each family that differs from the curated defaults."),
    },
    environ = ["DX_FAMILIES"],
    doc = "Binds the policy and the root tool configs of the families that `dx` lists in .dx/bazelrc; without --repo_env=DX_FAMILIES it binds no config and turns no tool off.",
)
