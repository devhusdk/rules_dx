"""Native-config providers and helpers shared by the quality rules."""

load("@dx_lang_settings//:families.bzl", "FAMILIES")
load("//core/quality:root_config.bzl", "BASES_DIR", "shipped_files")
load("//core/quality:tool_defs.bzl", "applies_in_folder")
load("//core/quality:tools.bzl", "TOOLS")

visibility(["//cc/private", "//cc/private/quality", "//config/...", "//core/quality/...", "//dart/private/quality", "//dotnet/private/quality", "//flatbuffers/private/quality", "//go/private", "//javascript/private/quality"])

DxNativeConfigInfo = provider(
    doc = "One tool-owned native config file plus its checked-in closure.",
    fields = {
        "closure": "depset[File]: config plus every data file the tool reaches.",
        "config": "File: the tool-owned config file passed to the adapter.",
        "nested": "list[struct(file, folders)]: configs below the root and what they reach, each with the folders whose sources need it.",
        "packages": "list[struct(files, folders, link)]: npm packages the configs import: a depset with all their files, the folders whose sources need them (\"\" for all), and the File of the link in node_modules.",
        "tool_id": "str: stable built-in tool identifier from REAL_ADAPTERS.",
    },
)

DxClangTidyProfileInfo = provider(
    doc = "A clang-tidy config a target uses in place of the shipped config, plus checks to turn off.",
    fields = {
        "config": "File: the clang-tidy config file.",
        "disabled_checks": "list[str]: check names turned off on top of the config.",
    },
)

CONFIG_TOOL_ALIASES = {"helm": "kubeconform"}

_NATIVE_CONFIG_SUFFIXES = {tool.id: tool.config.suffixes for tool in TOOLS if tool.config.suffixes}

def _native_config_suffix_error(tool_id, config_path, wants):
    if len(wants) == 1:
        return ("native_config (" + tool_id + "): src must end in '" + wants[0] +
                "', got " + config_path)
    quoted = ["'" + want + "'" for want in wants]
    return ("native_config (" + tool_id + "): src must end in one of " +
            ", ".join(quoted) + ", got " + config_path)

_STAGED_CONFIG_FILES = {tool.id: tool.config.files for tool in TOOLS if tool.config.stage_native and tool.config.files}

_BASE_DIRS = {tool.id: tool.config.config_dir or tool.id for tool in TOOLS if tool.config.binds_base}

_LISTS_FINDINGS = {tool.id: True for tool in TOOLS if tool.config.lists_findings}

_SHIPPED_SOURCES = {path: "core/quality/configs/" + shipped for tool in TOOLS for path, shipped in shipped_files(tool).items()}

def shipped_source_rel(config):
    """Returns the workspace path of the file that a config File is the @dx_workspace copy of, or None."""
    return _SHIPPED_SOURCES.get(native_config_scratch_rel(config.short_path))

def lists_findings(tool_id):
    """Returns whether a tool's config quotes the text the tool reports, so the tool must not check its own config."""
    return tool_id in _LISTS_FINDINGS

_FORMAT_NEEDS_CONFIG = {tool.id: True for tool in TOOLS if tool.config.format_needs_config}

_FOLDER_FORMATTERS = {tool.id: True for tool in TOOLS if list(tool.adapters) == ["format"] and applies_in_folder(tool.config)}

def format_needs_config(tool_id):
    """Returns whether a tool formats only targets that have a config of it."""
    return tool_id in _FORMAT_NEEDS_CONFIG

def base_dirs():
    """Returns tool ID to its directory under core/quality/configs for every tool whose shipped config is bound as its base."""
    return _BASE_DIRS

def config_tool_ids():
    """Returns the sorted tool IDs that read a native config, each with a //config:config_<tool> flag."""
    return sorted({tool: True for tool in list(_NATIVE_CONFIG_SUFFIXES.keys()) + list(_BASE_DIRS.keys())}.keys())

def takes_config(tool_id):
    """Whether a tool reads a native config, its own or the one CONFIG_TOOL_ALIASES names."""
    source = CONFIG_TOOL_ALIASES.get(tool_id, tool_id)
    return source in _NATIVE_CONFIG_SUFFIXES or source in _BASE_DIRS

def staged_config_rel(tool_id, config_rel):
    """Returns where a bound config is staged: unchanged, except that a stage_native tool gets one of its own file names."""
    names = _STAGED_CONFIG_FILES.get(CONFIG_TOOL_ALIASES.get(tool_id, tool_id))
    directory, slash, base = config_rel.rpartition("/")
    if names == None or base in names:
        return config_rel
    extension = base.rpartition(".")[2]
    same = [name for name in names if name.rpartition(".")[2] == extension]
    return directory + slash + (same or names)[0]

def preferred_config_rels(tool_id, config_rel):
    """Returns the paths that a stage_native tool would read instead of a config staged at config_rel."""
    names = _STAGED_CONFIG_FILES.get(CONFIG_TOOL_ALIASES.get(tool_id, tool_id), [])
    directory, slash, base = config_rel.rpartition("/")
    return [directory + slash + name for name in names[:names.index(base)]] if base in names else []

WORKSPACE_FILES_ROOT = "../%s/" % Label("@dx_workspace//:BUILD.bazel").repo_name

def native_config_scratch_rel(short_path):
    """Maps a short_path to a scratch-relative path ('../repo/p' -> '_external/repo/p', a file of @dx_workspace to its workspace path), or None if it still escapes."""
    rel = short_path.removeprefix(WORKSPACE_FILES_ROOT)
    if rel.startswith("../"):
        rel = "_external/" + rel[3:]
    if ".." in rel.split("/"):
        return None
    return rel

_NEAREST_FILES = {tool.id: tool.config.files for tool in TOOLS if tool.config.nearest and not tool.config.stage_native}

def nearest_config(tool_id, nested, path):
    """Returns the File of the nested config closest above a workspace path, or None when the tool's own config applies or the tool finds its config itself."""
    names = _NEAREST_FILES.get(tool_id, [])
    found = None
    depth = 0
    for entry in nested:
        folder, _, name = native_config_scratch_rel(entry.file.short_path).rpartition("/")
        if name in names and path.startswith(folder + "/") and len(folder) > depth:
            found = entry.file
            depth = len(folder)
    return found

def nearest_stages(stage, nested):
    """Splits a stage into one per config that its sources run on, each with the staged path of a nested config under config."""
    groups = {}
    for path in stage["sources"]:
        file = nearest_config(stage["tool"], nested, path)
        groups.setdefault(native_config_scratch_rel(file.short_path) if file else None, []).append(path)
    return [dict(stage, config = config, sources = sources) for config, sources in groups.items()]

def is_shipped_base(config):
    """Returns whether a config File is the copy of a shipped base that @dx_workspace links for a tool without a root config."""
    return native_config_scratch_rel(config.short_path).startswith(BASES_DIR + "/")

def native_config_error(tool_id, config_path, config_is_source, data, allow_generated = False):
    """Returns the validation error for a native config, or "" when valid."""
    if tool_id not in _NATIVE_CONFIG_SUFFIXES:
        return ("native_config: unknown tool '" + tool_id + "': want one of " +
                ", ".join(sorted(_NATIVE_CONFIG_SUFFIXES.keys())))
    if config_path == "":
        return "native_config (" + tool_id + "): src is required"
    if not config_is_source and not allow_generated:
        return ("native_config (" + tool_id + "): src must be a checked-in " +
                "source file, got generated " + config_path)
    wants = _NATIVE_CONFIG_SUFFIXES[tool_id]
    accepted = [want for want in wants if config_path.endswith(want)]
    if len(accepted) == 0:
        return _native_config_suffix_error(tool_id, config_path, wants)
    for entry in data:
        if not entry.is_source and not allow_generated:
            return ("native_config (" + tool_id + "): data must be " +
                    "checked-in source files, got generated " + entry.path)
    return ""

def collect_native_configs(hints, stage_tools, what, defaults = {}):
    """Resolves aspect hints, then the policy defaults, to the configs for a pipeline's stage tools."""
    by_tool = {}
    for hint in hints:
        if hint.tool_id in by_tool:
            fail("native_config (" + what + "): duplicate aspect_hints " +
                 "for tool '" + hint.tool_id + "'")
        by_tool[hint.tool_id] = hint
    resolved = {}
    for tool in stage_tools:
        source = CONFIG_TOOL_ALIASES.get(tool, tool)
        if source in by_tool:
            resolved[tool] = by_tool[source]
        elif source in defaults:
            resolved[tool] = defaults[source]
    return resolved

def policy_config_targets(policy, flags):
    """Returns tool ID to the config Target the policy binds, else the config flag's when the policy takes the shipped bases."""
    configs = {}
    if policy.shipped_bases:
        for flag in flags:
            if DxNativeConfigInfo in flag:
                configs[flag[DxNativeConfigInfo].tool_id] = flag
    configs.update(policy.configs)
    return configs

def bound_config_targets(rule_attr, policy_configs, what, folder_configs = FAMILIES != ""):
    """Returns tool ID to the config Target a rule uses: its aspect_hints first, then the policy. With folder_configs, which @dx_workspace binds only for the languages in DX_FAMILIES, a hint cannot bind a config of a tool that only formats and reads configs in folders."""
    hinted = {}
    for hint_target in getattr(rule_attr, "aspect_hints", []):
        if DxNativeConfigInfo not in hint_target:
            continue
        tool_id = hint_target[DxNativeConfigInfo].tool_id
        if tool_id in hinted:
            fail("native_config (" + what + "): duplicate aspect_hints " +
                 "for tool '" + tool_id + "'")
        if folder_configs and tool_id in _FOLDER_FORMATTERS:
            fail("native_config (" + what + "): aspect_hints cannot bind a config of the formatter '" + tool_id + "'. " +
                 "Remove " + str(hint_target.label) + " from aspect_hints, and put its file, under the name the tool looks for, in the folder of the sources or tag the target no-format")
        hinted[tool_id] = hint_target
    return policy_configs | hinted
