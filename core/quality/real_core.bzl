"""The real aspect engine: request building and shard aspects. Families reach it through hooks."""

load("@rules_java//java/common:java_common.bzl", "java_common")
load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load("//core:resources.bzl", "DX_QUALITY_TIERS", "dx_quality_resource_set", "dx_quality_worker_resources")
load("//core/modules:quality_members.bzl", "QUALITY_ATTR_ASPECTS")
load("//core/quality:adapters.bzl", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY")
load("//core/quality:pipeline.bzl", "aspect_capability_blocked", "aspect_direct_maps", "aspect_direct_maps_or_error", "aspect_family_selections", "filter_pipeline_by_tools", "harness_pipeline", "ordered_pipeline_paths", "pipeline_inputs_for_paths", "pipeline_tool_error", "real_request_doc", "real_request_mapping", "real_request_stage", "real_request_tool", "real_request_tool_env", "real_request_tool_file", "resolve_pipeline", "restrict_pipeline_classes")
load("//core/quality:policy.bzl", "CAPABILITIES", "QualityPolicyInfo", "family_section_error")
load("//core/quality:quality_tool.bzl", "quality_tool_binary", "quality_tool_executable", "quality_tool_single_file")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "QualityToolsInfo", "check_direct_sources", "holds_workspace_source", "quality_admits", "upstream_source_class")
load("//core/quality:support.bzl", "support_unpinned_tools", "support_unsupported_reasons")
load("//core/quality:unavailable_tool.bzl", "DxUnavailableToolInfo")
load("//core/quality/private:native_config_impl.bzl", "CONFIG_TOOL_ALIASES", "DxNativeConfigInfo", "bound_config_targets", "collect_native_configs", "missing_required_config_error", "native_config_scratch_rel", "policy_config_targets", "staged_config_rel", "takes_config")

visibility(["//android/...", "//ansible/...", "//bicep/...", "//cc/...", "//cloudformation/...", "//cmake/...", "//core/...", "//d/...", "//dart/...", "//dockerfile/...", "//dotnet/...", "//erlang/...", "//fortran/...", "//go/...", "//haskell/...", "//java/...", "//javascript/...", "//julia/...", "//kotlin/...", "//kubernetes/...", "//lua/...", "//make/...", "//ocaml/...", "//perl/...", "//powershell/...", "//python/...", "//rego/...", "//ruby/...", "//rust/...", "//scala/...", "//sql/...", "//swift/...", "//terraform/...", "//zig/...", "@dx_quality//..."])

_REAL_TOOL_KINDS = ["executable", "file", "setting", "toolchain", "upstream"]

_FLAG_KINDS = ["executable", "file", "setting"]

_TOOL_FLAG_ATTRS = {name: attr.label(default = Label("//config:" + name)) for name in TOOL_DEFAULTS}

_SPLIT_KINDS = ["executable", "file", "setting", "toolchain", "upstream"]

def real_target_tool(rules, defs, tool):
    """A setting tool's wrapper owner: the rules to use, the file that loads them and the tool target."""
    return struct(rules = rules, defs = defs, tool = tool)

def _tool_files_to_run(target, binary, tool, owner, what):
    """Returns the flag's tool, else the one the target carries, with its runfiles."""
    ftr = binary[DefaultInfo].files_to_run
    if ftr != None and ftr.executable != None:
        return struct(files_to_run = ftr, runfiles = binary[DefaultInfo].default_runfiles.files)
    if QualityToolsInfo in target and tool in target[QualityToolsInfo].tools:
        info = target[QualityToolsInfo]
        return struct(files_to_run = info.tools[tool], runfiles = info.runfiles[tool])
    fail(what + ": " + tool + " has no executable; use " + owner.rules + " from " + owner.defs + ", or set --@rules_dx//config:tool_" + tool + "=" + owner.tool)

def real_tool_flag(spec, tool):
    """The name after tool_ of the //config flag a table tool reads."""
    return spec.get("flag", tool)

def _tool_binary(cfg, ctx, tool):
    """The execution-platform target of the tool flag a table tool reads."""
    return quality_tool_binary(getattr(ctx.attr, "_" + tool), real_tool_flag(cfg.tools[tool], tool))

def _fallback_error(what, cfg, tool, why):
    fallback = cfg.tools[tool]["fallback"]
    flag = "--@rules_dx//config:tool_" + real_tool_flag(cfg.tools[tool], tool)
    if fallback.startswith("@"):
        return what + ": " + tool + " " + why + "; set " + flag + "=" + fallback
    return what + ": " + tool + " " + why + "; set " + flag + " to a dx_quality_tool of " + fallback

def _unique(items):
    """Returns items without repeats, in first-seen order."""
    return list({item: True for item in items}.keys())

def real_unavailable_tools(tools, stage_tools, delegated, pinned_counts, marked = {}):
    """Returns the stage tools with no usable artifact here: empty optional pins and marked stubs."""
    return sorted([
        tool
        for tool in _unique(stage_tools)
        if tool not in delegated and (marked.get(tool, False) or (tools[tool]["kind"] == "file" and "fallback" in tools[tool] and pinned_counts.get(tool, 1) == 0))
    ])

def real_skip_notes(tools, reasons):
    """Returns one skip note per unavailable tool, naming the unsupported reason when known."""
    notes = []
    for tool in tools:
        note = tool + ": skipped, no pinned artifact for this execution platform"
        if tool in reasons:
            note += " (" + reasons[tool] + ")"
        notes.append(note)
    return notes

def _real_tool_launch(cfg, target, ctx, stage_tools, delegated, has_toolchain, what):
    """Resolves each launched tool's binary, extra inputs, run tools and env from the tool table.

    Extra inputs stay depsets: a toolchain's or tool's runfiles can be thousands of
    files, and every target and shard would otherwise hold its own flat copy.
    """
    binaries = {}
    extra = {}
    run_tools = []
    env = {}
    hosted = {}
    for tool in _unique(stage_tools):
        spec = cfg.tools[tool]
        kind = spec["kind"]
        if kind == "upstream" or tool in delegated:
            continue
        if kind == "toolchain":
            if has_toolchain:
                binaries[tool] = cfg.toolchain.file(ctx, spec["toolchain_file"])
                extra[tool] = cfg.toolchain.runtime_files(ctx)
            continue
        flag = real_tool_flag(spec, tool)
        tool_target = _tool_binary(cfg, ctx, tool)
        if kind == "file" and "fallback" in spec:
            files = tool_target[DefaultInfo].files.to_list()
            if len(files) != 1:
                fail(_fallback_error(what, cfg, tool, "has no pinned artifact for this execution platform"))
            binaries[tool] = files[0]
        elif kind == "file":
            binaries[tool] = quality_tool_single_file(getattr(ctx.attr, "_" + tool), flag)
            extra[tool] = tool_target[DefaultInfo].default_runfiles.files
        elif kind == "executable":
            if DxUnavailableToolInfo in tool_target:
                fail(what + ": " + tool + " is unavailable on this execution platform")
            binaries[tool] = quality_tool_executable(getattr(ctx.attr, "_" + tool), flag).executable
            if spec.get("extra") == "files":
                extra[tool] = tool_target[DefaultInfo].files
            elif spec.get("extra") == "runfiles":
                extra[tool] = tool_target[DefaultInfo].default_runfiles.files
            if spec.get("run_tool", True):
                run_tools.append((tool, tool_target[DefaultInfo].files_to_run))
            if "jvm_entry" in spec and tool_target.label == Label(TOOL_DEFAULTS["tool_" + flag]):
                hosted[tool] = struct(
                    binary = binaries[tool],
                    entry = spec["jvm_entry"],
                    classpath = tool_target[java_common.JavaRuntimeClasspathInfo].runtime_classpath,
                )
        elif "target_tool" in spec:
            found = _tool_files_to_run(target, tool_target, tool, spec["target_tool"], what)
            binaries[tool] = found.files_to_run.executable
            extra[tool] = found.runfiles
            run_tools.append((tool, found.files_to_run))
        else:
            ftr = tool_target[DefaultInfo].files_to_run
            if ftr == None or ftr.executable == None:
                fail(_fallback_error(what, cfg, tool, "has no executable"))
            binaries[tool] = ftr.executable
            run_tools.append((tool, ftr))
        pairs = [real_request_tool_env(pair[0], pair[1]) for pair in spec.get("env", [])]
        if len(pairs) > 0:
            env[tool] = pairs
    return struct(binaries = binaries, extra = extra, run_tools = run_tools, env = env, hosted = hosted)

def real_config_flag(label):
    """A tool table's config entry: the flag's label, and the attr that reads it."""
    return struct(label = label, attr = attr.label(default = label))

def real_tool_table_shape_error(table, toolchain_files = []):
    """Returns the first broken shape rule in a real tool table, else an empty string."""
    for tool in sorted(table.keys()):
        spec = table[tool]
        prefix = "real aspects: table tool '" + tool + "' "
        if tool not in REAL_ADAPTERS:
            return prefix + "is outside REAL_ADAPTERS"
        if spec.get("resources") not in DX_QUALITY_TIERS:
            return prefix + "names unknown resources tier '" + str(spec.get("resources")) + "'"
        for capability in spec["capabilities"]:
            if capability not in REAL_ADAPTERS[tool]:
                return prefix + "names unwired capability '" + capability + "'"
        kind = spec.get("kind")
        if kind not in _REAL_TOOL_KINDS:
            return prefix + "names unknown kind '" + str(kind) + "'"
        if kind not in _FLAG_KINDS and "flag" in spec:
            return prefix + "must not set a flag for kind '" + kind + "'"
        if takes_config(tool) != ("config" in spec):
            return prefix + ("needs a config attr naming its //config:config_<tool> flag" if takes_config(tool) else "reads no native config and must not set a config attr")
        if "config" in spec and spec["config"].label != "//config:config_" + CONFIG_TOOL_ALIASES.get(tool, tool):
            return prefix + "names config flag '" + str(spec["config"].label) + "', not //config:config_" + CONFIG_TOOL_ALIASES.get(tool, tool)
        if kind == "setting" and ("fallback" in spec) == ("target_tool" in spec):
            return prefix + "needs exactly one of fallback or target_tool"
        if kind not in ["setting", "file"] and "fallback" in spec:
            return prefix + "sets fallback outside the setting and file kinds"
        if kind != "setting" and "target_tool" in spec:
            return prefix + "sets target_tool outside the setting kind"
        if "target_tool" in spec and not all([hasattr(spec["target_tool"], field) for field in ["rules", "defs", "tool"]]):
            return prefix + "has no wrapper owner: target_tool must be real_target_tool(rules, defs, tool)"
        if kind != "executable" and ("extra" in spec or "run_tool" in spec):
            return prefix + "sets extra or run_tool outside the executable kind"
        if "jvm_entry" in spec and (kind != "executable" or spec.get("engine") != "split"):
            return prefix + "sets jvm_entry outside the split engine's executable kind"
        if spec.get("extra", "files") not in ["files", "runfiles"]:
            return prefix + "names unknown extra '" + str(spec.get("extra")) + "'"
        if (kind == "toolchain") != ("toolchain_file" in spec) or ("toolchain_file" in spec and spec["toolchain_file"] not in toolchain_files):
            return prefix + "needs a known toolchain_file exactly when its kind is toolchain"
        for pair in spec.get("env", []):
            if type(pair) != "list" or len(pair) != 2 or type(pair[0]) != "string" or type(pair[1]) != "string":
                return prefix + "has an env entry that is not a pair of strings"
        if spec.get("engine", "runner") not in ["runner", "split"]:
            return prefix + "names unknown engine '" + str(spec.get("engine")) + "'"
        if spec.get("engine") == "split" and kind not in _SPLIT_KINDS:
            return prefix + "runs the split engine outside the " + ", ".join(_SPLIT_KINDS) + " kinds"
        if spec.get("split_typecheck", False) and spec.get("engine") != "split":
            return prefix + "sets split_typecheck without the split engine"
        if "typecheck" in spec["capabilities"] and not spec.get("split_typecheck", False):
            return prefix + "runs typecheck without split_typecheck"
        if spec.get("reads_sources", False) and spec.get("engine") != "split":
            return prefix + "sets reads_sources without the split engine"
        if spec.get("reads_resolves", False) and spec.get("engine") != "split":
            return prefix + "sets reads_resolves without the split engine"
        if spec.get("reads_search_paths", False) and spec.get("engine") != "split":
            return prefix + "sets reads_search_paths without the split engine"
        if spec.get("reads_staged_names", False) and spec.get("engine") != "split":
            return prefix + "sets reads_staged_names without the split engine"
    return ""

_SPLIT_CAPABILITIES = ["format", "lint"]

def _runs_split(spec, capability):
    """Whether the tool's table entry runs the capability through the split engine; typecheck is opt-in per tool."""
    if spec.get("engine") != "split":
        return False
    return capability in _SPLIT_CAPABILITIES or (capability == "typecheck" and spec.get("split_typecheck", False))

_REAL_BASE_ATTRS = {
    "_policy": attr.label(
        default = "//config:workspace",
        providers = [QualityPolicyInfo],
    ),
    "_breaking_against": attr.label(default = "//config:buf_breaking_against", allow_files = True),
    "_runner": attr.label(
        default = "@dx_prebuilt//:quality_runner",
        executable = True,
        cfg = "exec",
        allow_files = True,
    ),
    "_quality_plan": attr.label(
        default = "@dx_prebuilt//:quality_plan",
        executable = True,
        cfg = "exec",
        allow_files = True,
    ),
    "_quality_exec": attr.label(
        default = "@dx_prebuilt//:quality_exec",
        executable = True,
        cfg = "exec",
        allow_files = True,
    ),
    "_jvm_host": attr.label(
        default = "@dx_prebuilt//:jvm_host",
        executable = True,
        cfg = "exec",
        allow_files = True,
    ),
    "_quality_parse": attr.label(
        default = "@dx_prebuilt//:quality_parse",
        executable = True,
        cfg = "exec",
        allow_files = True,
    ),
}

_QUALITY_WORKER = {
    "requires-worker-protocol": "json",
    "supports-path-mapping": "1",
    "supports-multiplex-workers": "1",
    "supports-workers": "1",
}

def quality_execution_requirements(kind):
    """Returns the execution requirements of a quality action: plan, exec, parse and an upstream-only runner are cacheable workers.

    A hosted exec runs JVM tools inside its worker, and they write the process's standard streams
    and logging state, so it is a singleplex worker.
    """
    if kind in ["plan", "exec", "parse", "upstream"]:
        return dict(_QUALITY_WORKER)
    if kind == "hosted":
        return {key: value for (key, value) in _QUALITY_WORKER.items() if key != "supports-multiplex-workers"}
    fail("unknown quality action kind: " + kind)

def quality_split_requirements(kind, mnemonic, tool_paths):
    """Returns the execution requirements of a split action, whose workers only serve actions of its mnemonic and tools; tool-less actions pool under the bare mnemonic."""
    pool = mnemonic + "_" + str(hash(" ".join(tool_paths))) if tool_paths else mnemonic
    return quality_execution_requirements(kind) | {"worker-key-mnemonic": pool}

_PATH_MAPPED = {"supports-path-mapping": "1"}

_REF = "\001"

def _ref(refs, f):
    """Returns a request placeholder that _add_json swaps for the path of f."""
    refs.append(f)
    return _REF + str(len(refs) - 1) + _REF

def _json_path(f):
    return json.encode(f.path)

def _leaf(refs, value):
    """A request value: a File becomes a placeholder for its path, anything else stays."""
    return _ref(refs, value) if type(value) == "File" else value

def _list(lists, segments):
    """Records a list the consuming action expands into its own param file and returns its name in the request."""
    lists.append(segments)
    return "list-" + str(len(lists) - 1)

def _add_json(args, request, format_each):
    """Adds request.doc as JSON lines with every placeholder replaced by its File's path, each line formatted by format_each when set."""
    text = json.encode(request.doc)
    opener = json.encode(_REF)[:-1]
    closer = opener[1:] + "\""
    pieces = text.split(opener)
    args.add_all([pieces[0]], format_each = format_each)
    for piece in pieces[1:]:
        (index, rest) = piece.split(closer, 1)
        args.add_all([request.refs[int(index)]], map_each = _json_path, expand_directories = False, format_each = format_each)
        if rest:
            args.add_all([rest], format_each = format_each)

def _add_request(args, request):
    """Adds the request and its lists to the consuming action's own param file, so they name paths under that action's own path mapping.

    Each piece is one `--json=`, `--list=` or `--line=` argument, so an empty line keeps its place.
    """
    _add_json(args, request, "--json=%s")
    for (index, segments) in enumerate(request.lists):
        args.add("--list=list-" + str(index))
        for segment in segments:
            args.add_all(
                segment.values,
                map_each = segment.map_each,
                format_each = "--line=" + (segment.format_each or "%s"),
                expand_directories = False,
                uniquify = True,
                allow_closure = segment.allow_closure,
            )

def _write_link_request(ctx, output, request):
    """Writes the request JSON unmapped for dx's link check, which reads it outside any action."""
    args = ctx.actions.args()
    args.set_param_file_format("multiline")
    _add_json(args, request, None)
    ctx.actions.write(output, args)

def _worker_args(ctx):
    args = ctx.actions.args()
    args.use_param_file("@%s", use_always = True)
    args.set_param_file_format("multiline")
    return args

def _split_actions(ctx, splits):
    """Runs split shards as one plan, exec and parse per toolchain; a multi-shard batch writes under its shard names.

    Shards whose tools run in the JVM host get their own exec. The actions of a toolchain share one
    input set and tools, so Bazel's path mapping takes the same decision for each and the paths one
    writes are the paths the next one sees.
    """
    capability = splits[0].shard.capability
    batch = "" if len(splits) == 1 else "+".join([split.shard.name for split in splits]) + "/"
    plans = [ctx.actions.declare_file(batch + split.shard.prefix + "-plan.json") for split in splits]
    parse_plans = [ctx.actions.declare_file(batch + split.shard.prefix + "-parse-plan.json") for split in splits]
    captures = [ctx.actions.declare_file(batch + split.shard.prefix + "-capture.json") for split in splits]
    outs = [ctx.actions.declare_file(batch + split.shard.prefix + ".pb") for split in splits]
    by_toolchain = {}
    for (index, split) in enumerate(splits):
        by_toolchain.setdefault(str(split.shard.toolchain), []).append(index)
    for indexes in by_toolchain.values():
        shards = [splits[index].shard for index in indexes]
        names = ", ".join([shard.name for shard in shards])
        hosted = {}
        for shard in shards:
            hosted.update(shard.hosted)
        inputs = depset(transitive = [splits[index].inputs for index in indexes] + [tool.classpath for tool in hosted.values()])
        tools = [tool for shard in shards for tool in shard.tools]
        tool_paths = [tool.executable.path for tool in tools]
        plan_args = _worker_args(ctx)
        for index in indexes:
            plan_args.add("--output", plans[index])
            plan_args.add("--parse-plan", parse_plans[index])
            _add_request(plan_args, splits[index].request)
        ctx.actions.run(
            executable = ctx.executable._quality_plan,
            inputs = inputs,
            tools = tools,
            outputs = [plans[index] for index in indexes] + [parse_plans[index] for index in indexes],
            arguments = [plan_args],
            mnemonic = "DxQualityPlan",
            execution_requirements = quality_split_requirements("plan", "DxQualityPlan", tool_paths),
            resource_set = dx_quality_worker_resources,
            progress_message = "Dx quality plan " + capability + " (" + names + ") %{label}",
        )
        spawned = [index for index in indexes if not splits[index].shard.hosted]
        in_host = [index for index in indexes if splits[index].shard.hosted]
        for (kind, part) in [("exec", spawned), ("hosted", in_host)]:
            if not part:
                continue
            part_shards = [splits[index].shard for index in part]
            run = _exec_run(ctx, kind, [(plans[index], captures[index]) for index in part], hosted, tools)
            ctx.actions.run(
                executable = run.executable,
                inputs = depset([plans[index] for index in part], transitive = [inputs]),
                tools = run.tools,
                outputs = [captures[index] for index in part],
                arguments = [run.args],
                env = run.env,
                mnemonic = part_shards[0].mnemonic,
                execution_requirements = quality_split_requirements(kind, part_shards[0].mnemonic, tool_paths),
                resource_set = dx_quality_resource_set([tier for shard in part_shards for tier in shard.tiers]),
                progress_message = "Dx real quality " + capability + " (" + ", ".join([shard.name for shard in part_shards]) + ") %{label}",
                toolchain = part_shards[0].toolchain,
            )
        parse_args = _worker_args(ctx)
        for index in indexes:
            parse_args.add("--output", outs[index])
            parse_args.add("--capture", captures[index])
            parse_args.add("--parse-plan", parse_plans[index])
            parse_args.add("--shard", splits[index].shard.name)
            _add_request(parse_args, splits[index].request)
        ctx.actions.run(
            executable = ctx.executable._quality_parse,
            inputs = depset([captures[index] for index in indexes] + [parse_plans[index] for index in indexes], transitive = [inputs]),
            tools = tools,
            outputs = [outs[index] for index in indexes],
            arguments = [parse_args],
            mnemonic = "DxQualityParse",
            execution_requirements = quality_split_requirements("parse", "DxQualityParse", tool_paths),
            resource_set = dx_quality_worker_resources,
            progress_message = "Dx quality parse " + capability + " (" + names + ") %{label}",
        )
    return [OutputGroupInfo(dx_results = depset([outs[index]]), **split.groups) for (index, split) in enumerate(splits)]

_HOSTED_ENV = {"LANG": "C.UTF-8", "TZ": "UTC"}

def _exec_run(ctx, kind, pairs, hosted, tools):
    """The executable, arguments, tools and environment of an exec over (plan, capture) pairs.

    A hosted exec is the JVM host running quality_exec, which asks the host to run each hosted
    tool in the host's JVM. The host starts with the locale and time zone quality_exec gives a
    spawned tool, so a hosted tool's defaults match those of the JVM it replaces.
    """
    args = _worker_args(ctx)
    if kind == "exec":
        for (plan, capture) in pairs:
            args.add("--plan", plan)
            args.add("--capture", capture)
        return struct(executable = ctx.executable._quality_exec, args = args, tools = tools, env = {})
    args.add(ctx.executable._quality_exec, format = "exec=%s")
    args.add("arg=--hosted")
    for (plan, capture) in pairs:
        args.add_all(["--plan", plan, "--capture", capture], format_each = "arg=%s")
    for tool in sorted(hosted.keys()):
        args.add(hosted[tool].binary, format = "binary=%s")
        args.add(hosted[tool].entry, format = "entry=%s")
        args.add_joined(hosted[tool].classpath, join_with = "\t", format_joined = "classpath=%s", omit_if_empty = False)
    return struct(
        executable = ctx.executable._jvm_host,
        args = args,
        tools = tools + [ctx.attr._quality_exec[DefaultInfo].files_to_run],
        env = _HOSTED_ENV,
    )

def _real_attrs_for(table, tools):
    """Builds one shard attr set from the attrs in the tool table."""
    return _REAL_BASE_ATTRS | {
        "_" + tool: _TOOL_FLAG_ATTRS["tool_" + real_tool_flag(table[tool], tool)]
        for tool in tools
        if table[tool]["kind"] in _FLAG_KINDS
    } | {
        "_" + tool + "_config": table[tool]["config"].attr
        for tool in tools
        if "config" in table[tool]
    }

def real_resolve_list(files, extensions = [], map_each = None, strip_roots = None):
    """A depset the runner resolves as map_each `workspace<TAB>exec` lines, less the longest strip_roots prefix."""
    return struct(files = files, extensions = extensions, map_each = map_each or _resolve_line, strip_roots = strip_roots)

def real_search_list(values, map_each, keys = None):
    """A depset the runner reads as search paths: map_each, which may be a closure, makes `path` lines, and `key<TAB>path` lines kept for the strings in the keys depset, in its order."""
    return struct(values = values, map_each = map_each, keys = keys)

def real_context(
        resolved = None,
        early_inputs = [],
        resolve_pairs = [],
        resolve_lists = [],
        reserved = [],
        tool_files = [],
        inputs = [],
        transitive_inputs = [],
        late_tool_files = [],
        late_inputs = [],
        late_staged = [],
        dep_lists = [],
        search_lists = [],
        classpath = None,
        upstream = [],
        with_config = None,
        env = [],
        run_tools = [],
        options = {},
        delegated = False):
    """Builds what one tool's context hook hands the core; resolve_lists holds real_resolve_list entries, dep_lists (depset, map_each) pairs, search_lists real_search_list entries, transitive_inputs depsets the tool reads in place, unstaged, and classpath a real_classpath."""
    return struct(
        classpath = classpath,
        resolved = resolved,
        early_inputs = early_inputs,
        resolve_pairs = resolve_pairs,
        resolve_lists = resolve_lists,
        reserved = reserved,
        tool_files = tool_files,
        inputs = inputs,
        transitive_inputs = transitive_inputs,
        late_tool_files = late_tool_files,
        late_inputs = late_inputs,
        late_staged = late_staged,
        dep_lists = dep_lists,
        search_lists = search_lists,
        upstream = upstream,
        with_config = with_config,
        env = env,
        run_tools = run_tools,
        options = options,
        delegated = delegated,
    )

def real_classpath(owned, runtime = [], compile = [], extra = []):
    """A JVM classpath the runner stages as dx-<tool>/aux/<index>-<basename> jars.

    owned lists the target's own jars; runtime, compile and extra are lists of depsets. They
    reach the runner as one lazily written list, and the runner drops the compile jars that
    share a library with an owned or runtime jar, so analysis never flattens the transitive
    classpath.
    """
    return struct(owned = owned, runtime = runtime, compile = compile, extra = extra)

def _classpath_line(f):
    return "%s\t%s\t%s" % (str(f.owner) if f.owner != None else "", f.short_path, f.path)

def _classpath_list(lists, classpath):
    """Lists one `role<TAB>owner<TAB>short_path<TAB>exec` line per classpath jar without flattening the depsets."""
    return _list(lists, [
        struct(values = files, map_each = _classpath_line, format_each = role + "\t%s", allow_closure = False)
        for (role, files) in [
            ("owned", depset(classpath.owned)),
            ("runtime", depset(transitive = classpath.runtime)),
            ("compile", depset(transitive = classpath.compile)),
            ("extra", depset(transitive = classpath.extra)),
        ]
    ])

def _staged_line(f):
    rel = native_config_scratch_rel(f.short_path)
    if rel == None:
        return None
    return rel + "\t" + f.path

def real_exec_line(f):
    """A resolve line naming a staged file by its exec path on both sides, for use with strip_roots."""
    return f.path + "\t" + f.path

def _resolve_line(f):
    if ".." in f.short_path.split("/"):
        return None
    return f.short_path + "\t" + f.path

def _root_line(root):
    if root == ".":
        return None
    return root

def _dll_dir(f):
    if f.extension.lower() != "dll":
        return None
    return f.dirname

def _resolve_list(lists, values, map_each, allow_closure = False):
    """Lists the lines map_each makes from a depset without flattening it."""
    return _list(lists, [struct(values = values, map_each = map_each, format_each = None, allow_closure = allow_closure)])

def _path_tool(refs, helper):
    """Returns the request entry of a (name, file) or (name, file, leading args) path tool."""
    entry = {"binary": _ref(refs, helper[1]), "name": helper[0]}
    if len(helper) > 2:
        entry["args"] = [_leaf(refs, arg) for arg in helper[2]]
    return entry

def _staged_file_list(lists, staged):
    """Lists one `rel<TAB>exec path` line per staged file without flattening the depsets."""
    return _list(lists, [struct(values = files, map_each = _staged_line, format_each = None, allow_closure = False) for files in staged])

def _shard_tools(tools, shard, capability):
    """Lists wired tools for one shard and capability."""
    return sorted([tool for tool in tools if tools[tool]["shard"] == shard and capability in tools[tool]["capabilities"]])

_UNSAFE_FIXES_ATTR = {"unsafe_fixes": attr.string(doc = "Whether the run applies unsafe fixes.", values = ["false", "true"], default = "false")}

def _expand_shard(tools_table, spec):
    """Expands one shard spec into its tools, attrs and toolchain flag."""
    tools = _shard_tools(tools_table, spec["shard"], spec["capability"])
    return spec | {
        "suffix": spec.get("suffix", "-" + spec["shard"]),
        "attrs": _real_attrs_for(tools_table, tools) | spec.get("extra_attrs", {}) | _UNSAFE_FIXES_ATTR,
        "has_toolchain": len([tool for tool in tools if tools_table[tool]["kind"] == "toolchain"]) > 0,
        "tools": tools,
    }

def real_config(tools, shard_specs, hook_order = [], context_hooks = {}, source_recognizers = [], harness_sources = None, toolchain = None, check_policy = False):
    """Bundles the tool table and the family hooks the engine runs."""
    tools = {
        tool: spec if "capabilities" in spec else spec | {"capabilities": sorted(REAL_ADAPTERS[tool].keys())}
        for tool, spec in tools.items()
    }
    shards = {name: _expand_shard(tools, spec) for name, spec in shard_specs.items()}
    return _config_struct(tools, shards, hook_order, context_hooks, source_recognizers, harness_sources, toolchain, check_policy, "")

def _config_struct(tools, shards, hook_order, context_hooks, source_recognizers, harness_sources, toolchain, check_policy, merge_error):
    return struct(
        tools = tools,
        shards = shards,
        wired = {
            capability: sorted([tool for tool in tools if capability in tools[tool]["capabilities"]])
            for capability in ["format", "lint", "typecheck"]
        },
        hook_order = hook_order,
        context_hooks = context_hooks,
        source_recognizers = source_recognizers,
        harness_sources = harness_sources,
        toolchain = toolchain,
        check_policy = check_policy,
        merge_error = merge_error,
    )

_FAMILY_TOOL_FIELDS = ["classes", "shard"]

def _shared_tool_row(spec):
    """The part of a tool row every family that wires the tool must agree on."""
    row = {key: value for key, value in spec.items() if key not in _FAMILY_TOOL_FIELDS}
    if "config" in row:
        row["config"] = row["config"].label
    return row

def _merged_tool(rows):
    """Returns (row, error): one tool's family rows as one row, with the union of their classes."""
    shared = _shared_tool_row(rows[0])
    for spec in rows[1:]:
        if _shared_tool_row(spec) != shared:
            return (None, "differs between families outside classes and shard")
    merged = {key: value for key, value in rows[0].items() if key not in _FAMILY_TOOL_FIELDS}
    if all(["classes" in spec for spec in rows]):
        merged["classes"] = sorted({class_id: True for spec in rows for class_id in spec["classes"]}.keys())
    return (merged, "")

def real_merged_config(cfgs, source_recognizers = [], harness_sources = None, toolchain = None, check_policy = False):
    """Unions family configs: each keeps the shards it expanded, a tool several families wire gets one row with the union of their classes, and no hooks run."""
    rows = {}
    shards = {}
    errors = []
    for cfg in cfgs:
        for name, shard in cfg.shards.items():
            if name in shards:
                errors.append("real aspects: two families declare shard '" + name + "'")
            shards[name] = shard
        for tool, spec in cfg.tools.items():
            rows.setdefault(tool, []).append(spec)
    tools = {}
    for tool in sorted(rows.keys()):
        (merged, error) = _merged_tool(rows[tool])
        if error != "":
            errors.append("real aspects: table tool '" + tool + "' " + error)
            merged = rows[tool][0]
        tools[tool] = merged
    return _config_struct(tools, shards, [], {}, source_recognizers, harness_sources, toolchain, check_policy, errors[0] if errors else "")

def real_in_main_repo(ctx):
    """Propagation predicate that keeps a quality aspect out of external repositories, where it reports nothing."""
    return ctx.rule.label.repo_name == ""

def real_wired_tools(cfg):
    """Maps each capability to the sorted tool names the table wires for it."""
    return {capability: list(tools) for capability, tools in cfg.wired.items()}

_UNPINNED = {capability: support_unpinned_tools(capability) for capability in CAPABILITIES}

def _first_policy_error(cfg, policy, capability, family_ids):
    for family_id in family_ids:
        section = policy.families[family_id]
        error = family_section_error(family_id, capability, getattr(section, capability), section.disabled, cfg.wired[capability], _UNPINNED[capability])
        if error != "":
            return error
    return ""

def real_policy_error(cfg, policy, capability, what):
    """Validates the selected workspace policy for one real capability."""
    if not cfg.check_policy:
        return ""

    if _first_policy_error(cfg, policy, capability, policy.families) == "":
        return ""
    return what + ": " + _first_policy_error(cfg, policy, capability, sorted(policy.families.keys()))

def real_upstream_direct_sources(recognizers, target, ctx):
    """Derives directly owned sources for an ordinary upstream native target."""
    recognized = False
    files = []
    for recognize in recognizers:
        found = recognize(target, ctx)
        if found == None:
            continue
        recognized = True
        if found.error != "":
            if not holds_workspace_source(ctx.rule.files):
                continue
            return (True, {}, found.error)
        files.extend(found.files)
    if not recognized:
        return (False, {}, "")
    buckets = {}
    for f in files:
        if not f.is_source:
            continue
        class_id = upstream_source_class(f.extension)
        if class_id == "":
            continue
        buckets.setdefault(class_id, []).append(f)
    direct_sources = {}
    for class_id in buckets.keys():
        if len(buckets[class_id]) > 0:
            direct_sources[class_id] = depset(buckets[class_id])
    check_direct_sources(direct_sources, str(target.label))
    return (True, direct_sources, "")

_SHARD_CAPABILITIES = ["format", "lint", "typecheck"]

RealClassInfo = provider(
    doc = "One target's quality classification, made once and read by every shard aspect.",
    fields = {
        "direct_files": "class id to the main-repository files it owns",
        "path_to_file": "workspace path to its File",
        "resolved": "capability to its resolved pipeline stages, for each capability no tag blocks",
        "failures": "capability to the message its consumers fail with, for each capability that cannot resolve",
    },
)

_UNCLASSIFIED = RealClassInfo(direct_files = {}, path_to_file = {}, resolved = {}, failures = {})

def real_config_targets(ctx, tools, what):
    """Returns tool ID to the config Target the aspect's target uses: aspect_hints, then the policy, then the tools' config flags."""
    flags = [getattr(ctx.attr, "_" + tool + "_config") for tool in tools if takes_config(tool)]
    return bound_config_targets(ctx.rule.attr, policy_config_targets(ctx.attr._policy[QualityPolicyInfo], flags), what)

def _real_classify_impl(target, ctx):
    if target.label.repo_name != "" or QualitySourcesInfo not in target:
        return [_UNCLASSIFIED]
    capabilities = [capability for capability in _SHARD_CAPABILITIES if not aspect_capability_blocked(ctx.rule.attr, capability)]
    if len(capabilities) == 0:
        return [_UNCLASSIFIED]
    what = "real_aspect (" + str(target.label) + ")"
    (target_classes, direct_files, direct_paths, path_to_file, error) = aspect_direct_maps_or_error(target[QualitySourcesInfo].direct_sources, what)
    if error != "":
        return [RealClassInfo(direct_files = {}, path_to_file = {}, resolved = {}, failures = {capability: error for capability in capabilities})]
    if len(target_classes) == 0:
        return [_UNCLASSIFIED]
    policy = ctx.attr._policy[QualityPolicyInfo]
    resolved = {}
    failures = {}
    for capability in capabilities:
        selections = aspect_family_selections(policy, capability)
        tool_error = pipeline_tool_error(selections, REAL_ADAPTERS)
        if tool_error != "":
            failures[capability] = tool_error
            continue
        resolved[capability] = resolve_pipeline(target_classes, direct_paths, capability, selections, REAL_CLASS_TO_FAMILY, REAL_ADAPTERS)
    return [RealClassInfo(direct_files = direct_files, path_to_file = path_to_file, resolved = resolved, failures = failures)]

def _bundle_admits(ctx):
    return real_in_main_repo(ctx) and quality_admits(ctx)

real_classify_aspect = aspect(
    implementation = _real_classify_impl,
    doc = "Classifies a main-repository target's quality sources once for every shard aspect.",
    attrs = {"_policy": _REAL_BASE_ATTRS["_policy"]},
    propagation_predicate = _bundle_admits,
    provides = [RealClassInfo],
)

def _shared_stages(target, capability):
    """Reads the stages real_classify_aspect resolved for this target and capability."""
    found = target[RealClassInfo]
    failure = found.failures.get(capability, "")
    if failure != "":
        fail(failure)
    resolved = found.resolved.get(capability, [])
    if len(resolved) == 0:
        return ([], None, None)
    return (resolved, found.direct_files, found.path_to_file)

def real_resolved_stages(cfg, target, ctx, capability, what):
    """Resolves one target's pipeline stages for the real shards."""
    policy = ctx.attr._policy[QualityPolicyInfo]
    policy_error = real_policy_error(cfg, policy, capability, what)
    if policy_error != "":
        fail(policy_error)
    if aspect_capability_blocked(ctx.rule.attr, capability):
        return ([], None, None)
    if target.label.repo_name != "":
        return ([], None, None)
    harness = None
    own_paths = {}
    if QualitySourcesInfo in target:
        direct_sources = target[QualitySourcesInfo].direct_sources
        harness = cfg.harness_sources(target, capability, direct_sources) if cfg.harness_sources != None else None
        if harness == None:
            return _shared_stages(target, capability)
        own_paths = aspect_direct_maps(direct_sources, what)[2]
        direct_sources = harness.sources
    else:
        if target.label.name.endswith("_upstream"):
            return ([], None, None)
        (recognized, derived, ownership_error) = real_upstream_direct_sources(cfg.source_recognizers, target, ctx)
        if ownership_error != "":
            fail(what + ": " + ownership_error)
        if not recognized:
            return ([], None, None)
        direct_sources = derived
    (target_classes, direct_files, direct_paths, path_to_file) = aspect_direct_maps(direct_sources, what)
    if len(target_classes) == 0:
        return ([], None, None)
    resolved = resolve_pipeline(target_classes, direct_paths, capability, aspect_family_selections(policy, capability), REAL_CLASS_TO_FAMILY, REAL_ADAPTERS)
    if harness != None:
        resolved = harness_pipeline(resolved, harness.tool, own_paths)
    return (resolved, direct_files, path_to_file)

def _staged(known, ws_path):
    """Returns the File already staged at ws_path in any of the maps, else None."""
    for files in known:
        if ws_path in files:
            return files[ws_path]
    return None

def _real_pipeline_action(cfg, target, ctx, capability, allowed_tools, output_suffix, has_toolchain, shard_name, splits, what):
    (resolved, direct_files, path_to_file) = real_resolved_stages(cfg, target, ctx, capability, what)
    if len(resolved) == 0:
        return []
    resolved = filter_pipeline_by_tools(resolved, allowed_tools)
    if len(resolved) == 0:
        return []
    resolved = restrict_pipeline_classes(
        resolved,
        {tool: spec["classes"] for tool, spec in cfg.tools.items() if "classes" in spec},
        {class_id: [f.short_path for f in files] for class_id, files in direct_files.items()},
    )
    if len(resolved) == 0:
        return []

    shared = struct(path_to_file = path_to_file, direct_files = direct_files, has_toolchain = has_toolchain)
    contexts = {}
    for tool in cfg.hook_order:
        if tool not in [stage["tool"] for stage in resolved]:
            continue
        found = cfg.context_hooks[tool](target, ctx, resolved, capability, what, shared)
        if found.resolved != None:
            resolved = found.resolved
            if len(resolved) == 0:
                return []
        contexts[tool] = found

    stage_tools = [stage["tool"] for stage in resolved]
    delegated = {tool: True for tool, found in contexts.items() if found.delegated}
    pinned_counts = {tool: len(_tool_binary(cfg, ctx, tool)[DefaultInfo].files.to_list()) for tool in stage_tools if cfg.tools[tool]["kind"] == "file" and "fallback" in cfg.tools[tool]}
    marked = {tool: True for tool in stage_tools if cfg.tools[tool]["kind"] in ["executable", "file", "setting"] and DxUnavailableToolInfo in _tool_binary(cfg, ctx, tool)}
    target_unavailable = getattr(target[QualityToolsInfo], "unavailable", []) if QualityToolsInfo in target else []
    for tool in stage_tools:
        if "target_tool" in cfg.tools[tool] and tool in target_unavailable and _tool_binary(cfg, ctx, tool)[DefaultInfo].files_to_run.executable == None:
            marked[tool] = True
    unavailable = real_unavailable_tools(cfg.tools, stage_tools, delegated, pinned_counts, marked)
    skip_groups = {}
    if len(unavailable) > 0:
        resolved = [stage for stage in resolved if stage["tool"] not in unavailable]
        notes = real_skip_notes(unavailable, support_unsupported_reasons(unavailable))
        note_file = ctx.actions.declare_file(target.label.name + "-real-" + capability + output_suffix + "-skips.txt")
        ctx.actions.write(note_file, "\n".join(notes) + "\n")
        skip_groups = {"dx_skips": depset([note_file])}
        if len(resolved) == 0:
            return [OutputGroupInfo(**skip_groups)]
        stage_tools = [stage["tool"] for stage in resolved]
    contexts = {tool: found for tool, found in contexts.items() if tool in stage_tools}

    bound_targets = real_config_targets(ctx, stage_tools, str(target.label))
    configs_by_tool = collect_native_configs([], stage_tools, str(target.label), {tool: t[DxNativeConfigInfo] for tool, t in bound_targets.items()})

    for stage in resolved:
        config_error = missing_required_config_error(stage["tool"], configs_by_tool)
        if config_error != "":
            fail(config_error)

    launch = _real_tool_launch(cfg, target, ctx, stage_tools, delegated, has_toolchain, what)
    tool_binaries = launch.binaries
    tool_extra = launch.extra

    ordered_paths = ordered_pipeline_paths(resolved)
    inputs = pipeline_inputs_for_paths(ordered_paths, path_to_file)
    lists = []

    sibling_pairs = {}
    if ("markdown_check" in stage_tools or "lychee" in stage_tools) and hasattr(ctx.rule.attr, "markdown_siblings"):
        for sibling in ctx.rule.attr.markdown_siblings:
            if hasattr(sibling, "files"):
                sibling_files = sibling.files.to_list()
            else:
                sibling_files = [sibling]
            for f in sibling_files:
                if ".." in f.short_path.split("/"):
                    fail(what + ": sibling path escapes workspace: '" + f.short_path + "'")
                if f.short_path in path_to_file:
                    fail(what + ": sibling '" + f.short_path + "' shadows a checked source; siblings must not shadow sources")
                if f.short_path in sibling_pairs:
                    fail(what + ": duplicate sibling '" + f.short_path + "'; siblings must be unique")
                sibling_pairs[f.short_path] = f

    refs = []
    request_stages = [real_request_stage(stage["tool"], stage["classes"], stage["sources"]) for stage in resolved]
    request_sources = []
    for ws_path in ordered_paths:
        f = path_to_file.get(ws_path)
        if f != None:
            request_sources.append(real_request_mapping(ws_path, _ref(refs, f)))
    request_siblings = []
    for ws_path in sorted(sibling_pairs.keys()):
        f = sibling_pairs[ws_path]
        request_siblings.append(real_request_mapping(ws_path, _ref(refs, f)))
        inputs.append(f)

    resolve_pairs = {}
    request_resolve_lists = []
    staged_inputs = []
    tool_env_entries = launch.env
    run_tools = launch.run_tools
    for tool in cfg.hook_order:
        if tool not in contexts:
            continue
        found = contexts[tool]
        inputs.extend(found.early_inputs)
        for (ws_path, f, strict) in found.resolve_pairs:
            staged_as = _staged([path_to_file, sibling_pairs, resolve_pairs], ws_path)
            if staged_as != None:
                if strict and staged_as != f:
                    fail(what + ": " + tool + " would stage two different files at " + ws_path + ": " + staged_as.path + " and " + f.path)
                continue
            resolve_pairs[ws_path] = f
        for entry in found.resolve_lists:
            request_list = {"extensions": entry.extensions, "list": _resolve_list(lists, entry.files, entry.map_each)}
            if entry.strip_roots != None:
                request_list["strip_roots"] = _resolve_list(lists, entry.strip_roots, _root_line)
            request_resolve_lists.append(request_list)
            staged_inputs.append(entry.files)
        for (ws_path, error) in found.reserved:
            if _staged([path_to_file, sibling_pairs, resolve_pairs], ws_path) != None:
                fail(what + ": " + error)
        if len(found.env) > 0:
            tool_env_entries.setdefault(tool, []).extend(found.env)
        run_tools = run_tools + found.run_tools
    if "buf" in stage_tools and capability == "lint" and hasattr(ctx.attr, "_breaking_against"):
        images = ctx.files._breaking_against
        if len(images) > 1:
            fail(what + ": //config:buf_breaking_against must name one image file, got " + str(len(images)))
        if len(images) == 1:
            tool_env_entries.setdefault("buf", []).append(real_request_tool_env("DX_BUF_BREAKING_AGAINST", _ref(refs, images[0])))
            inputs.append(images[0])
    request_resolves = []
    for ws_path in sorted(resolve_pairs.keys()):
        f = resolve_pairs[ws_path]
        request_resolves.append(real_request_mapping(ws_path, _ref(refs, f)))
        inputs.append(f)

    request_tools = {}
    upstream_inputs = []
    tool_file_inputs = []
    for tool in stage_tools:
        found = contexts.get(tool)
        file_lists = []
        dep_lists = []
        search_lists = []
        classpath_lists = []
        dll_lists = []
        binary_path = None
        if tool not in delegated and cfg.tools[tool]["kind"] != "upstream":
            binary = tool_binaries[tool]
            binary_path = _ref(refs, binary)
            inputs.append(binary)
            if tool in tool_extra:
                staged_inputs.append(tool_extra[tool])
                dll_lists.append(_resolve_list(lists, tool_extra[tool], _dll_dir))
        tool_files = []
        options = {}
        if found != None:
            options = found.options
            tool_files.extend(found.tool_files)
            inputs.extend(found.inputs)
            staged_inputs.extend(found.transitive_inputs)
        config_rel = None
        if tool in configs_by_tool:
            hint = configs_by_tool[tool]
            source_rel = native_config_scratch_rel(hint.config.short_path)
            if source_rel == None:
                fail("native_config (%s): config %s for %s escapes the scratch" % (tool, hint.config.short_path, what))
            config_rel = staged_config_rel(tool, source_rel)
            for f in sorted(hint.closure.to_list(), key = lambda f: f.short_path):
                closure_rel = native_config_scratch_rel(f.short_path)
                if closure_rel == None:
                    fail("native_config (%s): file %s for %s escapes the scratch" % (tool, f.short_path, what))
                if f == hint.config:
                    closure_rel = config_rel
                tool_files.append((closure_rel, f))
                inputs.append(f)
        if found != None:
            if found.with_config != None:
                late = found.with_config(configs_by_tool.get(tool), config_rel)
                tool_files.extend(late.tool_files)
                inputs.extend(late.inputs)
            tool_files.extend(found.late_tool_files)
            inputs.extend(found.late_inputs)
            upstream_inputs.extend(found.upstream)
            if found.late_staged:
                file_lists.append(_staged_file_list(lists, found.late_staged))
                staged_inputs.extend(found.late_staged)
            for (files, map_each) in found.dep_lists:
                dep_lists.append(_resolve_list(lists, files, map_each))
                staged_inputs.append(files)
            for entry in found.search_lists:
                request_list = {"list": _resolve_list(lists, entry.values, entry.map_each, allow_closure = True)}
                if entry.keys != None:
                    request_list["keys"] = _resolve_list(lists, entry.keys, None)
                search_lists.append(request_list)
                staged_inputs.append(entry.values)
            if found.classpath != None:
                classpath_lists.append(_classpath_list(lists, found.classpath))
                inputs.extend(found.classpath.owned)
                staged_inputs.extend(found.classpath.runtime + found.classpath.compile + found.classpath.extra)
        tool_file_inputs.extend([f for (_, f) in tool_files])
        request_tools[tool] = real_request_tool(
            binary_path = binary_path,
            config_rel = config_rel,
            edition = options.get("edition"),
            dialect = options.get("dialect"),
            args = [_leaf(refs, arg) for arg in options.get("args", [])],
            files = [real_request_tool_file(rel, _ref(refs, f)) for (rel, f) in tool_files],
            file_lists = file_lists,
            dep_lists = dep_lists,
            classpath_lists = classpath_lists,
            env = tool_env_entries.get(tool, []),
            upstream = [_ref(refs, f) for f in (found.upstream if found != None else [])],
            search_paths = options.get("search_paths", []),
            search_lists = search_lists,
            dll_lists = dll_lists,
            path_tools = [_path_tool(refs, helper) for helper in options.get("path_tools", [])],
        )

    doc = real_request_doc(
        str(target.label),
        capability,
        request_stages,
        request_sources,
        request_siblings,
        request_resolves,
        request_tools,
        resolve_lists = request_resolve_lists,
        unsafe_fixes = ctx.attr.unsafe_fixes == "true",
    )
    prefix = target.label.name + "-real-" + capability + output_suffix
    request = struct(doc = doc, refs = refs, lists = lists)
    shard = struct(
        capability = capability,
        mnemonic = "DxRealQuality" + capability.capitalize(),
        name = shard_name,
        prefix = prefix,
        resource_set = real_quality_resource_set(cfg, sorted(tool_binaries.keys())),
        tiers = [cfg.tools[tool]["resources"] for tool in sorted(tool_binaries.keys())],
        toolchain = cfg.toolchain.type if has_toolchain else None,
        tools = [ftr for (_, ftr) in run_tools],
        hosted = launch.hosted,
    )
    launches = len(tool_binaries) > 0
    split = launches and all([_runs_split(cfg.tools[tool], capability) for tool in stage_tools])
    groups = dict(skip_groups)
    if "lychee" in stage_tools and capability == "lint":
        link_request = ctx.actions.declare_file(prefix + "-request.json")
        _write_link_request(ctx, link_request, request)
        groups["dx_link_requests"] = depset([link_request])
    all_inputs = depset(tool_file_inputs + upstream_inputs, transitive = [depset(inputs, transitive = staged_inputs)])
    groups["dx_inputs"] = all_inputs
    if split:
        splits.append(struct(
            shard = shard,
            request = request,
            inputs = all_inputs,
            groups = groups,
        ))
        return []
    out = ctx.actions.declare_file(shard.prefix + ".pb")
    args = ctx.actions.args()
    args.use_param_file("@%s", use_always = True)
    args.set_param_file_format("multiline")
    args.add("--output", out)
    args.add("--shard", shard_name)
    _add_request(args, request)
    ctx.actions.run(
        executable = ctx.executable._runner,
        inputs = all_inputs,
        tools = shard.tools,
        outputs = [out],
        arguments = [args],
        mnemonic = shard.mnemonic,
        resource_set = shard.resource_set if launches else dx_quality_worker_resources,
        progress_message = "Dx real quality " + capability + " (" + shard_name + ") %{label}",
        toolchain = shard.toolchain if launches else None,
        execution_requirements = _PATH_MAPPED if launches else quality_execution_requirements("upstream"),
    )

    return [OutputGroupInfo(dx_results = depset([out]), **groups)]

def real_quality_resource_set(cfg, tools):
    """Returns the resource_set callback for the costliest tier among the launched tools."""
    return dx_quality_resource_set([cfg.tools[tool]["resources"] for tool in tools])

def real_tool_table_error(cfg):
    """Validates the real tool table and that a built shard runs every tool capability."""
    if cfg.merge_error != "":
        return cfg.merge_error
    error = real_tool_table_shape_error(cfg.tools, cfg.toolchain.files if cfg.toolchain != None else [])
    if error != "":
        return error
    wired = real_wired_capabilities(cfg)
    for tool in sorted(cfg.tools.keys()):
        if wired.get(tool, []) != sorted(cfg.tools[tool]["capabilities"]):
            return "real aspects: table tool '" + tool + "' has a capability no shard runs"
    return ""

def real_merged_output_groups(groups):
    """Merges the dx_results, dx_skips, dx_link_requests and dx_inputs output groups of several targets."""
    merged = {}
    for name in ["dx_results", "dx_skips", "dx_link_requests", "dx_inputs"]:
        parts = [group[name] for group in groups if name in group]
        if len(parts) > 0:
            merged[name] = depset(transitive = parts)
    return merged

def _workspace_crate(ctx):
    """Returns the in-workspace crate a test rule points at, or None."""
    for name in QUALITY_ATTR_ASPECTS["follows_crate"]:
        crate = getattr(ctx.rule.attr, name, None)
        if type(crate) == "Target" and crate.label.repo_name == "" and OutputGroupInfo in crate:
            return crate
    return None

def real_member(cfg, shards = None, follows_crate = False):
    """Names the shards of one family config a bundle runs; all of them by default."""
    return struct(cfg = cfg, shards = shards, follows_crate = follows_crate)

def _follow_crate(found, ctx):
    """Merges the in-workspace crate's output groups into the format results of a test rule."""
    crate = _workspace_crate(ctx)
    if crate == None:
        return found
    merged = real_merged_output_groups(found + [crate[OutputGroupInfo]])
    if len(merged) == 0:
        return found
    return [OutputGroupInfo(**merged)]

def _shard_impl(cfg, shard_name, target, ctx, splits, what):
    """Runs one shard's pipeline on the target, adding a split shard to splits."""
    shard = cfg.shards[shard_name]
    return _real_pipeline_action(cfg, target, ctx, shard["capability"], shard["tools"], shard["suffix"], shard["has_toolchain"], shard_name, splits, what)

def _live_pairs(pairs):
    """Indexes the pairs by what lets their real_resolved_stages resolve stages or fail."""
    by_tool = {}
    for index, (cfg, name) in enumerate(pairs):
        for tool in cfg.shards[name]["tools"]:
            by_tool.setdefault(tool, []).append(index)
    return struct(
        all = pairs,
        by_tool = by_tool,
        idle = [(cfg, name) for (cfg, name) in pairs if cfg.check_policy],
        harness_indices = [index for index, (cfg, _) in enumerate(pairs) if cfg.check_policy or cfg.harness_sources != None],
        recognized = [(cfg, name) for (cfg, name) in pairs if cfg.check_policy or len(cfg.source_recognizers) > 0],
    )

def _target_pairs(live, target, ctx, capability):
    """Picks the pairs real_resolved_stages can act on for this target, in pair order."""
    if aspect_capability_blocked(ctx.rule.attr, capability) or target.label.repo_name != "":
        return live.idle
    if QualitySourcesInfo in target:
        found = target[RealClassInfo]
        if found.failures.get(capability, "") != "":
            return live.all
        picked = {index: True for index in live.harness_indices}
        for stage in found.resolved.get(capability, []):
            for index in live.by_tool.get(stage["tool"], []):
                picked[index] = True
        return [live.all[index] for index in sorted(picked.keys())]
    if target.label.name.endswith("_upstream"):
        return live.idle
    return live.recognized

_BUNDLE_SHARED_ATTRS = _REAL_BASE_ATTRS.keys() + ["unsafe_fixes"]

def _bundle_shards(capability, members):
    """Lists the (cfg, shard name) pairs of the capability, in member order."""
    pairs = []
    for member in members:
        names = member.shards if member.shards != None else member.cfg.shards.keys()
        pairs += [(member.cfg, name) for name in names if member.cfg.shards[name]["capability"] == capability]
    return pairs

def _shares_tool_attr(name, shard, other):
    """Whether both shards run the tool that the attr name, or its _config attr, stands for."""
    tool = name[1:-len("_config")] if name.endswith("_config") and name[1:-len("_config")] in shard["tools"] else name[1:]
    return name.startswith("_") and tool in shard["tools"] and tool in other["tools"]

def real_bundle_error(capability, members):
    """Returns why the members cannot share one bundle aspect, or an empty string."""
    pairs = _bundle_shards(capability, members)
    if len(pairs) == 0:
        return "needs at least one " + capability + " shard"
    owners = {}
    suffixes = {}
    for (cfg, shard_name) in pairs:
        shard = cfg.shards[shard_name]
        if shard["suffix"] in suffixes:
            return shard_name + " and " + suffixes[shard["suffix"]] + " share the output suffix " + shard["suffix"]
        suffixes[shard["suffix"]] = shard_name
        for name in shard["attrs"]:
            if name in owners and name not in _BUNDLE_SHARED_ATTRS and not _shares_tool_attr(name, shard, owners[name][1]):
                return shard_name + " and " + owners[name][0] + " both declare attr " + name
            owners[name] = (shard_name, shard)
    return ""

def real_merged_toolchains(lists):
    """Unions toolchain type requirements in first-seen order; a type any list requires stays mandatory."""
    order = []
    chosen = {}
    for entries in lists:
        for entry in entries:
            key = str(entry.toolchain_type)
            if key not in chosen:
                order.append(key)
                chosen[key] = entry
            elif getattr(chosen[key], "mandatory", True) == False and getattr(entry, "mandatory", True):
                chosen[key] = entry
    return [chosen[key] for key in order]

def _union_unique(lists):
    out = []
    for values in lists:
        for value in values:
            if value not in out:
                out.append(value)
    return out

def real_make_bundle_aspect(capability, members):
    """Builds one aspect that runs the capability shards of several family members."""
    error = real_bundle_error(capability, members)
    if error != "":
        fail("real_make_bundle_aspect: " + error)
    pairs = _bundle_shards(capability, members)
    shards = [cfg.shards[shard_name] for (cfg, shard_name) in pairs]
    attrs = {}
    for shard in shards:
        attrs |= shard["attrs"]
    follows_crate = capability == "format" and any([member.follows_crate for member in members])
    names = ", ".join([shard_name for (_, shard_name) in pairs])
    live = _live_pairs(pairs)

    def _impl(target, ctx):
        found = []
        splits = []
        run = _target_pairs(live, target, ctx, capability)
        what = "real_aspect (" + str(target.label) + ")"
        for (cfg, shard_name) in run:
            found += _shard_impl(cfg, shard_name, target, ctx, splits, what)
        if len(splits) > 0:
            found += _split_actions(ctx, splits)
        if len(pairs) > 1:
            merged = real_merged_output_groups(found)
            found = [OutputGroupInfo(**merged)] if len(merged) > 0 else []
        return _follow_crate(found, ctx) if follows_crate else found

    return aspect(
        implementation = _impl,
        doc = shards[0]["doc"] if len(shards) == 1 else "Bundle of the " + capability + " shards: " + names + ".",
        attr_aspects = QUALITY_ATTR_ASPECTS["bundle"] + (QUALITY_ATTR_ASPECTS["follows_crate"] if follows_crate else []),
        propagation_predicate = _bundle_admits,
        attrs = attrs,
        toolchains = real_merged_toolchains([shard.get("toolchains", []) for shard in shards]),
        requires = _union_unique([[real_classify_aspect]] + [shard.get("requires", []) for shard in shards]),
        required_aspect_providers = _union_unique([shard.get("required_aspect_providers", []) for shard in shards]),
    )

def real_make_aspect(cfg, shard_name):
    """Builds one shard aspect as a bundle of that shard alone."""
    shard = cfg.shards[shard_name]
    return real_make_bundle_aspect(shard["capability"], [real_member(cfg, [shard_name], shard["capability"] == "format")])

def real_shard_result_stems(cfg):
    """Maps each shard's dx_results stem ("real-" + capability + suffix) to its shard name."""
    return {
        "real-" + shard["capability"] + shard["suffix"]: shard_name
        for shard_name, shard in cfg.shards.items()
    }

def real_wired_capabilities(cfg):
    """Maps each tool to the sorted capabilities a built shard aspect runs for it."""
    wired = {}
    for shard in cfg.shards.values():
        for tool in shard["tools"]:
            if shard["capability"] not in wired.setdefault(tool, []):
                wired[tool].append(shard["capability"])
    return {tool: sorted(caps) for tool, caps in wired.items()}
