"""Generates @dx_workspace: the quality policy, tool configs and unused tools of the workspace being built."""

load("//config:tool_defaults.bzl", "RESOLVED_TOOLS", "TOOL_DEFAULTS")
load("//core/quality:curated_defaults.bzl", "CURATED_DEFAULTS")
load("//core/quality:root_config.bzl", "base_path", "root_name", "root_text", "shipped_files")
load("//core/quality:tool_defs.bzl", "applies_in_folder")
load("//core/quality:tools.bzl", "TOOLS")
load("//core/quality/configs/ast_grep:pack.bzl", "GENERATED_CONFIGS")

visibility(["//core/...", "//tools/testing/conformance"])

_CAPABILITIES = ["format", "lint", "typecheck"]

_FLAG_RUNNERS = {
    "golint": ["errcheck", "govet", "staticcheck"],
    "kubeconform": ["helm", "kubeconform"],
    "shellcheck": ["actionlint", "shellcheck"],
    "trivy": ["trivy_config", "trivy_image_config"],
}

_ALWAYS_ON = ["avro", "helm", "opa"]

CLIPPY_FILES = [".clippy.toml", "clippy.toml"]

_GO_MOD = "go.mod"

_GO_UNSTATED = "1.16"

_SKIPPED_DIRS = [".cache/dx", ".dx"]

_SKIPPED_NAMES = [".git", "BUILD", "BUILD.bazel", "node_modules"]

_JS_IMPORTS = ["from", "import", "import(", "require("]

_DEPENDENCY_KEYS = ["dependencies", "devDependencies", "optionalDependencies"]

_YAML_EMPTY = ["", "null", "~"]

_YAML_FALSE = ["false", "n", "no", "off"]

_YAML_UNREADABLE = ["*", "?", "[", "{", "<%", "://"]

_YAML_UNREADABLE_START = ["&", "!", "|", ">"]

_NEON_UNREADABLE = ["%", "("]

_FLOW_ENDS = {"[": "]", "{": "}"}

_STD_EXTS = [".toml", ".yml", ".yaml"]

_RULESET_EXTS = (".xml", ".xml.dist")

_RULESET_ARGS = ["bootstrap", "filter"]

_CREDO_CODE = ["plugins", "requires"]

_FETCHED_RULES = ["dependency:", "file:", "github:", "http:", "https:"]

_MAX_ENTRIES = 1000000

_BASES = {
    path: shipped
    for tool in TOOLS
    for path, shipped in shipped_files(tool).items()
}

def bases_at(path):
    """Lists the shipped base files at or below a workspace path."""
    return [base for base in _BASES if (base + "/").startswith(path + "/")]

def flag_tools(flag):
    """Returns the tool ids that run the binary of a //config:tool_<name> flag, or None for a flag that is never off."""
    name = flag.removeprefix("tool_")
    if name in _ALWAYS_ON:
        return None
    return _FLAG_RUNNERS.get(name, [name])

def layout_policy(families, policy, owned, tools = TOOLS, defaults = CURATED_DEFAULTS):
    """Returns the policy without the default formatters of each family whose layout an owned config decides."""
    customized = dict(policy.get("families", {}))
    configs = {tool.id: tool.config for tool in tools}
    for tool in tools:
        family = tool.config.sets_layout
        if family not in families or family in customized or not owned_root(config_candidates(tool.config), owned):
            continue
        default = defaults.get(family, {})
        if not [name for name in default.get("format", []) if owned_root(config_candidates(configs[name]), owned)]:
            customized[family] = default | {"format": []}
    return policy | {"families": customized} if customized else policy

def selected_tools(families, policy, defaults = CURATED_DEFAULTS):
    """Lists the ids of the tools the policy runs for the detected families."""
    customized = policy.get("families", {})
    found = {}
    for family in families:
        selection = customized.get(family, defaults.get(family, {}))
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

def normalized(value, folder = ""):
    """Returns the workspace-relative form of a path that a file in folder names, or None when it leaves the workspace."""
    value = value.replace("\\", "/")
    if value.startswith("/") or ":" in value:
        return None
    parts = folder.split("/") if folder else []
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

def plain_json(text):
    """Returns JSON text without its comments and trailing commas."""
    out = []
    pending = ""
    at = 0
    for _ in range(len(text)):
        if at >= len(text):
            break
        char = text[at]
        if char == "/" and text[at + 1:at + 2] in ["/", "*"]:
            close = "\n" if text[at + 1] == "/" else "*/"
            end = text.find(close, at + 2)
            at = len(text) if end < 0 else end + len(close)
        elif char == "\"":
            end = at + 1
            for _ in range(len(text)):
                if text[end:end + 1] in ["\"", ""]:
                    break
                end += 2 if text[end] == "\\" else 1
            out.append(pending + text[at:end + 1])
            pending = ""
            at = end + 1
        else:
            if char == ",":
                pending = char
            elif not char.isspace():
                out.append(char if char in "]}" else pending + char)
                pending = ""
            at += 1
    return "".join(out)

def _json_paths(key, text):
    config = json.decode(plain_json(text), default = None)
    value = config.get(key) if type(config) == "dict" else None
    return [
        item
        for item in (value if type(value) == "list" else [value])
        if type(item) == "string" and (item.startswith(".") or item.endswith(".json") or item.endswith(".jsonc"))
    ]

def _js_imports(text):
    found = []
    for line in text.splitlines():
        if line.strip()[:2] in ["//", "/*"]:
            continue
        for quote in ["\"", "'"]:
            parts = line.split(quote)
            for before, value in zip(parts, parts[1:-1]):
                before = before.replace(" ", "")
                if [word for word in _JS_IMPORTS if before.endswith(word)]:
                    found.append(value)
    return found

def _yaml_text(line):
    return "" if line.strip().startswith("#") else line.partition(" #")[0].strip()

def _yaml_item(value):
    value = value.strip()
    quote = value[:1]
    if len(value) > 1 and quote in ["\"", "'"] and value.endswith(quote):
        return value[1:-1]
    return value

def _yaml_block(key, text):
    """Lists the lines of a top-level key of a YAML file, the text beside the key first."""
    found = []
    inside = False
    for line in text.splitlines():
        content = _yaml_text(line)
        if not content:
            continue
        name, colon, value = content.partition(":")
        flow_end = _FLOW_ENDS.get(found[0][:1]) if inside else None
        in_flow = flow_end and not _yaml_text(found[-1]).endswith(flow_end)
        indented = line[0] in " \t"
        continues = indented or content.startswith("<%") or (content + " ").startswith("- ")
        if in_flow or (inside and continues):
            found.append(line)
        elif colon and not indented and value[:1] in ["", " ", "\t"] and _yaml_item(name) == key:
            inside = True
            found.append(value.strip())
        else:
            inside = False
    return [line for line in found if line]

def _yaml_values(block, separator = " "):
    lines = [_yaml_text(line) for line in block]
    joined = separator.join(lines)
    if joined.startswith("["):
        items = joined[1:].removesuffix("]").split(",")
    elif (joined + " ").startswith("- "):
        items = []
        for line in lines:
            if (line + " ").startswith("- "):
                items.append(line[1:])
            else:
                items[-1] += " " + line
    else:
        items = [joined]
    return [item for item in [_yaml_item(item) for item in items] if item not in _YAML_EMPTY]

def _is_unreadable_yaml(value):
    return bool(
        [part for part in _YAML_UNREADABLE if part in value] or
        [start for start in _YAML_UNREADABLE_START if value.startswith(start)],
    )

def _yaml_paths(key, suffix, text):
    values = _yaml_values(_yaml_block(key, text))
    if not suffix:
        return values
    return [
        value if _is_unreadable_yaml(value) or value.endswith(suffix) else value + suffix
        for value in values
        if value.startswith(".") or _is_unreadable_yaml(value)
    ]

def _neon_line(line):
    """Returns a NEON line as YAML: no tabs, and a key that ends in `: `."""
    line = line.replace("\t", " ")
    name, colon, value = line.partition(":")
    before, assigned, after = name.partition("=")
    if assigned:
        name, colon, value = before, assigned, after + colon + value
    if not colon or not (assigned or _yaml_item(name) != name.strip()):
        return line.replace("!:", ":", 1) if name.endswith("!") else line
    return "%s: %s" % (name.rstrip().removesuffix("!"), value)

def _neon_paths(path, text):
    """Lists the values of a dotted key of a NEON file; a flow map that holds the key counts as one value."""
    lines = [_neon_line(line) for line in text.splitlines()]
    for key in path.split("."):
        lines = [line for line in lines if _yaml_text(line)]
        if not lines:
            return []
        if lines[0].strip().startswith("{"):
            flow = " ".join([_yaml_text(line) for line in lines])
            return [flow] if key in flow else []
        margin = len(lines[0]) - len(lines[0].lstrip(" "))
        lines = _yaml_block(key, "\n".join([line[margin:] for line in lines]))
    return _yaml_values(lines, ",")

def _xml_tags(name, text):
    """Lists the attributes of each XML element with a name, outside comments."""
    parts = text.split("<!--")
    plain = parts[0] + "".join([part.partition("-->")[2] for part in parts[1:]])
    found = []
    for tag in plain.split("<" + name)[1:]:
        if not tag[:1].isspace() and tag[:1] not in ["/", ">"]:
            continue
        attributes = {}
        for _ in range(len(tag)):
            key, assigned, tag = tag.partition("=")
            tag = tag.strip()
            quote = tag[:1]
            if not assigned or ">" in key or quote not in ["\"", "'"]:
                break
            value, _, tag = tag[1:].partition(quote)
            attributes[key.strip()] = value
        found.append(attributes)
    return found

def _ruleset_paths(text):
    refs = [rule.get("ref", "") for rule in _xml_tags("rule", text)]
    return [ref for ref in refs if ref.startswith(".") or "/" in ref or "\\" in ref or ref.endswith(_RULESET_EXTS)]

def _ruleset_code(text):
    found = ["<autoload>" for _ in _xml_tags("autoload", text)]
    found += ["<arg name=\"%s\">" % arg["name"] for arg in _xml_tags("arg", text) if arg.get("name") in _RULESET_ARGS]
    found += ["<config name=\"installed_paths\">" for config in _xml_tags("config", text) if config.get("name") == "installed_paths"]
    return found

def is_unreadable(spec, value):
    """Returns whether a value of a YAML or NEON reference spec is more than a plain path: a glob, a URL, a tag, an anchor, a block or ERB, and in NEON a parameter or an entity."""
    syntax = spec.partition(":")[0]
    if syntax == "neon" and [part for part in _NEON_UNREADABLE if part in value]:
        return True
    return syntax in ["neon", "yaml"] and _is_unreadable_yaml(value)

def provided_reference(tool, value, path):
    """Returns whether dx or the tool supplies a reference, and why it does not when the reference is in a folder that dx fills itself."""
    for name in tool.config.provided:
        if value == name or (name.endswith("/") and (value.startswith(name) or (path or "").startswith(name))):
            return True, ""
    filled = [start for start in tool.config.provided if path and "://" not in start and start.partition("/")[0] == path.partition("/")[0]]
    problem = "the %s of dx does not have it, only %s" % (tool.id, " and ".join(filled)) if filled else ""
    return False, problem

def imported_packages(text):
    """Lists the packages that the imports of a JavaScript file name, without subpaths and `node:` modules."""
    packages = {}
    for value in _js_imports(text):
        if value and value[0] not in "./#" and ":" not in value:
            packages["/".join(value.split("/")[:2 if value.startswith("@") else 1])] = True
    return sorted(packages)

def links_package(package, manifest, build):
    """Returns whether a folder lists an npm package in the text of its package.json and links it in the text of its BUILD file."""
    listed = json.decode(manifest, default = None)
    if type(listed) != "dict" or not [key for key in _DEPENDENCY_KEYS if package in (listed.get(key) or {})]:
        return False
    return "npm_link_all_packages(" in build or "\"node_modules/%s\"" % package in build

def _spec_values(spec, text):
    syntax, _, key = spec.partition(":")
    if syntax == "phpcs":
        return _ruleset_paths(text)
    if syntax == "js":
        return [value for value in _js_imports(text) if value.startswith(".")]
    if syntax == "json":
        return _json_paths(key, text)
    if syntax == "yaml":
        name, _, suffix = key.partition(":")
        return _yaml_paths(name, suffix, text)
    if syntax == "neon":
        return _neon_paths(key, text)
    table, _, key = key.rpartition(".") if syntax == "toml" else ("", "", key)
    current = ""
    found = []
    for line in text.splitlines():
        line = line.strip()
        if line.startswith("#") or line.startswith(";"):
            continue
        if syntax == "toml" and line.startswith("["):
            current = line[1:].partition("]")[0].strip()
        name, assigned, value = line.partition("=")
        if assigned and current == table and name.strip().lower() == key.lower():
            found += _values(syntax, value.strip())
    return found

def referenced_paths(spec, text):
    """Lists the values of a `toml:<key>`, `toml:<table>.<key>`, `ini:<key>`, `json:<key>`, `yaml:<key>`, `neon:<key>.<key>`, `js` or `phpcs` reference spec in a config file; a TOML key without a table counts above the first table, YAML keys at the top level, and JSON values and JavaScript imports that name a package do not count. In `yaml:<key>:<suffix>` only a value that starts with a dot counts, and it may leave out the suffix. In `std:<spec>` each value of the other spec holds names of selene standard libraries, joined by a plus. For `phpcs` the rules that name a path count, and the names of standards and sniffs do not."""
    inner = spec.removeprefix("std:")
    values = _spec_values(inner, text)
    return values if inner == spec else [name for value in values for name in value.split("+")]

def _hocon_settings(text):
    found = []
    in_rules = False
    for line in text.splitlines():
        before = ""
        for index, part in enumerate(line.split("\"")):
            if index % 2:
                if before.replace("(", " ").strip().split(" ")[0] == "include":
                    found.append("include \"%s\"" % part)
                elif in_rules and [scheme for scheme in _FETCHED_RULES if part.startswith(scheme)]:
                    found.append(part)
                continue
            before = part.replace("//", "#").partition("#")[0]
            starts_setting = "=" in before or ":" in before
            in_rules = "rules" in before if starts_setting else in_rules and "]" not in before
            if before != part:
                break
        in_rules = in_rules and "]" not in before
    return found

def _credo_code(text):
    plain = []
    for line in text.splitlines():
        for index, part in enumerate(line.split("\"")):
            if index % 2:
                plain.append("text")
                continue
            code, comment, _ = part.partition("#")
            plain.append(code)
            if comment:
                break
    found = []
    code = " ".join(plain).replace("{", " ").replace(",", " ")
    for key in _CREDO_CODE:
        for part in code.split(" %s:" % key)[1:]:
            value = part.strip()
            if not value.startswith("[") or not value[1:].strip().startswith("]"):
                found.append(key)
    return found

def refused_settings(spec, text):
    """Lists the settings in a config file that a `yaml:<key>` spec turns on at the top level, for `hocon` the includes and the scalafix rules that are not built in, for `phpcs` the settings that load more PHP code, or for `credo` the lists of plugins and checks to load."""
    if spec == "hocon":
        return _hocon_settings(text)
    if spec == "phpcs":
        return _ruleset_code(text)
    if spec == "credo":
        return _credo_code(text)
    key = spec.partition(":")[2]
    return ["%s: %s" % (key, value) for value in referenced_paths(spec, text) if value.lower() not in _YAML_FALSE]

def root_problem(config, path, text):
    """Returns why a config below the root stops its tool, or an empty string: the tool takes it for a second root config."""
    key = config.root_key
    if not key or path.rpartition("/")[2].startswith("."):
        return ""
    settings = json.decode(plain_json(text), default = None)
    if type(settings) != "dict" or settings.get("extends") == "//" or settings.get(key) not in [None, True]:
        return ""
    return "%s: add `\"%s\": false`, because the workspace root has a config too" % (path, key)

def _label(path):
    return ":" + path if path.startswith("@") else path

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

def tool_binding(src, data = [], problems = [], nested = {}, packages = [], target = ""):
    """Returns what a tool binds: its config, the files that one names, why other names are unbound, the same per folder with a config of its own, the labels of the npm packages it imports, and the target of the user that wraps the config."""
    return struct(data = data, nested = nested, packages = packages, problems = problems, src = src, target = target)

def _string_attr(lines, attr):
    for line in lines:
        name, assigned, value = line.partition("=")
        if assigned and name.strip() == attr:
            return value.strip().removesuffix(",").strip("\"")
    return ""

def config_target(rule, src, build):
    """Returns the name of the target of a rule that wraps a config in the text of its BUILD file, or an empty string."""
    for call in ("\n" + build).split("\n" + rule + "(")[1:]:
        lines = call.partition("\n)")[0].splitlines()
        if _string_attr(lines, "src").removeprefix(":") == src:
            return _string_attr(lines, "name")
    return ""

def folder_files(nested, bound):
    """Maps each file that the nested bindings need, and that is not bound for every folder, to the folders that need it."""
    folders = {}
    for folder in sorted(nested):
        for path in [nested[folder].src] + nested[folder].data:
            if path not in bound:
                folders.setdefault(path, []).append(folder)
    return folders

def package_folders(binding):
    """Maps each npm package that a tool's configs import to the folders that need it, "" for all."""
    folders = {label: [""] for label in binding.packages}
    for folder in sorted(binding.nested):
        for label in binding.nested[folder].packages:
            if label not in binding.packages:
                folders.setdefault(label, []).append(folder)
    return folders

def _unbound(name, problems):
    return "\nunbound_reference(\n    name = %s,\n    message = %s,\n)\n" % (json.encode(name), json.encode("\n".join(problems)))

def _dict(items, indent):
    pad = " " * indent
    return "{\n" + "".join(["%s    %s: %s,\n" % (pad, json.encode(key), json.encode(items[key])) for key in sorted(items)]) + pad + "}"

def go_line_version(text):
    """Returns the version of the go line of a go.mod; without one Go uses 1.16."""
    for line in text.splitlines():
        words = [word for word in line.partition("//")[0].replace("\t", " ").replace("\r", "").split(" ") if word]
        if len(words) == 2 and words[0] == "go":
            return words[1]
    return _GO_UNSTATED

def workspace_build(configs, policy, clippy_toml, nested_clippy = [], go_versions = {}, license_inventory = []):
    """Renders the BUILD file; configs maps a tool id to its tool_binding(), nested_clippy lists the clippy config of each folder below the root, and go_versions maps the folder of each go.mod to its Go version."""
    text = """load("@rules_dx//core:defs.bzl", "dx_generated_policy", "dx_tool_config")
load("@rules_dx//core/quality:go_versions.bzl", "go_versions")
load("@rules_dx//core/quality:unbound_reference.bzl", "unbound_reference")

package(default_visibility = ["//visibility:public"])
"""
    for tool in sorted(configs):
        binding = configs[tool]
        if binding.target:
            text += "\nalias(\n    name = %s,\n    actual = %s,\n)\n" % (json.encode(tool), json.encode("@@//:" + binding.target))
            continue
        unbound = {tool + "_unbound": binding.problems} if binding.problems else {}
        nested = {_label(path): ",".join(folders) for path, folders in folder_files(binding.nested, [binding.src] + binding.data).items()}
        nested_unbound = {}
        for folder in sorted(binding.nested):
            if binding.nested[folder].problems:
                name = "%s_unbound_%d" % (tool, len(nested_unbound))
                nested_unbound[name] = binding.nested[folder].problems
                nested[name] = folder
        text += "\ndx_tool_config(\n    name = %s,\n    src = %s,\n" % (json.encode(tool), json.encode(binding.src))
        if unbound or nested_unbound:
            text += "    allow_generated = True,\n"
        if binding.data or unbound:
            text += "    data = %s,\n" % _list([_label(path) for path in binding.data] + unbound.keys(), 4)
        if nested:
            text += "    nested = %s,\n" % _dict(nested, 4)
        packages = {label: ",".join(folders) for label, folders in package_folders(binding).items()}
        if packages:
            text += "    packages = %s,\n" % _dict(packages, 4)
        text += "    tool = %s,\n)\n" % json.encode(tool)
        for name, problems in (unbound | nested_unbound).items():
            text += _unbound(name, problems)
    text += "\nfilegroup(\n    name = \"clippy_config\",\n    srcs = %s,\n)\n" % _list([clippy_toml] if clippy_toml else [], 4)
    text += "\nfilegroup(\n    name = \"nested_clippy_configs\",\n    srcs = %s,\n)\n" % _list([_label(path) for path in nested_clippy], 4)
    text += "\nfilegroup(\n    name = \"license_inventory\",\n    srcs = %s,\n)\n" % _list(license_inventory, 4)
    text += "\ngo_versions(\n    name = \"go_versions\",\n    versions = %s,\n)\n" % (_dict(go_versions, 4) if go_versions else "{}")
    text += "\ndx_generated_policy(\n    name = \"policy\",\n"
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

def tool_resolvers_bzl(names):
    """Renders the .bzl file that exports one tool_resolver rule for each name, because Bazel takes a rule from a global of its own only."""
    lines = [
        '"""The rule that resolves each quality tool."""',
        "",
        'load("@rules_dx//core/quality:tool_resolver.bzl", "tool_resolver")',
        "",
    ]
    lines += ["{0}_resolver = tool_resolver(\"{0}\")".format(name) for name in names]
    lines += ["", "TOOL_RESOLVERS = {"] + ["    \"{0}\": {0}_resolver,".format(name) for name in names] + ["}"]
    return "\n".join(lines) + "\n"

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

def _text(rctx, path):
    """Returns the text of a workspace file, or an empty string when there is none."""
    file = rctx.workspace_root.get_child(path)
    rctx.watch(file)
    return rctx.read(file) if file.exists and not file.is_dir else ""

def _build_text(rctx, prefix):
    return _text(rctx, prefix + "BUILD.bazel") or _text(rctx, prefix + "BUILD")

def _package_label(rctx, package, folder):
    """Returns the label that links an npm package for a config in folder, or None when no folder up to the root lists and links it."""
    parts = folder.split("/") if folder else []
    for depth in range(len(parts), -1, -1):
        at = "/".join(parts[:depth])
        prefix = at + "/" if at else ""
        manifest = _text(rctx, prefix + "package.json")
        if manifest and links_package(package, manifest, _build_text(rctx, prefix)):
            return "@@//%s:node_modules/%s" % (at, package)
    return None

def with_companions(packages, companions):
    """Adds to the imported packages of a config those they load and do not declare."""
    return packages + [extra for package in packages for extra in companions.get(package, []) if extra not in packages]

def _package_labels(rctx, text, folder, companions):
    """Lists the labels of the user's own packages that a config in folder imports; eslint.mjs reports the ones without a label."""
    labels = [_package_label(rctx, package, folder) for package in with_companions(imported_packages(text), companions)]
    return [label for label in labels if label]

def php_neon_literals(text):
    """Lists the quoted strings of a PHP file that name a NEON file, without the slash that joins one to `__DIR__`."""
    return [
        literal.lstrip("/")
        for quote in ["'", "\""]
        for line in text.splitlines()
        for literal in line.split(quote)[1::2]
        if literal.endswith((".neon", ".neon.dist"))
    ]

def _present(rctx, value, folder):
    """Returns whether a file in folder names a file of the workspace, and watches it."""
    path = normalized(value, folder)
    if not path:
        return False
    file = rctx.workspace_root.get_child(path)
    rctx.watch(file)
    return file.exists and not file.is_dir

def _has_sniffs(rctx, folder):
    """Returns whether a folder has the sniffs that phpcs loads next to a ruleset without a rule that names them, and watches for them."""
    sniffs = rctx.workspace_root.get_child(normalized("Sniffs", folder))
    rctx.watch(sniffs)
    return sniffs.exists and sniffs.is_dir

def _std_file(rctx, tool, name, folder):
    """Returns the file of a selene standard library, its folder and why there is none: the first of these files next to the config, then in the workspace root, then the library selene has built in."""
    files = [name + ext for ext in _STD_EXTS]
    for start in [folder, ""]:
        for path in files:
            if _present(rctx, path, start):
                return path, start, ""
    return name, folder, ("" if name in tool.config.provided else "the workspace has no %s, %s or %s" % tuple(files))

def _binding(rctx, tool, file, given):
    """Returns the tool_binding() of one config: the files it names, through other configs too; given lists files the repo makes itself."""
    if not tool.config.references and not tool.config.refused:
        return tool_binding(file)
    found = {}
    problem = root_problem(tool.config, file, rctx.read(rctx.workspace_root.get_child(file))) if "/" in file else ""
    problems = [problem] if problem else []
    pending = [file]
    packages = {}
    read = {}
    included = {}
    for _ in range(_MAX_ENTRIES):
        if not pending:
            break
        current = pending.pop()
        if current in read:
            continue
        read[current] = True
        text = rctx.read(rctx.workspace_root.get_child(current))
        folder = current.rpartition("/")[0]
        problems += [
            "%s: remove `%s` for %s: %s" % (current, setting, tool.id, reason)
            for spec, reason in tool.config.refused.items()
            for setting in refused_settings(spec, text)
        ]
        if "js" in tool.config.references:
            packages.update({label: True for label in _package_labels(rctx, text, folder, tool.config.companions)})
        values = [(spec, value) for spec in tool.config.references for value in referenced_paths(spec, text)]
        if current in included:
            values += [("neon:includes", value) for value in php_neon_literals(text) if _present(rctx, value, folder)]
        if "phpcs" in tool.config.references and _has_sniffs(rctx, folder):
            values.append(("phpcs", "./Sniffs"))
        for spec, value in values:
            start = "" if spec == "phpcs" and not value.startswith(".") else folder
            missing = ""
            if spec.startswith("std:"):
                value, start, missing = _std_file(rctx, tool, value, file.rpartition("/")[0])
            path = normalized(value, start)
            supplied, problem = provided_reference(tool, value, path)
            problem = problem or missing
            files = []
            if supplied or problem:
                pass
            elif is_unreadable(spec, value):
                problem = "dx reads only a plain path here, no glob, URL, anchor, parameter or code"
            elif path == None:
                problem = "it points outside the repo"
            elif bases_at(path) or path in given:
                files = bases_at(path) or [path]
            elif (path + "/").startswith(_SKIPPED_DIRS[0] + "/"):
                problem = "it is local state that a fresh clone does not have"
            else:
                rctx.watch(rctx.workspace_root.get_child(path))
                files = _files_under(rctx, path)
                if not files:
                    problem = "no such file or directory in the workspace"
                elif spec == "phpcs" and files != [path]:
                    pending += [ruleset for ruleset in files if ruleset == path + "/ruleset.xml"]
                elif files == [path] and not (spec == "phpcs" and path.endswith(".php")):
                    pending.append(path)
                    if spec == "neon:includes" and path.endswith(".php"):
                        included[path] = True
            if problem:
                problems.append("%s: the %s reference `%s` cannot be bound: %s" % (current, tool.id, value, problem))
            found.update({path: True for path in files})
    return tool_binding(file, [path for path in sorted(found) if path != file], problems, packages = sorted(packages))

def owned_root(names, owned):
    """Returns the first of the names that the user owns in the workspace root, or None."""
    return ([name for name in names if name in owned] or [None])[0]

def owned_folders(names, owned):
    """Maps each folder below the root to the first of the names that the user owns in it."""
    folders = {}
    for name in names:
        for path in owned:
            folder, _, base = path.rpartition("/")
            if folder and base == name:
                folders.setdefault(folder, path)
    return folders

def _beside(rctx, config, folder = ""):
    """Lists the first file present of those that a tool takes next to its config in a folder, and watches the absent ones before it."""
    for name in config.beside:
        path = normalized(name, folder)
        file = rctx.workspace_root.get_child(path)
        rctx.watch(file)
        if file.exists and not file.is_dir:
            return [path]
    return []

def _nested_binding(rctx, tool, folder, file, given):
    """Returns the tool_binding() of the config of a folder, with the file beside it."""
    binding = _binding(rctx, tool, file, given)
    return tool_binding(file, binding.data + _beside(rctx, tool.config, folder), binding.problems, packages = binding.packages)

def _bind(rctx, tool, owned):
    """Returns the tool_binding() of a tool, or None when the user owns no config of it and no file beside one. A tool with a root_key matches paths from the folder of its root config, so it gets the root that dx makes instead of None."""
    names = config_candidates(tool.config)
    root = owned_root(names, owned)
    folders = owned_folders(names, owned) if applies_in_folder(tool.config) else {}
    beside = _beside(rctx, tool.config)
    if not root and not folders and not beside and not tool.config.root_key:
        return None
    given = [] if root else [root_name(tool)]
    nested = {folder: _nested_binding(rctx, tool, folder, path, given) for folder, path in folders.items()}
    if root:
        build = _build_text(rctx, "") if tool.config.config_rule else ""
        target = config_target(tool.config.config_rule, root, build) if build else ""
        if target:
            return tool_binding(root, target = target)
        binding = _binding(rctx, tool, root, given)
        return tool_binding(root, binding.data + beside, binding.problems, nested, binding.packages)
    if tool.config.nearest and tool.config.stage_native:
        shipped = tool.config.files[0]
        source = Label("//core/quality/configs/%s:config.%s" % (tool.id, shipped))
        rctx.watch(source)
        rctx.symlink(source, shipped)
        return tool_binding(shipped, beside, [], nested)
    if not root_name(tool):
        return tool_binding(base_path(tool), beside, [], nested)
    rctx.file(root_name(tool), root_text(tool))
    return tool_binding(root_name(tool), [base_path(tool)] + beside, [], nested)

def _link(rctx, path):
    """Puts a file at its workspace path in this repo: a shipped base, or the user's file."""
    if _BASES.get(path) in GENERATED_CONFIGS:
        rctx.file(path, GENERATED_CONFIGS[_BASES[path]], executable = False)
    elif path in _BASES:
        source = Label("//core/quality/configs/%s:%s" % tuple(_BASES[path].split("/", 1)))
        rctx.watch(source)
        rctx.symlink(source, path)
    else:
        rctx.symlink(rctx.workspace_root.get_child(path), path)

def _is_owned(rctx, path):
    """Returns whether a listed config is in the workspace. A clippy config that is there but cannot be followed counts, so that the crates below it fail instead of using the next config."""
    file = rctx.workspace_root.get_child(path)
    if file.exists or file.basename not in CLIPPY_FILES or not file.dirname.exists:
        return file.exists
    return file.basename in [entry.basename for entry in file.dirname.readdir()]

def _go_versions(rctx, owned):
    """Maps the folder of each listed go.mod to the version of its go line."""
    return {
        path.rpartition("/")[0]: go_line_version(rctx.read(rctx.workspace_root.get_child(path)))
        for path in owned
        if path.rpartition("/")[2] == _GO_MOD
    }

def _license_inventory(rctx):
    """Links the workspace license.toml, whose [[inventory]] licenses every <name>.sbom states."""
    file = rctx.workspace_root.get_child("license.toml")
    rctx.watch(file)
    if not file.exists:
        return []
    rctx.symlink(file, "inventory/license.toml")
    return ["inventory/license.toml"]

def _dx_workspace_repo_impl(rctx):
    families = rctx.getenv("DX_FAMILIES")
    given = rctx.getenv("DX_CONFIGS")
    if families != None and given == None:
        fail("an older dx wrote .dx/bazelrc, so it does not list your config files. Run `dx check --apply` and commit .dx/bazelrc.")
    listed = [path for path in (given or "").split(",") if path]
    for path in listed:
        rctx.watch(rctx.workspace_root.get_child(path))
    owned = [path for path in listed if _is_owned(rctx, path)]
    policy = json.decode(rctx.attr.policy)
    configs = {}
    off = []
    clippy_toml = None
    nested_clippy = []
    if families != None:
        policy = layout_policy(families.split(","), policy, owned)
        selected = selected_tools(families.split(","), policy)
        off = off_flags(selected)
        for tool in TOOLS:
            if tool.id not in selected:
                continue
            if tool.config.kind == "flags":
                clippy_toml = owned_root(CLIPPY_FILES, owned)
                nested_clippy = sorted(owned_folders(CLIPPY_FILES, owned).values())
            binding = _bind(rctx, tool, owned)
            if binding:
                configs[tool.id] = binding
    linked = {path: True for path in nested_clippy + ([clippy_toml] if clippy_toml else [])}
    for binding in configs.values():
        for part in [] if binding.target else [binding] + binding.nested.values():
            linked.update({path: True for path in [part.src] + part.data})
    for path in sorted(linked):
        if not rctx.path(path).exists:
            _link(rctx, path)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", workspace_build(configs, policy, clippy_toml, nested_clippy, _go_versions(rctx, owned), _license_inventory(rctx)))
    rctx.file("defs.bzl", workspace_defs(configs, off))
    rctx.file("tool_resolvers.bzl", tool_resolvers_bzl(RESOLVED_TOOLS))
    return rctx.repo_metadata(reproducible = False)

dx_workspace_repo = repository_rule(
    implementation = _dx_workspace_repo_impl,
    attrs = {
        "policy": attr.string(default = "{}", doc = "JSON of the tools of each family that differs from the curated defaults."),
    },
    environ = ["DX_CONFIGS", "DX_FAMILIES"],
    doc = "Binds the policy and the tool configs that `dx` lists in .dx/bazelrc for the families it lists there, and a root config for a tool that needs one; without --repo_env=DX_FAMILIES it binds no config and turns no tool off.",
)
