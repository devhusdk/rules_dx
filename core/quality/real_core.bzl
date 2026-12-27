"""The real aspect engine: request building and shard aspects. Families reach it through hooks."""

load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load("//core:resources.bzl", "DX_QUALITY_TIERS", "dx_quality_resource_set", "dx_quality_worker_resources")
load("//core/modules:quality_members.bzl", "QUALITY_ATTR_ASPECTS")
load("//core/quality:adapters.bzl", "CHECK_ONLY_CLASSES", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY", "UNSAFE_FIX_TOOLS")
load("//core/quality:hosted_env.bzl", "HOSTED_ENV")
load("//core/quality:pipeline.bzl", "HAS_CHECKS_TAG", "aspect_capability_blocked", "aspect_direct_maps", "aspect_direct_maps_or_error", "check_only_sources", "filter_pipeline_by_tools", "harness_pipeline", "ordered_pipeline_paths", "pipeline_inputs_for_paths", "real_request_doc", "real_request_mapping", "real_request_stage", "real_request_tool", "real_request_tool_env", "real_request_tool_file", "resolve_pipeline", "restrict_pipeline_classes", "stage_sources")
load("//core/quality:policy.bzl", "QualityPolicyInfo", "family_section_error")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target", "quality_tool_binary", "quality_tool_executable", "quality_tool_hosted_jars", "quality_tool_single_file")
load("//core/quality:sources.bzl", "CAPABILITIES", "OWN_REPO", "QualitySourcesInfo", "QualityToolsInfo", "check_direct_sources", "holds_workspace_source", "language_source_class", "own_source_files", "quality_admits", "spec_extensions", "spec_source_files", "unregistered_kind", "upstream_source_class")
load("//core/quality:support.bzl", "support_unpinned_tools", "support_unsupported_reasons")
load("//core/quality:unavailable_tool.bzl", "DxUnavailableToolInfo")
load("//core/quality/private:native_config_impl.bzl", "CONFIG_TOOL_ALIASES", "DxNativeConfigInfo", "bound_config_targets", "collect_native_configs", "lists_findings", "native_config_scratch_rel", "policy_config_targets", "preferred_config_rels", "staged_config_rel", "takes_config")

visibility(["//android/...", "//ansible/...", "//avro/...", "//bicep/...", "//capnproto/...", "//cc/...", "//cloudformation/...", "//cmake/...", "//core/...", "//d/...", "//dart/...", "//dockerfile/...", "//dotnet/...", "//erlang/...", "//flatbuffers/...", "//fortran/...", "//go/...", "//haskell/...", "//java/...", "//javascript/...", "//julia/...", "//kotlin/...", "//kubernetes/...", "//lua/...", "//make/...", "//ocaml/...", "//perl/...", "//php/...", "//powershell/...", "//python/...", "//qt/...", "//rego/...", "//ruby/...", "//rust/...", "//scala/...", "//sql/...", "//swift/...", "//terraform/...", "//thrift/...", "//zig/...", "@dx_quality//..."])

_REAL_TOOL_KINDS = ["executable", "file", "setting", "toolchain", "upstream"]

_FLAG_KINDS = ["executable", "file", "setting"]

_TOOL_FLAG_ATTRS = {name: attr.label(default = Label("//config:" + name)) for name in TOOL_DEFAULTS}

def real_target_tool(rules, defs, tool):
    """A setting tool's wrapper owner: the rules to use, the file that loads them and the tool target."""
    return struct(rules = rules, defs = defs, tool = tool)

def _tool_files_to_run(target, binary, tool, owner, what):
    """Returns the flag's tool, else the one the target carries, with its runfiles."""
    ftr = binary[DefaultInfo].files_to_run
    if ftr != None and ftr.executable != None:
        return struct(files = binary[DefaultInfo].files, files_to_run = ftr, runfiles = binary[DefaultInfo].default_runfiles.files)
    if QualityToolsInfo in target and tool in target[QualityToolsInfo].tools:
        info = target[QualityToolsInfo]
        return struct(files = info.files[tool], files_to_run = info.tools[tool], runfiles = info.runfiles[tool])
    fail(what + ": " + tool + " has no executable; use " + owner.rules + " from " + owner.defs + ", or set --@rules_dx//config:tool_" + tool + "=" + owner.tool)

def real_run_tool(files_to_run, files = depset()):
    """A tool the exec launches: its FilesToRunProvider and the default outputs that come with it."""
    return struct(files = files, files_to_run = files_to_run)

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

def real_skip_notes(tools, reasons, messages = {}):
    """Returns one skip note per unavailable tool: its stub's message, or the unsupported reason when known."""
    notes = []
    for tool in tools:
        if tool in messages:
            notes.append(tool + ": skipped, " + messages[tool])
            continue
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
                extra[tool] = cfg.toolchain.runtime_files(ctx, spec["toolchain_file"])
            continue
        flag = real_tool_flag(spec, tool)
        tool_target = _tool_binary(cfg, ctx, tool)
        if kind == "file":
            if "fallback" in spec:
                files = tool_target[DefaultInfo].files.to_list()
                if len(files) != 1:
                    fail(_fallback_error(what, cfg, tool, "has no pinned artifact for this execution platform"))
                binaries[tool] = files[0]
            else:
                binaries[tool] = quality_tool_single_file(getattr(ctx.attr, "_" + tool), flag)
            extra[tool] = tool_target[DefaultInfo].default_runfiles.files
        elif kind == "executable":
            binaries[tool] = quality_tool_executable(getattr(ctx.attr, "_" + tool), flag).executable
            if spec.get("extra") == "files":
                extra[tool] = tool_target[DefaultInfo].files
            if spec.get("run_tool", True):
                run_tools.append(real_run_tool(tool_target[DefaultInfo].files_to_run, tool_target[DefaultInfo].files))
            hosted_jars = quality_tool_hosted_jars(getattr(ctx.attr, "_" + tool))
            if "jvm_entry" in spec and hosted_jars:
                hosted[tool] = struct(binary = binaries[tool], entry = spec["jvm_entry"], classpath = hosted_jars)
        elif "target_tool" in spec:
            found = _tool_files_to_run(target, tool_target, tool, spec["target_tool"], what)
            binaries[tool] = found.files_to_run.executable
            extra[tool] = found.runfiles
            run_tools.append(real_run_tool(found.files_to_run, found.files))
        else:
            ftr = tool_target[DefaultInfo].files_to_run
            if ftr == None or ftr.executable == None:
                fail(_fallback_error(what, cfg, tool, "has no executable"))
            binaries[tool] = ftr.executable
            run_tools.append(real_run_tool(ftr, tool_target[DefaultInfo].files))
        pairs = [real_request_tool_env(pair[0], pair[1]) for pair in spec.get("env", [])]
        if len(pairs) > 0:
            env[tool] = pairs
    return struct(binaries = binaries, extra = extra, run_tools = run_tools, env = env, hosted = hosted)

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
        if "jvm_entry" in spec and kind != "executable":
            return prefix + "sets jvm_entry outside the executable kind"
        if spec.get("extra", "files") != "files":
            return prefix + "names unknown extra '" + str(spec.get("extra")) + "'"
        if (kind == "toolchain") != ("toolchain_file" in spec) or ("toolchain_file" in spec and spec["toolchain_file"] not in toolchain_files):
            return prefix + "needs a known toolchain_file exactly when its kind is toolchain"
        for pair in spec.get("env", []):
            if type(pair) != "list" or len(pair) != 2 or type(pair[0]) != "string" or type(pair[1]) != "string":
                return prefix + "has an env entry that is not a pair of strings"
    return ""

_REAL_BASE_ATTRS = {
    "_policy": attr.label(
        default = "//config:workspace",
        providers = [QualityPolicyInfo],
    ),
    "_breaking_against": attr.label(default = "//config:buf_breaking_against", allow_files = True),
    "_quality_plan": helper_attr("quality_plan"),
    "_quality_exec": helper_attr("quality_exec"),
    "_quality_parse": helper_attr("quality_parse"),
}

_JVM_HOST_ATTRS = {
    "_jvm_host": helper_attr("jvm_host"),
}

_QUALITY_WORKER = {
    "requires-worker-protocol": "json",
    "supports-path-mapping": "1",
    "supports-multiplex-workers": "1",
    "supports-workers": "1",
}

def quality_execution_requirements(kind):
    """Returns the execution requirements of a quality action: plan, exec and parse are cacheable workers.

    A hosted exec runs JVM tools inside its worker, and they write the process's standard streams
    and logging state, so it is a singleplex worker.
    """
    if kind in ["plan", "exec", "parse"]:
        return dict(_QUALITY_WORKER)
    if kind == "hosted":
        return {key: value for (key, value) in _QUALITY_WORKER.items() if key != "supports-multiplex-workers"}
    fail("unknown quality action kind: " + kind)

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

    Shards whose tools run in the JVM host get their own exec. Only the exec launches the tools. The plan
    names a tool's binary and runtime files and the parse reads the tool's captured output, so both leave
    out the source files among them and declare no tool: Bazel keys a worker on its action's tools, and
    one plan worker and one parse worker then serve every tool. The actions of a toolchain share every
    generated file but the runfiles trees of the tools, so Bazel's path mapping, which looks at no
    source file, takes the same decision for each and the paths one writes are the paths the next one sees.

    The exec of the spawned shards takes only their own inputs when all of them are source files. An edit of
    a dependency that a hosted shard reads then leaves it cached. Path mapping never changes the path of a
    source file, so the plan of these shards names the same paths whatever Bazel decides for each action.
    A shard with a generated input keeps the shared inputs, because its plan and its exec could disagree.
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
        classpaths = [tool.classpath for tool in hosted.values()]
        plan_inputs = depset(transitive = [splits[index].plan_inputs for index in indexes] + classpaths)
        inputs = depset(transitive = [splits[index].inputs for index in indexes] + classpaths)
        tools = [tool for shard in shards for tool in shard.tools]
        plan_args = _worker_args(ctx)
        for index in indexes:
            plan_args.add("--output", plans[index])
            plan_args.add("--parse-plan", parse_plans[index])
            _add_request(plan_args, splits[index].request)
        ctx.actions.run(
            executable = helper_target(ctx.attr._quality_plan).files_to_run,
            inputs = plan_inputs,
            outputs = [plans[index] for index in indexes] + [parse_plans[index] for index in indexes],
            arguments = ["quality_plan", plan_args],
            mnemonic = "DxQualityPlan",
            execution_requirements = quality_execution_requirements("plan"),
            resource_set = dx_quality_worker_resources,
            progress_message = "Dx quality plan " + capability + " (" + names + ") %{label}",
        )
        spawned = [index for index in indexes if not splits[index].shard.hosted]
        in_host = [index for index in indexes if splits[index].shard.hosted]
        for (kind, part) in [("exec", spawned), ("hosted", in_host)]:
            if not part:
                continue
            part_shards = [splits[index].shard for index in part]
            own = kind == "exec" and all([splits[index].only_sources for index in part])
            part_inputs = depset(transitive = [splits[index].inputs for index in part]) if own else inputs
            part_tools = [tool for shard in part_shards for tool in shard.tools] if own else tools
            run = _exec_run(ctx, kind, [(plans[index], captures[index]) for index in part], hosted, part_tools)
            ctx.actions.run(
                executable = run.executable,
                inputs = depset([plans[index] for index in part], transitive = [part_inputs]),
                tools = run.tools,
                outputs = [captures[index] for index in part],
                arguments = run.args,
                env = run.env,
                mnemonic = part_shards[0].mnemonic,
                execution_requirements = quality_execution_requirements(kind),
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
        ctx.actions.run(
            executable = helper_target(ctx.attr._quality_parse).files_to_run,
            inputs = depset([captures[index] for index in indexes] + [parse_plans[index] for index in indexes], transitive = [plan_inputs]),
            outputs = [outs[index] for index in indexes],
            arguments = ["quality_parse", parse_args],
            mnemonic = "DxQualityParse",
            execution_requirements = quality_execution_requirements("parse"),
            resource_set = dx_quality_worker_resources,
            progress_message = "Dx quality parse " + capability + " (" + names + ") %{label}",
        )
    return [_result_groups(split, outs[index]) for (index, split) in enumerate(splits)]

def _result_groups(run, out):
    """Puts the result of one run in each result group that it answers."""
    return OutputGroupInfo(**{name: depset([out]) for name in run.results})

def _exec_run(ctx, kind, pairs, hosted, tools):
    """The executable, arguments, tools and environment of an exec over (plan, capture) pairs.

    A hosted exec is the JVM host running quality_exec, which asks the host to run each hosted
    tool in the host's JVM. The host starts with the fixed environment quality_exec gives a
    spawned tool, so a hosted tool's defaults match those of the JVM it replaces.
    """
    quality_exec = helper_target(ctx.attr._quality_exec).files_to_run
    args = _worker_args(ctx)
    if kind == "exec":
        for (plan, capture) in pairs:
            args.add("--plan", plan)
            args.add("--capture", capture)
        return struct(executable = quality_exec, args = [args], tools = tools, env = {})
    args.add(quality_exec.executable, format = "exec=%s")
    args.add("--hosted", format = "arg=%s")
    for (plan, capture) in pairs:
        args.add_all(["--plan", plan, "--capture", capture], format_each = "arg=%s")
    for tool in sorted(hosted.keys()):
        args.add(hosted[tool].binary, format = "binary=%s")
        args.add(hosted[tool].entry, format = "entry=%s")
        args.add_joined(hosted[tool].classpath, join_with = "\t", format_joined = "classpath=%s", omit_if_empty = False)
    return struct(
        executable = helper_target(ctx.attr._jvm_host).files_to_run,
        args = [args],
        tools = tools + [quality_exec],
        env = HOSTED_ENV,
    )

def _real_attrs_for(table, tools):
    """Builds one shard attr set from the attrs in the tool table; only a shard that hosts a JVM tool depends on the JVM host, whose toolchain fetches a JDK."""
    host = _JVM_HOST_ATTRS if any(["jvm_entry" in table[tool] for tool in tools]) else {}
    return _REAL_BASE_ATTRS | host | {
        "_" + tool: _TOOL_FLAG_ATTRS["tool_" + real_tool_flag(table[tool], tool)]
        for tool in tools
        if table[tool]["kind"] in _FLAG_KINDS
    } | {
        "_" + tool + "_config": attr.label(default = "//config:config_" + CONFIG_TOOL_ALIASES.get(tool, tool))
        for tool in tools
        if takes_config(tool)
    }

def real_resolve_list(files, extensions = [], map_each = None, strip_roots = None, entries = None):
    """A depset the runner resolves as map_each `workspace<TAB>exec` lines, less the longest strip_roots prefix; map_each reads entries, a depset describing the files, when given."""
    return struct(files = files, entries = entries or files, extensions = extensions, map_each = map_each or _resolve_line, strip_roots = strip_roots)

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
        delegated = False,
        notes = [],
        note_files = []):
    """Builds what one tool's context hook hands the core; resolve_lists holds real_resolve_list entries, dep_lists (depset, map_each) pairs, search_lists real_search_list entries, transitive_inputs depsets the tool reads in place, unstaged, classpath a real_classpath, notes the lines dx prints about files the tool skips, and note_files files with such lines that an action writes."""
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
        notes = notes,
        note_files = note_files,
    )

def real_classpath(owned, runtime = [], compile = [], extra = [], fallback = []):
    """A JVM classpath the runner stages as dx-<tool>/aux/<index>-<basename> jars.

    owned lists the target's own jars; the others are lists of depsets. They
    reach the runner as one lazily written list, and the runner drops the compile jars that
    share a library with an owned or runtime jar, so analysis never flattens the transitive
    classpath. Tools take a class from the first jar that has it: the runner sorts the jars by path
    and puts the fallback jars last.
    """
    return struct(owned = owned, runtime = runtime, compile = compile, extra = extra, fallback = fallback)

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
            ("fallback", depset(transitive = classpath.fallback)),
        ]
    ])

def _staged_line(f):
    """Stages a file where Bazel has it below the bin directory, so relative paths between staged files stay right. The npm store stays out: a staged package links to it."""
    path = f.short_path
    if "/.aspect_rules_js/" in path:
        return None
    if path.startswith("../"):
        path = "external/" + path[3:]
    return path + "\t" + f.path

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

def _expand_shard(tools_table, spec):
    """Expands one shard spec into its tools, attrs and toolchain flag."""
    tools = _shard_tools(tools_table, spec["shard"], spec["capability"])
    return {
        "doc": "Additive " + spec["shard"] + " " + spec["capability"] + " family aspect (" + ", ".join(tools) + ").",
        "suffix": "-" + spec["shard"],
    } | spec | _shard_of_tools(tools_table, spec, tools)

def _shard_of_tools(tools_table, spec, tools):
    """Returns the parts of a shard that depend on its tools. An attr or a required aspect that only one tool needs belongs in tool_attrs or tool_requires of the spec, so a shard without the tool lacks it."""
    attrs = _real_attrs_for(tools_table, tools) | spec.get("extra_attrs", {})
    for tool in tools:
        attrs |= spec.get("tool_attrs", {}).get(tool, {})
    return {
        "attrs": attrs,
        "has_toolchain": len([tool for tool in tools if tools_table[tool]["kind"] == "toolchain"]) > 0,
        "tools": tools,
    }

def real_shard_requires(shard):
    """Lists the aspects that the tools of the shard read."""
    return shard.get("requires", []) + [tool_aspect for tool in shard["tools"] for tool_aspect in shard.get("tool_requires", {}).get(tool, [])]

def _shard_specs(tools, specs, defaults):
    """Returns the specs and a `real_<shard>_<capability>` shard for each tool capability that no spec names."""
    named = [((defaults | spec)["shard"], spec["capability"]) for spec in specs.values() if "capability" in spec]
    derived = {
        "real_" + spec["shard"] + "_" + capability: {"capability": capability, "shard": spec["shard"]}
        for spec in tools.values()
        for capability in spec["capabilities"]
        if (spec["shard"], capability) not in named
    }
    return {name: defaults | derived.get(name, {}) | specs.get(name, {}) for name in sorted((derived | specs).keys())}

def real_config(tools, shard_specs = {}, shard = None, hook_order = [], context_hooks = {}, source_recognizers = [], harness_sources = None, toolchain = None, check_policy = False, every_language = False):
    """Bundles the tool table and the family hooks the engine runs; `shard` is the shard of every tool and spec that names none, `shard_specs` holds what a shard has beyond its tools, and `every_language` says the tools check the sources of all languages, so a bundle gives them the recognizers of all its members."""
    defaults = {"shard": shard} if shard != None else {}
    tools = {
        tool: defaults | (spec if "capabilities" in spec else spec | {"capabilities": sorted(REAL_ADAPTERS[tool].keys())})
        for tool, spec in tools.items()
    }
    shards = {name: _expand_shard(tools, spec) for name, spec in _shard_specs(tools, shard_specs, defaults).items()}
    return _config_struct(tools, shards, hook_order, context_hooks, source_recognizers, harness_sources, toolchain, check_policy, "", every_language)

def _config_struct(tools, shards, hook_order, context_hooks, source_recognizers, harness_sources, toolchain, check_policy, merge_error, every_language = False):
    return struct(
        tools = tools,
        tool_classes = {tool: spec["classes"] for tool, spec in tools.items() if "classes" in spec},
        shards = shards,
        wired = {
            capability: sorted([tool for tool in tools if capability in tools[tool]["capabilities"]])
            for capability in CAPABILITIES
        },
        hook_order = hook_order,
        context_hooks = context_hooks,
        source_recognizers = source_recognizers,
        harness_sources = harness_sources,
        toolchain = toolchain,
        check_policy = check_policy,
        merge_error = merge_error,
        every_language = every_language,
    )

def _recognizing(cfg, recognizers):
    """Returns the config with the recognizers of its bundle when its tools check every language."""
    if not cfg.every_language:
        return cfg
    return _config_struct(cfg.tools, cfg.shards, cfg.hook_order, cfg.context_hooks, recognizers, cfg.harness_sources, cfg.toolchain, cfg.check_policy, cfg.merge_error, True)

_FAMILY_TOOL_FIELDS = ["classes", "shard"]

def _shared_tool_row(spec):
    """The part of a tool row every family that wires the tool must agree on."""
    return {key: value for key, value in spec.items() if key not in _FAMILY_TOOL_FIELDS}

def _merged_tool(rows):
    """Returns (row, error): one tool's family rows as one row, with the union of their classes."""
    merged = _shared_tool_row(rows[0])
    for spec in rows[1:]:
        if _shared_tool_row(spec) != merged:
            return (None, "differs between families outside classes and shard")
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
    buckets = {}
    for recognize in recognizers:
        found = recognize(target, ctx)
        if found == None:
            continue
        recognized = True
        if found.error != "":
            if not holds_workspace_source(ctx.rule.files, generated = False):
                continue
            return (True, {}, found.error)
        specs = getattr(found, "specs", None) or []
        for spec in specs:
            buckets.setdefault(spec[0], []).extend(spec_source_files(found.files, spec))
        for f in found.files:
            class_id = upstream_source_class(f.extension)
            if f.is_source and class_id != "" and not any([f.extension in spec_extensions(spec) for spec in specs]):
                buckets.setdefault(class_id, []).append(f)
    if not recognized:
        return (False, {}, "")
    direct_sources = {class_id: depset(files) for class_id, files in buckets.items() if files}
    check_direct_sources(direct_sources, str(target.label))
    return (True, direct_sources, "")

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
    capabilities = [capability for capability in CAPABILITIES if not aspect_capability_blocked(ctx.rule.attr, capability)]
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
        if policy.tool_errors[capability] != "":
            failures[capability] = policy.tool_errors[capability]
            continue
        resolved[capability] = resolve_pipeline(target_classes, direct_paths, capability, policy.selections[capability], REAL_CLASS_TO_FAMILY, REAL_ADAPTERS)
    return [RealClassInfo(direct_files = direct_files, path_to_file = path_to_file, resolved = resolved, failures = failures)]

def _bundle_admits(ctx):
    return real_in_main_repo(ctx) and quality_admits(ctx)

def _untagged_bundle_admits(ctx):
    return _bundle_admits(ctx) and HAS_CHECKS_TAG not in ctx.rule.attr.tags.value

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

def _harness(cfg, target, capability, direct_sources):
    return cfg.harness_sources(target, capability, direct_sources) if cfg.harness_sources != None else None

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
        harness = _harness(cfg, target, capability, direct_sources)
        if harness == None:
            return _shared_stages(target, capability)
    else:
        if target.label.name.endswith("_upstream"):
            return ([], None, None)
        (recognized, derived, ownership_error) = real_upstream_direct_sources(cfg.source_recognizers, target, ctx)
        if ownership_error != "":
            fail(what + ": " + ownership_error)
        if not recognized:
            return ([], None, None)
        direct_sources = derived
        harness = _harness(cfg, target, capability, direct_sources)
    if harness != None:
        own_paths = aspect_direct_maps(direct_sources, what)[2]
        direct_sources = harness.sources
    (target_classes, direct_files, direct_paths, path_to_file) = aspect_direct_maps(direct_sources, what)
    if len(target_classes) == 0:
        return ([], None, None)
    if policy.tool_errors[capability] != "":
        fail(policy.tool_errors[capability])
    resolved = resolve_pipeline(target_classes, direct_paths, capability, policy.selections[capability], REAL_CLASS_TO_FAMILY, REAL_ADAPTERS)
    if harness != None:
        resolved = harness_pipeline(resolved, harness.tool, own_paths)
    return (resolved, direct_files, path_to_file)

def _staged(known, ws_path):
    """Returns the File already staged at ws_path in any of the maps, else None."""
    for files in known:
        if ws_path in files:
            return files[ws_path]
    return None

def _is_same_file(f, other):
    """Returns whether two Files are one workspace file, which @dx_workspace links under a second label."""
    if f == other:
        return True
    return f.is_source and other.is_source and native_config_scratch_rel(f.short_path) == native_config_scratch_rel(other.short_path)

def _without_own_config(resolved, configs_by_tool, path_to_file):
    """Drops the bound config from the sources of a tool whose config lists its findings, and each stage left without sources."""
    kept = []
    for stage in resolved:
        tool = stage["tool"]
        if lists_findings(tool) and tool in configs_by_tool:
            config = configs_by_tool[tool].config
            sources = [path for path in stage["sources"] if path not in path_to_file or not _is_same_file(path_to_file[path], config)]
            if not sources:
                continue
            stage = dict(stage, sources = sources)
        kept.append(stage)
    return kept

def _applies(folders, paths):
    """Returns whether a checked path is below one of the folders; "" holds every path."""
    return any([not folder or path.startswith(folder + "/") for folder in folders for path in paths])

def _config_files(tool, hint, known, what):
    """Returns where a bound config is staged and the (path, File) pairs of its closure, none at a path of another File in known."""
    source_rel = native_config_scratch_rel(hint.config.short_path)
    if source_rel == None:
        fail("native_config (%s): config %s for %s escapes the scratch" % (tool, hint.config.short_path, what))
    config_rel = staged_config_rel(tool, source_rel)
    nested = [
        entry.file
        for entry in hint.nested
        if _applies(entry.folders, known[0])
    ]
    closure = {}
    for f in sorted(hint.closure.to_list() + nested, key = lambda f: f.short_path):
        rel = native_config_scratch_rel(f.short_path)
        if rel == None:
            fail("native_config (%s): file %s for %s escapes the scratch" % (tool, f.short_path, what))
        if f == hint.config:
            rel = config_rel
        staged_as = _staged([closure] + known, rel)
        if staged_as != None and not _is_same_file(f, staged_as):
            fail("native_config (%s): %s would stage two different files at %s: %s and %s; rename one or move the config to a directory of its own" % (tool, what, rel, staged_as.path, f.path))
        closure[rel] = f
    for rel in preferred_config_rels(tool, config_rel):
        preferred = _staged([closure] + known, rel)
        if preferred != None:
            fail("native_config (%s): %s would read %s instead of the bound %s; rename one or move the config to a directory of its own" % (tool, what, preferred.path, hint.config.path))
    return (config_rel, closure.items())

def _skip_groups(ctx, target, stem, notes, note_files):
    """Returns the skip notes of one shard, if any, as its dx_skips group: the lines in notes, which it writes, and note_files."""
    files = list(note_files)
    if len(notes) > 0:
        written = ctx.actions.declare_file(target.label.name + stem + "-skips.txt")
        ctx.actions.write(written, "\n".join(notes) + "\n")
        files.append(written)
    return {"dx_skips": depset(files)} if files else {}

def _shard_stages(cfg, target, ctx, capability, allowed_tools, what):
    """Resolves the stages that one shard runs on the target."""
    (resolved, direct_files, path_to_file) = real_resolved_stages(cfg, target, ctx, capability, what)
    resolved = filter_pipeline_by_tools(resolved, allowed_tools)
    if len(resolved) > 0 and len(cfg.tool_classes) > 0:
        resolved = restrict_pipeline_classes(
            resolved,
            cfg.tool_classes,
            {class_id: [f.short_path for f in files] for class_id, files in direct_files.items()},
        )
    return (resolved, direct_files, path_to_file)

def _real_pipeline_action(cfg, target, ctx, capability, allowed_tools, output_suffix, has_toolchain, shard_name, splits, what):
    (resolved, direct_files, path_to_file) = _shard_stages(cfg, target, ctx, capability, allowed_tools, what)
    if len(resolved) == 0:
        return []

    shared = struct(path_to_file = path_to_file, direct_files = direct_files, has_toolchain = has_toolchain)
    contexts = {}
    notes = []
    note_files = []
    for tool in cfg.hook_order:
        if tool not in [stage["tool"] for stage in resolved]:
            continue
        found = cfg.context_hooks[tool](target, ctx, resolved, capability, what, shared)
        notes += found.notes
        note_files += found.note_files
        if found.resolved != None:
            resolved = found.resolved
        contexts[tool] = found

    stage_tools = [stage["tool"] for stage in resolved]
    delegated = {tool: True for tool, found in contexts.items() if found.delegated}
    pinned_counts = {tool: len(_tool_binary(cfg, ctx, tool)[DefaultInfo].files.to_list()) for tool in stage_tools if cfg.tools[tool]["kind"] == "file" and "fallback" in cfg.tools[tool]}
    stubs = {
        tool: _tool_binary(cfg, ctx, tool)[DxUnavailableToolInfo].message
        for tool in stage_tools
        if cfg.tools[tool]["kind"] in ["executable", "file", "setting"] and DxUnavailableToolInfo in _tool_binary(cfg, ctx, tool)
    }
    marked = {tool: True for tool in stubs}
    target_unavailable = getattr(target[QualityToolsInfo], "unavailable", []) if QualityToolsInfo in target else []
    for tool in stage_tools:
        if "target_tool" in cfg.tools[tool] and tool in target_unavailable and _tool_binary(cfg, ctx, tool)[DefaultInfo].files_to_run.executable == None:
            marked[tool] = True
    unavailable = real_unavailable_tools(cfg.tools, stage_tools, delegated, pinned_counts, marked)
    if len(unavailable) > 0:
        resolved = [stage for stage in resolved if stage["tool"] not in unavailable]
        notes += real_skip_notes(unavailable, support_unsupported_reasons(unavailable), stubs)
        stage_tools = [stage["tool"] for stage in resolved]

    bound_targets = collect_native_configs([], stage_tools, str(target.label), real_config_targets(ctx, stage_tools, str(target.label)))
    configs_by_tool = {tool: t[DxNativeConfigInfo] for tool, t in bound_targets.items()}
    resolved = _without_own_config(resolved, configs_by_tool, path_to_file)
    stage_tools = [stage["tool"] for stage in resolved]

    skip_groups = _skip_groups(ctx, target, "-real-" + capability + output_suffix, notes, note_files)
    if len(resolved) == 0:
        return [OutputGroupInfo(**skip_groups)]
    contexts = {tool: found for tool, found in contexts.items() if tool in stage_tools}

    launch = _real_tool_launch(cfg, target, ctx, stage_tools, delegated, has_toolchain, what)
    tool_binaries = launch.binaries
    tool_extra = launch.extra

    ordered_paths = ordered_pipeline_paths(resolved)
    inputs = pipeline_inputs_for_paths(ordered_paths, path_to_file)
    lists = []

    sibling_pairs = {}
    if ("markdown_check" in stage_tools or "lychee" in stage_tools) and hasattr(ctx.rule.attr, "links"):
        for sibling in ctx.rule.attr.links:
            if hasattr(sibling, "files"):
                sibling_files = sibling.files.to_list()
            else:
                sibling_files = [sibling]
            for f in sibling_files:
                if ".." in f.short_path.split("/"):
                    fail(what + ": link escapes workspace: '" + f.short_path + "'")
                if f.short_path in path_to_file:
                    fail(what + ": link '" + f.short_path + "' is also a checked source; list it once")
                if f.short_path in sibling_pairs:
                    fail(what + ": duplicate link '" + f.short_path + "'")
                sibling_pairs[f.short_path] = f

    refs = []
    request_stages = [
        real_request_stage(
            stage["tool"],
            stage["classes"],
            stage["sources"],
            check_only = check_only_sources(stage, direct_files, CHECK_ONLY_CLASSES.get(stage["tool"], {}).get(capability, [])),
        )
        for stage in resolved
    ]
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
    tool_sources = []
    tool_source_sets = []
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
            request_list = {"extensions": entry.extensions, "list": _resolve_list(lists, entry.entries, entry.map_each)}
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
    for run_tool in run_tools:
        inputs.extend([f for f in [run_tool.files_to_run.executable] + run_tool.files.to_list() if not f.is_source])
    if "buf" in stage_tools and capability == "lint" and hasattr(ctx.attr, "_breaking_against"):
        images = ctx.files._breaking_against
        if len(images) > 1:
            fail(what + ": @rules_dx//config:buf_breaking_against must name one image file, got " + str(len(images)))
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
            (tool_sources if binary.is_source else inputs).append(binary)
            if tool in tool_extra:
                only_sources = all([f.is_source for f in tool_extra[tool].to_list()])
                (tool_source_sets if only_sources else staged_inputs).append(tool_extra[tool])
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
            checked = {path: path_to_file[path] for stage in resolved if stage["tool"] == tool for path in stage["sources"] if path in path_to_file}
            (config_rel, config_files) = _config_files(tool, configs_by_tool[tool], [checked, sibling_pairs, resolve_pairs], what)
            tool_files.extend(config_files)
            inputs.extend([f for (_, f) in config_files])
            packages = [entry for entry in configs_by_tool[tool].packages if _applies(entry.folders, checked)]
            staged_inputs.extend([entry.files for entry in packages])
            if packages:
                tool_env_entries.setdefault(tool, []).extend([
                    real_request_tool_env("DX_CONFIG_PACKAGE", _ref(refs, packages[0].link)),
                    real_request_tool_env("DX_CONFIG_PACKAGE_PATH", packages[0].link.short_path),
                ])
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
                staged_inputs.extend(found.classpath.runtime + found.classpath.compile + found.classpath.extra + found.classpath.fallback)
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

    prefix = target.label.name + "-real-" + capability + output_suffix
    tiers = [cfg.tools[tool]["resources"] for tool in sorted(tool_binaries.keys())]
    direct_inputs = tool_file_inputs + upstream_inputs + inputs
    plan_inputs = depset(direct_inputs, transitive = staged_inputs)
    all_inputs = depset(tool_sources, transitive = [plan_inputs] + tool_source_sets)
    has_unsafe_fixes = capability == "lint" and any([tool in UNSAFE_FIX_TOOLS for tool in stage_tools])
    runs = []
    for unsafe_fixes in [False, True] if has_unsafe_fixes else [False]:
        doc = real_request_doc(
            str(target.label),
            capability,
            request_stages,
            request_sources,
            request_siblings,
            request_resolves,
            request_tools,
            resolve_lists = request_resolve_lists,
            unsafe_fixes = unsafe_fixes,
        )
        runs.append(struct(
            shard = struct(
                capability = capability,
                mnemonic = "DxRealQuality" + capability.capitalize(),
                name = shard_name,
                prefix = prefix + ("-unsafe" if unsafe_fixes else ""),
                tiers = tiers,
                toolchain = cfg.toolchain.type if has_toolchain else None,
                tools = [run_tool.files_to_run for run_tool in run_tools],
                hosted = launch.hosted,
            ),
            request = struct(doc = doc, refs = refs, lists = lists),
            plan_inputs = plan_inputs,
            inputs = all_inputs,
            only_sources = not staged_inputs and all([f.is_source for f in direct_inputs]),
            unsafe_fixes = unsafe_fixes,
            results = ["dx_results_unsafe"] if unsafe_fixes else ["dx_results"] if has_unsafe_fixes else ["dx_results", "dx_results_unsafe"],
        ))
    groups = dict(skip_groups)
    if "lychee" in stage_tools and capability == "lint":
        link_request = ctx.actions.declare_file(prefix + "-request.json")
        _write_link_request(ctx, link_request, runs[0].request)
        groups["dx_link_requests"] = depset([link_request])
    groups["dx_inputs"] = all_inputs
    found = [OutputGroupInfo(**groups)]
    if len(tool_binaries) > 0:
        splits.extend(runs)
        return found
    return found + [_result_groups(run, _parse_action(ctx, run)) for run in runs]

def _parse_action(ctx, run):
    """Reads the diagnostics that upstream actions wrote, for a shard that launches no tool, and returns the result."""
    shard = run.shard
    out = ctx.actions.declare_file(shard.prefix + ".pb")
    args = _worker_args(ctx)
    args.add("--output", out)
    args.add("--shard", shard.name)
    _add_request(args, run.request)
    ctx.actions.run(
        executable = helper_target(ctx.attr._quality_parse).files_to_run,
        inputs = run.plan_inputs,
        outputs = [out],
        arguments = ["quality_parse", args],
        mnemonic = "DxQualityParse",
        resource_set = dx_quality_worker_resources,
        progress_message = "Dx quality parse " + shard.capability + " (" + shard.name + ") %{label}",
        execution_requirements = quality_execution_requirements("parse"),
    )
    return out

def real_tool_table_error(cfg):
    """Validates the real tool table."""
    if cfg.merge_error != "":
        return cfg.merge_error
    return real_tool_table_shape_error(cfg.tools, cfg.toolchain.files if cfg.toolchain != None else [])

_OUTPUT_GROUPS = ["dx_results", "dx_results_unsafe", "dx_skips", "dx_unrecognized", "dx_link_requests", "dx_inputs"]

def real_merged_output_groups(groups):
    """Merges the dx output groups of several targets, declaring each one even when empty so requesting it never warns."""
    return {name: depset(transitive = [group[name] for group in groups if name in group]) for name in _OUTPUT_GROUPS}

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

def real_member_of_classes(member, capability, classes):
    """Returns the member with only the shards and tools that run the capability on one of the classes, so a check loads no other tool."""
    cfg = member.cfg
    shards = {}
    for (_, name) in _bundle_shards(capability, [member]):
        shard = cfg.shards[name]
        tools = [
            tool
            for tool in shard["tools"]
            if any([class_id in classes and class_id in cfg.tool_classes.get(tool, classes) for class_id in REAL_ADAPTERS[tool].get(capability, [])])
        ]
        if tools:
            shards[name] = shard | _shard_of_tools(cfg.tools, shard, tools)
    return real_member(
        _config_struct(cfg.tools, shards, cfg.hook_order, cfg.context_hooks, cfg.source_recognizers, cfg.harness_sources, cfg.toolchain, cfg.check_policy, cfg.merge_error, cfg.every_language),
        follows_crate = member.follows_crate,
    )

def _follow_crate(found, ctx):
    """Merges the in-workspace crate's output groups into the format results of a test rule."""
    crate = _workspace_crate(ctx)
    if crate == None:
        return found
    return [OutputGroupInfo(**real_merged_output_groups(found + [crate[OutputGroupInfo]]))]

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

_BUNDLE_SHARED_ATTRS = _REAL_BASE_ATTRS.keys() + _JVM_HOST_ATTRS.keys()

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
        if not shard["tools"]:
            return shard_name + " runs no tool"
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

def _owned_sources(cfgs, target, ctx, what):
    """Returns the paths of the quality sources the members' configs would find on the target."""
    owned = target[QualitySourcesInfo].direct_sources if QualitySourcesInfo in target else None
    if owned == None and target.label.name.endswith("_upstream"):
        return []
    paths = {}
    for cfg in cfgs:
        direct_sources = owned
        if direct_sources == None:
            (recognized, direct_sources, error) = real_upstream_direct_sources(cfg.source_recognizers, target, ctx)
            if error != "":
                fail(what + ": " + error)
            if not recognized:
                continue
        for capability in CAPABILITIES:
            if aspect_capability_blocked(ctx.rule.attr, capability):
                continue
            harness = _harness(cfg, target, capability, direct_sources)
            for path in aspect_direct_maps(harness.sources if harness != None else direct_sources, what)[3]:
                paths[path] = True
    return sorted(paths.keys())

def _recognized_paths(pairs, target, ctx, capability, what):
    """Returns the paths that the shards check on a plain target, with those that a recognizer names but leaves out, such as type declarations."""
    paths = {}
    for (cfg, shard_name) in pairs:
        for path in ordered_pipeline_paths(_shard_stages(cfg, target, ctx, capability, cfg.shards[shard_name]["tools"], what)[0]):
            paths[path] = True
    for recognize in _union_unique([cfg.source_recognizers for (cfg, _) in pairs]):
        found = recognize(target, ctx)
        for spec in (getattr(found, "specs", None) or []):
            for f in found.files:
                if f.extension in spec_extensions(spec):
                    paths[f.short_path] = True
    return paths

def _plain_stages(target, ctx, capability):
    """Returns the stages the policy selects for the source files of a plain target, as if a dx rule owned them, and the paths of each class."""
    if QualitySourcesInfo in target or target.label.repo_name != "" or target.label.name.endswith("_upstream") or aspect_capability_blocked(ctx.rule.attr, capability):
        return ([], {})
    sources = {}
    for f in own_source_files(ctx.rule):
        class_id = language_source_class(f.extension)
        if class_id != "":
            sources.setdefault(class_id, {})[f.short_path] = True
    paths = {class_id: sorted(found.keys()) for class_id, found in sources.items()}
    return (resolve_pipeline(sorted(paths.keys()), paths, capability, ctx.attr._policy[QualityPolicyInfo].selections[capability], REAL_CLASS_TO_FAMILY, REAL_ADAPTERS), paths)

DxCheckToolsInfo = provider(
    doc = "What a check target checks, whatever tools the policy selects.",
    fields = {
        "classes": "sorted class ids of the sources of the checked target",
        "runs": "tool to the classes that the check can run it on",
        "suffixes": "shard to the suffix of its result file",
    },
)

def real_run_classes(capability, members):
    """Maps each tool that the members run for the capability to the classes they run it on together."""
    return _run_classes(_bundle_shards(capability, members))

def _run_classes(pairs):
    """Maps each tool of the shards to the classes they run it on together."""
    classes = {}
    for (cfg, shard_name) in pairs:
        for tool in cfg.shards[shard_name]["tools"]:
            for class_id in cfg.tool_classes.get(tool, REAL_CLASS_TO_FAMILY):
                classes.setdefault(tool, {})[class_id] = True
    return classes

def _claimed_paths(recognizers, target, ctx):
    """Returns the paths of the files that the rule of a plain target takes as its sources, or None when no recognizer knows the rule."""
    found = [recognize(target, ctx) for recognize in recognizers]
    known = [sources for sources in found if sources != None and sources.error == ""]
    return {f.short_path: True for sources in known for f in sources.files} if known else None

def _require_tools(run_classes, recognizers, target, ctx, capability, what):
    """Fails when the policy selects a tool for a source of the target and no member of its check runs the tool on the class of that source, and returns the classes of the sources. A tool config that the checked target hints is none of its sources."""
    if DxNativeConfigInfo in target:
        return []
    if QualitySourcesInfo in target and target.label.repo_name == "":
        stages = _shared_stages(target, capability)[0]
        paths = {class_id: [f.short_path for f in files] for class_id, files in target[RealClassInfo].direct_files.items()}
    else:
        (stages, paths) = _plain_stages(target, ctx, capability)
        claimed = _claimed_paths(recognizers, target, ctx) if paths else None
        if claimed != None:
            paths = {class_id: [path for path in found if path in claimed] for class_id, found in paths.items()}
    missing = []
    for stage in stages:
        run = run_classes.get(stage["tool"], {})
        sources = stage_sources(paths, [class_id for class_id in stage["classes"] if class_id not in run])
        if len(sources) > 0:
            missing.append(stage["tool"] + " for " + ", ".join(sources))
    if len(missing) > 0:
        fail(what + ": the policy selects " + "; ".join(missing) + ", but no member of the " + capability + " check runs it; add the member of the tool to the checks of this rule")
    return sorted([class_id for class_id, found in paths.items() if found])

def _unrecognized_paths(pairs, tools, target, ctx, capability, what):
    """Returns the source files of a plain target that the capability would check if a dx rule owned them, but that no shard checks."""
    stages = _plain_stages(target, ctx, capability)[0]
    if len(stages) == 0:
        return []
    recognized = _recognized_paths(pairs, target, ctx, capability, what)
    return [path for path in ordered_pipeline_paths(filter_pipeline_by_tools(stages, tools)) if path not in recognized]

def _unrecognized_groups(paths, target, ctx, stem):
    """Writes the rule kind and path of each unrecognized source for the CLI, which knows whether another target checks it."""
    if len(paths) == 0:
        return []
    out = ctx.actions.declare_file(target.label.name + stem + "-unrecognized.txt")
    ctx.actions.write(out, "".join([ctx.rule.kind + "\t" + path + "\n" for path in paths]))
    return [OutputGroupInfo(dx_unrecognized = depset([out]))]

def _guard_admits(ctx):
    return real_in_main_repo(ctx) and unregistered_kind(ctx)

def _fail_unregistered(what, ctx, problem):
    fail(what + ": rule kind " + ctx.rule.kind + " " + problem + "; list the .bzl file that exports the rule under carriers in core/quality/core_aspects.json")

def real_make_guard_aspect(members, own_repo = OWN_REPO):
    """Builds the aspect that fails for a target the bundles skip although a check would read its sources or replay its compile actions; returns None in a consumer, which cannot edit the list the failure names."""
    if own_repo != "":
        return None
    cfgs = [member.cfg for member in members]
    shards = [shard for cfg in cfgs for shard in cfg.shards.values()]
    kinds = {kind: True for shard in shards for kind in shard.get("replayed_kinds", [])}
    mnemonics = {mnemonic: True for shard in shards for mnemonic in shard.get("replayed_mnemonics", [])}

    def _impl(target, ctx):
        what = "real_aspect (" + str(target.label) + ")"
        paths = _owned_sources(cfgs, target, ctx, what)
        if len(paths) > 0:
            _fail_unregistered(what, ctx, "owns quality sources that no check visits: " + ", ".join(paths))
        if ctx.rule.kind in kinds or any([action.mnemonic in mnemonics for action in getattr(target, "actions", [])]):
            _fail_unregistered(what, ctx, "has compile actions that no check replays")
        return []

    return aspect(
        implementation = _impl,
        doc = "Fails for a rules_dx rule kind that owns quality sources, or compile actions a check replays, but is no registered carrier.",
        propagation_predicate = _guard_admits,
    )

def real_make_bundle_aspect(capability, members, guard = None, skip_tagged = False, require_tools = False):
    """Builds one aspect that runs the capability shards of several family members, next to the guard aspect of the kinds it skips. skip_tagged leaves targets with check targets to those. require_tools fails for a source and tool the policy pairs but no member runs, so the members may have no shard."""
    if not require_tools or len(_bundle_shards(capability, members)) > 0:
        error = real_bundle_error(capability, members)
        if error != "":
            fail("real_make_bundle_aspect: " + error)
    recognizers = _union_unique([member.cfg.source_recognizers for member in members])
    pairs = [(_recognizing(cfg, recognizers), name) for (cfg, name) in _bundle_shards(capability, members)]
    shards = [cfg.shards[shard_name] for (cfg, shard_name) in pairs]
    attrs = {"_policy": _REAL_BASE_ATTRS["_policy"]}
    for shard in shards:
        attrs |= shard["attrs"]
    follows_crate = capability == "format" and any([member.follows_crate for member in members])
    names = ", ".join([shard_name for (_, shard_name) in pairs])
    live = _live_pairs(pairs)
    tools = REAL_ADAPTERS.keys() if require_tools else _union_unique([shard["tools"] for shard in shards])
    run_classes = _run_classes(pairs) if require_tools else {}
    suffixes = {shard["shard"]: shard["suffix"] for shard in shards} if require_tools else {}
    unrecognized_stem = "-real-" + capability + (shards[0]["suffix"] if shards else "")

    def _impl(target, ctx):
        found = []
        splits = []
        run = _target_pairs(live, target, ctx, capability)
        what = "real_aspect (" + str(target.label) + ")"
        checked = []
        if require_tools:
            classes = _require_tools(run_classes, recognizers, target, ctx, capability, what)
            checked = [DxCheckToolsInfo(classes = classes, runs = run_classes, suffixes = suffixes)]
        for (cfg, shard_name) in run:
            found += _shard_impl(cfg, shard_name, target, ctx, splits, what)
        for unsafe_fixes in [False, True]:
            batch = [split for split in splits if split.unsafe_fixes == unsafe_fixes]
            if len(batch) > 0:
                found += _split_actions(ctx, batch)
        found += _unrecognized_groups(_unrecognized_paths(run, tools, target, ctx, capability, what), target, ctx, unrecognized_stem)
        found = [OutputGroupInfo(**real_merged_output_groups(found))]
        return (_follow_crate(found, ctx) if follows_crate else found) + checked

    return aspect(
        implementation = _impl,
        doc = shards[0]["doc"] if len(shards) == 1 else "Bundle of the " + capability + " shards: " + names + ".",
        attr_aspects = QUALITY_ATTR_ASPECTS["bundle"] + (QUALITY_ATTR_ASPECTS["follows_crate"] if follows_crate else []),
        propagation_predicate = _untagged_bundle_admits if skip_tagged else _bundle_admits,
        attrs = attrs,
        toolchains = real_merged_toolchains([shard.get("toolchains", []) for shard in shards]),
        requires = _union_unique([[real_classify_aspect] + ([guard] if guard != None else [])] + [real_shard_requires(shard) for shard in shards]),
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
