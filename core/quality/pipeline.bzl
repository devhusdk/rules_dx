"""Pure pipeline-construction helpers."""

load(":sources.bzl", "CAPABILITIES", "is_workspace_file")

visibility(["//core/...", "//deploy/private", "//kubernetes/...", "//ocaml/...", "//powershell/...", "//rust/...", "//terraform/...", "//tools/testing/conformance", "//typescript/..."])

_SKIP_TAGS = ["no-" + capability for capability in CAPABILITIES]

_SKIP_LINTER_PREFIX = "no-lint-"

UPSTREAM_SKIP_PREFIX = "dx:"

HAS_CHECKS_TAG = "dx-has-checks"

def stage_sources(direct_sources, effective_classes):
    """Unions direct-source paths over the effective classes, sorted."""
    seen = {}
    for class_id in effective_classes:
        for path in direct_sources.get(class_id, []):
            seen[path] = True
    return sorted(seen.keys())

def pipeline_stages(target_classes, capability, family_selections, class_to_family, adapters):
    """Returns the nonempty stages for one target and capability, in ruleset order: a tool runs on a class that its family selects it for and its adapter supports."""
    by_tool = {}
    for class_id in target_classes:
        for tool in family_selections.get(class_to_family.get(class_id), []):
            if class_id in adapters[tool].get(capability, []):
                by_tool.setdefault(tool, {})[class_id] = True
    if len(by_tool) == 0:
        return []
    return [{"classes": sorted(by_tool[tool].keys()), "tool": tool} for tool in adapters if tool in by_tool]

def resolve_pipeline(target_classes, direct_sources, capability, family_selections, class_to_family, adapters):
    """Returns stages with exact source subsets for one target/capability."""
    resolved = []
    for stage in pipeline_stages(target_classes, capability, family_selections, class_to_family, adapters):
        sources = stage_sources(direct_sources, stage["classes"])
        if len(sources) > 0:
            resolved.append({
                "classes": stage["classes"],
                "sources": sources,
                "tool": stage["tool"],
            })
    return resolved

def aspect_capability_blocked(rule_attr, capability):
    """Reports whether no-<capability> or its upstream marker blocks the aspect."""
    tags = getattr(rule_attr, "tags", [])
    return ("no-" + capability) in tags or (UPSTREAM_SKIP_PREFIX + "no-" + capability) in tags

def skipped_linters(tags):
    """Returns the tool of each no-lint-<tool> tag, and of its upstream marker, in order and once."""
    written = [tag.removeprefix(UPSTREAM_SKIP_PREFIX) for tag in tags or []]
    return list({tag.removeprefix(_SKIP_LINTER_PREFIX): True for tag in written if tag.startswith(_SKIP_LINTER_PREFIX)}.keys())

def aspect_skipped_tools(rule_attr, capability):
    """Returns the tools that the tags of the target turn off for the capability. Only lint has tags for one tool."""
    return skipped_linters(getattr(rule_attr, "tags", [])) if capability == "lint" else []

def skip_note(tool, paths, reason):
    """Returns the line dx prints about files a tool skips."""
    return tool + " on " + " ".join(paths) + ": skipped, " + reason

def without_skipped_tools(resolved, tools):
    """Returns the stages without those of the tools that a no-lint-<tool> tag turns off, and a note for each one left out."""
    kept = [stage for stage in resolved if stage["tool"] not in tools]
    notes = [
        skip_note(stage["tool"], stage["sources"], "the target is tagged " + _SKIP_LINTER_PREFIX + stage["tool"])
        for stage in resolved
        if stage["tool"] in tools
    ]
    return kept, notes

def upstream_tags(tags):
    """Keeps user tags in order and rewrites no-<capability> and no-lint-<tool> into upstream markers."""
    if tags == None:
        return []
    return [UPSTREAM_SKIP_PREFIX + tag if tag in _SKIP_TAGS or tag.startswith(_SKIP_LINTER_PREFIX) else tag for tag in tags]

def aspect_direct_maps_or_error(direct_sources, what):
    """Splits provider sources into class/file/path maps, keeping main-repository files only; returns the error instead of failing."""
    direct_files = {}
    direct_paths = {}
    path_to_file = {}
    for class_id in direct_sources.keys():
        files = []
        for f in direct_sources[class_id].to_list():
            if type(f) != "File":
                return ([], {}, {}, {}, what + ": QualitySourcesInfo class '" + class_id + "' holds a non-File member: " + type(f))
            if is_workspace_file(f):
                files.append(f)
        if len(files) == 0:
            continue
        direct_files[class_id] = files
        paths = sorted([f.short_path for f in files])
        direct_paths[class_id] = paths
        for f in files:
            if ".." in f.short_path.split("/"):
                return ([], {}, {}, {}, what + ": source path escapes workspace: '" + f.short_path + "'")
            if f.short_path in path_to_file:
                return ([], {}, {}, {}, what + ": duplicate source path '" + f.short_path + "' across classes; one target/capability pipeline needs one owner per path")
            path_to_file[f.short_path] = f
    return (sorted(direct_files.keys()), direct_files, direct_paths, path_to_file, "")

def aspect_direct_maps(direct_sources, what):
    """Splits provider sources into class/file/path maps, keeping main-repository files only."""
    (target_classes, direct_files, direct_paths, path_to_file, error) = aspect_direct_maps_or_error(direct_sources, what)
    if error != "":
        fail(error)
    return (target_classes, direct_files, direct_paths, path_to_file)

def filter_pipeline_by_tools(resolved, allowed_tools):
    """Keeps only stages whose tool is in allowed_tools."""
    allow = {tool: True for tool in allowed_tools}
    return [stage for stage in resolved if stage["tool"] in allow]

def restrict_pipeline_classes(resolved, tool_classes, direct_paths):
    """Keeps, per stage, only the classes its tool owns in this shard, and re-derives the sources."""
    kept = []
    for stage in resolved:
        owned = tool_classes.get(stage["tool"])
        if owned == None:
            kept.append(stage)
            continue
        classes = [class_id for class_id in stage["classes"] if class_id in owned]
        sources = stage_sources(direct_paths, classes)
        if len(sources) > 0:
            kept.append({"classes": classes, "sources": sources, "tool": stage["tool"]})
    return kept

def harness_pipeline(resolved, tool, own_paths):
    """Keeps inherited test crate sources only in the stage of the delegated tool that reads the harness compile; every other stage keeps the target's own sources."""
    kept = []
    for stage in resolved:
        if stage["tool"] == tool:
            kept.append(stage)
            continue
        sources = stage_sources(own_paths, stage["classes"])
        if len(sources) > 0:
            kept.append({"classes": stage["classes"], "sources": sources, "tool": stage["tool"]})
    return kept

def drop_pipeline_tool(resolved, tool):
    """Drops one target-coupled tool from resolved stages."""
    return [stage for stage in resolved if stage["tool"] != tool]

def ordered_pipeline_paths(resolved):
    """Unions resolved stage sources into sorted workspace paths."""
    union = {}
    for stage in resolved:
        for path in stage["sources"]:
            union[path] = True
    return sorted(union.keys())

def pipeline_inputs_for_paths(ordered_paths, path_to_file):
    """Maps ordered workspace paths to action input files."""
    return [path_to_file[path] for path in ordered_paths if path in path_to_file]

def check_only_sources(stage, direct_files, classes):
    """Returns the paths of a stage whose class is one of the classes."""
    paths = {f.short_path: True for class_id in classes for f in direct_files.get(class_id, [])}
    return [path for path in stage["sources"] if path in paths]

def real_request_stage(tool, classes, sources, check_only = [], config = None):
    """Builds one stage entry of the versioned runner request document; check_only, the sources the tool reports on but never rewrites, and config, the staged config that replaces the tool's own, are written only when set."""
    stage = {"classes": classes, "sources": sources, "tool": tool}
    if config:
        stage["config"] = config
    if check_only:
        stage["check_only"] = check_only
    return stage

def real_request_mapping(workspace, exec_path):
    """Builds one workspace-to-exec mapping of the request document."""
    return {"exec": exec_path, "workspace": workspace}

def real_request_tool_file(mirror_rel, exec_path):
    """Builds one tool file entry of the request document."""
    return {"exec": exec_path, "mirror_rel": mirror_rel}

def real_request_tool_env(key, value):
    """Builds one tool env entry of the request document."""
    return {"key": key, "value": value}

def real_request_tool(binary_path = None, config_rel = None, edition = None, files = [], file_lists = [], dep_lists = [], env = [], upstream = [], search_paths = [], dialect = None, path_tools = [], args = [], classpath_lists = [], search_lists = [], dll_lists = [], name_lists = []):
    """Builds one tool entry of the versioned runner request document."""
    entry = {"env": env, "files": files, "upstream": upstream}
    if file_lists:
        entry["file_lists"] = file_lists
    if dep_lists:
        entry["dep_lists"] = dep_lists
    if dll_lists:
        entry["dll_lists"] = dll_lists
    if classpath_lists:
        entry["classpath_lists"] = classpath_lists
    if search_paths:
        entry["search_paths"] = search_paths
    if search_lists:
        entry["search_lists"] = search_lists
    if name_lists:
        entry["name_lists"] = name_lists
    if path_tools:
        entry["path_tools"] = path_tools
    if args:
        entry["args"] = args
    if binary_path != None:
        entry["binary"] = binary_path
    if config_rel != None:
        entry["config"] = config_rel
    if edition != None:
        entry["edition"] = edition
    if dialect != None:
        entry["dialect"] = dialect
    return entry

def real_request_doc(producer, capability, stages, sources, siblings, resolves, tools, scratch_parent = None, unsafe_fixes = False, resolve_lists = []):
    """Builds the versioned quality-runner request document; resolve_lists and unsafe_fixes are written only when set."""
    doc = {
        "capability": capability,
        "producer": producer,
        "resolves": resolves,
        "schema_version": 1,
        "siblings": siblings,
        "sources": sources,
        "stages": stages,
        "tools": tools,
    }
    if scratch_parent != None:
        doc["scratch_parent"] = scratch_parent
    if resolve_lists:
        doc["resolve_lists"] = resolve_lists
    if unsafe_fixes:
        doc["unsafe_fixes"] = True
    return doc

def prune_tool_generated_sources(resolved, generated_paths, tool):
    """Drops generated paths from one tool's stages, omitting emptied stages."""
    kept = []
    for stage in resolved:
        if stage["tool"] != tool:
            kept.append(stage)
            continue
        sources = [p for p in stage["sources"] if p not in generated_paths]
        if len(sources) > 0:
            pruned = dict(stage)
            pruned["sources"] = sources
            kept.append(pruned)
    return kept

def generated_source_paths(direct_files):
    """Collects non-source (is_source == False) workspace paths."""
    generated = {}
    for class_id in direct_files:
        for f in direct_files[class_id]:
            if not f.is_source:
                generated[f.short_path] = True
    return generated
