"""Pure pipeline-construction helpers."""

load(":applicability.bzl", "effective_classes")
load(":policy.bzl", "CAPABILITIES")
load(":sources.bzl", "is_workspace_file")

visibility(["//core/...", "//ocaml/...", "//powershell/...", "//rust/...", "//terraform/...", "//typescript/..."])

_SKIP_TAGS = ["no-" + capability for capability in CAPABILITIES]

_UPSTREAM_SKIP_PREFIX = "dx:"

def authorize_classes(family_selections, class_to_family):
    """Expands per-family tool selections into tool to authorizing classes."""
    family_to_classes = {}
    for class_id in class_to_family.keys():
        family_id = class_to_family[class_id]
        if family_id not in family_to_classes:
            family_to_classes[family_id] = {}
        family_to_classes[family_id][class_id] = True
    authorized = {}
    for family_id in family_selections.keys():
        tools = family_selections[family_id]
        classes = sorted(family_to_classes.get(family_id, {}).keys())
        for tool in tools:
            if tool not in authorized:
                authorized[tool] = {}
            for c in classes:
                authorized[tool][c] = True
    result = {}
    for tool in authorized.keys():
        result[tool] = sorted(authorized[tool].keys())
    return result

def stage_sources(direct_sources, effective_classes):
    """Unions direct-source paths over the effective classes, sorted."""
    seen = {}
    for class_id in effective_classes:
        for path in direct_sources.get(class_id, []):
            seen[path] = True
    return sorted(seen.keys())

def _unknown_tool_error(authorized, adapters):
    """Returns the error for an authorized tool missing from the adapter registry, else empty."""
    for tool in authorized.keys():
        if tool not in adapters:
            return "pipeline: unknown tool '" + tool + "': not in the ruleset adapter registry"
    return ""

def pipeline_tool_error(family_selections, class_to_family, adapters):
    """Returns the error pipeline_stages raises for a selected tool missing from the adapter registry, else empty."""
    return _unknown_tool_error(authorize_classes(family_selections, class_to_family), adapters)

def pipeline_stages(target_classes, capability, family_selections, class_to_family, adapters):
    """Returns the nonempty stages for one target/capability, in ruleset order."""
    authorized = authorize_classes(family_selections, class_to_family)
    error = _unknown_tool_error(authorized, adapters)
    if error != "":
        fail(error)
    stages = []
    for tool in adapters.keys():
        if tool not in authorized:
            continue
        adapter_classes = adapters[tool].get(capability, [])
        effective = effective_classes(target_classes, adapter_classes, authorized[tool])
        if len(effective) > 0:
            stages.append({"classes": effective, "tool": tool})
    return stages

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

def target_subject_classes(target_classes):
    """Canonicalizes target classes for custom-rule subject assertions."""
    seen = {}
    for class_id in target_classes:
        seen[class_id] = True
    return sorted(seen.keys())

def file_subject_paths(direct_sources):
    """Unions direct-source paths for custom-rule file-subject assertions."""
    seen = {}
    for class_id in direct_sources.keys():
        for path in direct_sources[class_id]:
            seen[path] = True
    return sorted(seen.keys())

def depset_subject_paths(depset_lists):
    """Unions depset test doubles for custom-rule depset assertions."""
    seen = {}
    for paths in depset_lists:
        for path in paths:
            seen[path] = True
    return sorted(seen.keys())

def runfiles_subject_paths(checked_paths, runfiles_paths):
    """Unions runfiles for custom-rule runfiles-subject assertions."""
    checked = {}
    for path in checked_paths:
        checked[path] = True
    seen = dict(checked)
    for path in runfiles_paths:
        if path not in checked:
            seen[path] = True
    return sorted(seen.keys())

def aspect_capability_blocked(rule_attr, capability):
    """Reports whether no-<capability> or its upstream marker blocks the aspect."""
    tags = getattr(rule_attr, "tags", [])
    return ("no-" + capability) in tags or (_UPSTREAM_SKIP_PREFIX + "no-" + capability) in tags

def upstream_tags(tags):
    """Keeps user tags in order and rewrites no-<capability> into upstream markers."""
    if tags == None:
        return []
    return [_UPSTREAM_SKIP_PREFIX + tag if tag in _SKIP_TAGS else tag for tag in tags]

def aspect_family_selections(policy, capability):
    """Expands one capability across policy families."""
    return {family_id: getattr(policy.families[family_id], capability) for family_id in policy.families.keys()}

def aspect_direct_maps_or_error(direct_sources, what):
    """Splits provider sources into class/file/path maps, keeping main-repository files only; returns the error instead of failing."""
    direct_files = {}
    direct_paths = {}
    path_to_file = {}
    for class_id in direct_sources.keys():
        files = [f for f in direct_sources[class_id].to_list() if is_workspace_file(f)]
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
    """Keeps, per stage, only the classes its tool owns in this shard, and re-derives the sources.

    A tool several shards register (trivy_config) would otherwise run in every one of them over every class it is selected for.
    """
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

def real_request_stage(tool, classes, sources):
    """Builds one stage entry of the versioned runner request document."""
    return {"classes": classes, "sources": sources, "tool": tool}

def real_request_mapping(workspace, exec_path):
    """Builds one workspace-to-exec mapping of the request document."""
    return {"exec": exec_path, "workspace": workspace}

def real_request_tool_file(mirror_rel, exec_path):
    """Builds one tool file entry of the request document."""
    return {"exec": exec_path, "mirror_rel": mirror_rel}

def real_request_tool_env(key, value):
    """Builds one tool env entry of the request document."""
    return {"key": key, "value": value}

def real_request_tool(binary_path = None, config_rel = None, edition = None, files = [], file_lists = [], dep_lists = [], env = [], upstream = [], search_paths = [], dialect = None, path_tools = [], args = []):
    """Builds one tool entry of the versioned runner request document."""
    entry = {"env": env, "files": files, "upstream": upstream}
    if file_lists:
        entry["file_lists"] = file_lists
    if dep_lists:
        entry["dep_lists"] = dep_lists
    if search_paths:
        entry["search_paths"] = search_paths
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
