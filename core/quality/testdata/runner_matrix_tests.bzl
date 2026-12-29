"""Layer-2 full-matrix runner tests (snapshot workflow)."""

load("//core:canonical.bzl", "is_canonical", "strip_canonical")
load("//core:platform_key.bzl", "on_os", "platform_constraints")
load("//core:rlocation.bzl", "rlocation_path", "runfiles_path")
load("//core/quality:adapters.bzl", "CHECK_ONLY_CLASSES", "REAL_ADAPTERS")
load("//core/quality:native_config.bzl", "DxNativeConfigInfo")
load("//core/quality:pipeline.bzl", "real_request_stage")
load("//core/quality:support.bzl", "SUPPORT_PLATFORMS", "SUPPORT_RECORDS")
load("//core/quality/private:native_config_impl.bzl", "base_dirs", "native_config_scratch_rel", "staged_config_rel")
load("//rust/private/toolchain:bindings.bzl", "rust_toolchain_file", "rust_toolchain_runtime_files", "rust_toolchain_toolchains")

visibility(["//core/..."])

def _single_file(target):
    files = target[DefaultInfo].files.to_list()
    if len(files) != 1:
        fail("runner_matrix_test: target '" + str(target.label) + "' must provide exactly one file")
    return files[0]

def _tool_executable(target):
    exe = target[DefaultInfo].files_to_run.executable
    if exe != None:
        return exe
    return _single_file(target)

def _mapping(ctx, ws_path, f):
    return {"key": rlocation_path(ctx, f), "workspace": ws_path}

def _tool_env_entry(entry):
    tool, sep, rest = entry.partition("=")
    if sep == "":
        fail("runner_matrix_test: malformed tool_env '" + entry + "': want TOOL=KEY=VALUE")
    key, key_sep, value = rest.partition("=")
    if key_sep == "":
        fail("runner_matrix_test: malformed tool_env '" + entry + "': want TOOL=KEY=VALUE")
    return {"key": key, "tool": tool, "value": value}

def _request_stage(entry, capability):
    tool, sep, rest = entry.partition(";")
    classes, paths_sep, paths = rest.partition(";")
    if sep == "" or paths_sep == "" or not tool or not classes or not paths:
        fail("runner_matrix_test: malformed stage '" + entry + "': want TOOL;classes;paths")
    unfixed = [class_id for class_id in classes.split(",") if class_id in CHECK_ONLY_CLASSES.get(tool, {}).get(capability, [])]
    if unfixed and unfixed != classes.split(","):
        fail("runner_matrix_test: stage '" + entry + "' mixes classes that " + tool + " fixes with classes it only checks")
    return real_request_stage(tool, classes.split(","), paths.split(","), check_only = paths.split(",") if unfixed else [])

def _clean_report(producer, capability, stages):
    """Returns the report of a run that finds and changes nothing."""
    return "\n".join(
        ["producer " + producer, "capability " + capability.upper(), "stages %d" % len(stages)] +
        ["stage %s classes=%s sources=%s" % (s["tool"], ",".join(s["classes"]), ",".join(s["sources"])) for s in stages] +
        ["completed_rounds 1", "convergence STABLE", "initial 0", "terminal 0", "replacements 0", ""],
    )

def _scratch_rel(f):
    rel = native_config_scratch_rel(f.short_path)
    if rel == None:
        fail("runner_matrix_test: " + f.short_path + " escapes the scratch")
    return rel

def _runner_matrix_test_impl(ctx):
    harness = ctx.executable._harness
    upstream_only = all([_request_stage(s, ctx.attr.capability)["tool"] in ctx.attr.upstream_tools for s in ctx.attr.stages])
    runner_target = ctx.attr._quality_parse if upstream_only else ctx.attr._runner
    runner = runner_target[DefaultInfo].files_to_run.executable
    printer = ctx.executable._printer

    staged = {}
    for f in ctx.files.srcs:
        staged[f.short_path] = f
    for ws_path in ctx.attr.generated:
        staged[ws_path] = ctx.actions.declare_file(
            ctx.label.name + "_gen/" + ws_path.replace("/", "__").replace("..", "__"),
        )
        ctx.actions.write(output = staged[ws_path], content = ctx.attr.generated[ws_path])
    sibling_staged = {}
    for f in ctx.files.siblings:
        sibling_staged[f.short_path] = f
    for target, spec in ctx.attr.staged_siblings.items():
        marker, sep, directory = spec.partition(":")
        if not sep or not marker or not directory.endswith("/"):
            fail("runner_matrix_test: malformed staged sibling '" + spec + "': want MARKER:DIR/")
        for f in target.files.to_list():
            at = f.short_path.rfind(marker)
            if at < 0:
                fail("runner_matrix_test: staged sibling " + f.short_path + " has no '" + marker + "'")
            sibling_staged[directory + f.short_path[at + len(marker):]] = f
    resolves = {f.short_path: f for f in ctx.files.resolves}

    tools = {}
    tool_runtime = depset()
    for i, name in enumerate(ctx.attr.tool_names):
        tools[name] = _tool_executable(ctx.attr.tool_binaries[i])
    if ctx.attr.rustfmt_from_toolchain:
        if "rustfmt" in tools:
            fail("runner_matrix_test: rustfmt_from_toolchain with an explicit rustfmt binary")
        tools["rustfmt"] = rust_toolchain_file(ctx, "rustfmt")
        tool_runtime = rust_toolchain_runtime_files(ctx, "rustfmt")

    tool_files = []
    for i, tool in enumerate(ctx.attr.toolfile_tools):
        f = _single_file(ctx.attr.toolfile_srcs[i])
        rel = _scratch_rel(f)
        if i < len(ctx.attr.toolfile_rels) and ctx.attr.toolfile_rels[i]:
            rel = ctx.attr.toolfile_rels[i]
        tool_files.append((tool, rel, f))
    for i, tool in enumerate(ctx.attr.toolfile_group_tools):
        for f in ctx.attr.toolfile_group_srcs[i].files.to_list():
            tool_files.append((tool, ctx.attr.toolfile_group_prefixes[i] + f.short_path.split("/", 2)[2], f))
    configs = {}
    for i, tool in enumerate(ctx.attr.config_tools):
        configs[tool] = _scratch_rel(_single_file(ctx.attr.config_files[i]))
        if i < len(ctx.attr.config_rels) and ctx.attr.config_rels[i]:
            configs[tool] = ctx.attr.config_rels[i]
    for i, tool in enumerate(ctx.attr.base_tools):
        if tool in configs:
            fail("runner_matrix_test: tool '" + tool + "' already has a config; its shipped config would bind it twice")
        info = ctx.attr.bases[i][DxNativeConfigInfo]
        rel = staged_config_rel(tool, _scratch_rel(info.config))
        configs[tool] = rel
        for f in sorted(info.closure.to_list(), key = lambda f: f.short_path):
            tool_files.append((tool, rel if f == info.config else _scratch_rel(f), f))
    editions = {}
    for i, tool in enumerate(ctx.attr.edition_tools):
        editions[tool] = ctx.attr.edition_values[i]

    dialects = {}
    for i, tool in enumerate(ctx.attr.dialect_tools):
        dialects[tool] = ctx.attr.dialect_values[i]

    args = {}
    if ctx.attr.args_tool:
        args[ctx.attr.args_tool] = ctx.attr.args_values

    upstream = []
    upstream_src_targets = ctx.attr.upstream_srcs
    for i, tool in enumerate(ctx.attr.upstream_tools):
        if i < len(upstream_src_targets):
            upstream.append((tool, _single_file(upstream_src_targets[i])))
        elif tool not in ctx.attr.upstream_generated:
            fail("runner_matrix_test: upstream tool '" + tool + "' has neither upstream_srcs nor upstream_generated bytes")
    for tool, content in ctx.attr.upstream_generated.items():
        if tool in [t for (t, _f) in upstream]:
            fail("runner_matrix_test: duplicate upstream diagnostics for tool '" + tool + "'")
        diagnostics = ctx.actions.declare_file(ctx.label.name + "_gen/upstream/" + tool + ".diagnostics")
        ctx.actions.write(output = diagnostics, content = content)
        upstream.append((tool, diagnostics))

    producer = str(ctx.label)
    if is_canonical(producer):
        producer = strip_canonical(producer)
    stages = [_request_stage(s, ctx.attr.capability) for s in ctx.attr.stages]

    expected = ctx.file.golden
    if expected == None:
        expected = ctx.actions.declare_file(ctx.label.name + "_expected.txt")
        ctx.actions.write(output = expected, content = _clean_report(producer, ctx.attr.capability, stages))

    manifest_sources = [_mapping(ctx, ws_path, f) for ws_path, f in staged.items()]
    manifest_siblings = [_mapping(ctx, ws_path, f) for ws_path, f in sibling_staged.items()]
    manifest_resolves = [_mapping(ctx, ws_path, f) for ws_path, f in resolves.items()]

    manifest_tools = {}
    for tool in tools.keys():
        manifest_tools[tool] = {
            "binary_key": rlocation_path(ctx, tools[tool]),
            "env": [],
            "files": [],
            "upstream_keys": [],
        }
    dlls = [rlocation_path(ctx, f) for f in tool_runtime.to_list() if f.extension.lower() == "dll"]
    if dlls:
        manifest_tools["rustfmt"]["dll_keys"] = dlls
    for tool, rel, f in tool_files:
        if tool not in manifest_tools:
            manifest_tools[tool] = {"env": [], "files": [], "upstream_keys": []}
        manifest_tools[tool]["files"].append({"key": rlocation_path(ctx, f), "mirror_rel": rel})
    for tool, rel in configs.items():
        if tool not in manifest_tools:
            manifest_tools[tool] = {"env": [], "files": [], "upstream_keys": []}
        manifest_tools[tool]["config"] = rel
    for tool, edition in editions.items():
        if tool not in manifest_tools:
            manifest_tools[tool] = {"env": [], "files": [], "upstream_keys": []}
        manifest_tools[tool]["edition"] = edition
    for tool, dialect in dialects.items():
        if tool not in manifest_tools:
            manifest_tools[tool] = {"env": [], "files": [], "upstream_keys": []}
        manifest_tools[tool]["dialect"] = dialect
    for tool, values in args.items():
        if tool not in manifest_tools:
            manifest_tools[tool] = {"env": [], "files": [], "upstream_keys": []}
        manifest_tools[tool]["args"] = values

    for i, name in enumerate(ctx.attr.path_tool_names):
        owner = ctx.attr.path_tool_owners[i]
        if owner not in manifest_tools:
            manifest_tools[owner] = {"env": [], "files": [], "upstream_keys": []}
        manifest_tools[owner].setdefault("path_tools", []).append({
            "args": ctx.attr.path_tool_args.get(name, []),
            "binary_key": rlocation_path(ctx, _tool_executable(ctx.attr.path_tool_binaries[i])),
            "name": name,
        })

    launcher_env = []
    for launcher in ["asciidoctor", "eslint", "gplint", "graphql_eslint", "prettier", "redocly", "remark", "stylelint"]:
        if launcher in tools:
            launcher_env.append({"key": "JS_BINARY__NO_CD_BINDIR", "tool": launcher, "value": "1"})
    for entry in ctx.attr.tool_env:
        launcher_env.append(_tool_env_entry(entry))
    for entry in launcher_env:
        tool = entry["tool"]
        if tool not in manifest_tools:
            manifest_tools[tool] = {"env": [], "files": [], "upstream_keys": []}
        manifest_tools[tool]["env"].append({"key": entry["key"], "value": entry["value"]})
    for tool, f in upstream:
        if tool not in manifest_tools:
            manifest_tools[tool] = {"env": [], "files": [], "upstream_keys": []}
        manifest_tools[tool]["upstream_keys"].append(rlocation_path(ctx, f))

    manifest = {
        "ambient_files": ctx.attr.ambient_files,
        "capability": ctx.attr.capability,
        "expected_key": rlocation_path(ctx, expected),
        "name": ctx.label.name,
        "printer_key": rlocation_path(ctx, printer),
        "producer": producer,
        "rewrites": ctx.attr.rewrites,
        "runner_failure": ctx.attr.runner_failure,
        "rejects": ctx.attr.rejects,
        "drop_messages": ctx.attr.drop_messages,
        "resolves": manifest_resolves,
        "runner_key": rlocation_path(ctx, runner),
        "siblings": manifest_siblings,
        "sources": manifest_sources,
        "stages": stages,
        "tools": manifest_tools,
        "update_file": ctx.label.name + ".expected.update",
        "update_hint": "core/quality/testdata/matrix/" + ctx.label.name + ".expected.txt",
    }
    manifest_file = ctx.actions.declare_file(ctx.label.name + ".matrix_manifest.json")
    ctx.actions.write(output = manifest_file, content = json.encode(manifest) + "\n")

    executable = ctx.actions.declare_file(ctx.label.name)

    ctx.actions.symlink(output = executable, target_file = harness)

    runfiles = ctx.runfiles(
        files = (
            [harness, runner, printer, expected, manifest_file] +
            list(staged.values()) +
            list(sibling_staged.values()) +
            list(resolves.values()) +
            list(tools.values()) +
            [_tool_executable(t) for t in ctx.attr.path_tool_binaries] +
            [f for (_tool, _rel, f) in tool_files] +
            [f for f in ctx.files.config_files] +
            [f for (_tool, f) in upstream]
        ),
        transitive_files = tool_runtime,
    )
    runfiles = runfiles.merge(ctx.attr._runfiles_lib[DefaultInfo].default_runfiles)

    path_tool_trees = {}
    for target in ctx.attr.path_tool_binaries:
        info = target[DefaultInfo]
        exe = _tool_executable(target)
        beside = "_main/" + exe.short_path + ".runfiles/"
        tool_runfiles = info.default_runfiles
        for f in tool_runfiles.files.to_list():
            path_tool_trees[beside + runfiles_path("_main", f.short_path)] = f
        for entry in tool_runfiles.symlinks.to_list():
            path_tool_trees[beside + "_main/" + entry.path] = entry.target_file
        for entry in tool_runfiles.root_symlinks.to_list():
            path_tool_trees[beside + entry.path] = entry.target_file
        repo_mapping = info.files_to_run.repo_mapping_manifest
        if repo_mapping != None:
            path_tool_trees[beside + "_repo_mapping"] = repo_mapping
    runfiles = runfiles.merge(ctx.runfiles(root_symlinks = path_tool_trees))
    for target in (
        ctx.attr.srcs +
        ctx.attr.siblings +
        ctx.attr.resolves +
        ctx.attr.staged_siblings.keys() +
        ctx.attr.tool_binaries +
        ctx.attr.path_tool_binaries +
        ctx.attr.toolfile_srcs +
        ctx.attr.toolfile_group_srcs +
        ctx.attr.config_files +
        ctx.attr.upstream_srcs +
        [runner_target, ctx.attr._printer, ctx.attr._harness]
    ):
        if DefaultInfo in target:
            runfiles = runfiles.merge(target[DefaultInfo].default_runfiles)
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        testing.TestEnvironment({"MATRIX_HARNESS_MANIFEST": rlocation_path(ctx, manifest_file)}, []),
    ]

_runner_matrix_test = rule(
    implementation = _runner_matrix_test_impl,
    test = True,
    toolchains = rust_toolchain_toolchains(["rustfmt"]),
    attrs = {
        "srcs": attr.label_list(
            allow_files = True,
        ),
        "generated": attr.string_dict(),
        "siblings": attr.label_list(
            allow_files = True,
        ),
        "resolves": attr.label_list(
            allow_files = True,
        ),
        "staged_siblings": attr.label_keyed_string_dict(
            allow_files = True,
            doc = "Label to `MARKER:DIR/`: each of its files is staged at DIR/ plus its short_path after the last MARKER, for files that must appear outside their own package path.",
        ),
        "capability": attr.string(
            mandatory = True,
            values = ["lint", "format", "typecheck"],
        ),
        "stages": attr.string_list(
            mandatory = True,
        ),
        "tool_names": attr.string_list(),
        "tool_binaries": attr.label_list(
            cfg = config.exec(exec_group = "test"),
        ),
        "path_tool_owners": attr.string_list(
            doc = "Tool whose child PATH carries each path tool.",
        ),
        "path_tool_names": attr.string_list(
            doc = "Name each path tool is found by on the owning tool's PATH.",
        ),
        "path_tool_binaries": attr.label_list(
            cfg = "exec",
            doc = "Executable behind each path tool.",
        ),
        "path_tool_args": attr.string_list_dict(
            doc = "Leading args the wrapper of each named path tool passes.",
        ),
        "toolfile_tools": attr.string_list(),
        "toolfile_rels": attr.string_list(
            doc = "Optional mirror-relative path per toolfile_srcs entry; empty keeps the file's short path.",
        ),
        "toolfile_srcs": attr.label_list(
            allow_files = True,
        ),
        "toolfile_group_tools": attr.string_list(),
        "toolfile_group_prefixes": attr.string_list(
            doc = "Mirror-relative prefix per toolfile_group_srcs entry; each file keeps its path below the repository directory.",
        ),
        "toolfile_group_srcs": attr.label_list(
            doc = "External repository file groups staged whole as tool files.",
        ),
        "config_tools": attr.string_list(),
        "config_files": attr.label_list(
            allow_files = True,
        ),
        "base_tools": attr.string_list(
            doc = "Runner base tools bound to their shipped config.",
        ),
        "bases": attr.label_list(
            providers = [DxNativeConfigInfo],
        ),
        "config_rels": attr.string_list(
            doc = "Optional mirror-relative config path per config_files entry; empty keeps the file's short path.",
        ),
        "edition_tools": attr.string_list(),
        "edition_values": attr.string_list(),
        "dialect_tools": attr.string_list(),
        "dialect_values": attr.string_list(),
        "args_tool": attr.string(),
        "args_values": attr.string_list(),
        "tool_env": attr.string_list(),
        "upstream_tools": attr.string_list(),
        "upstream_srcs": attr.label_list(
            allow_files = True,
        ),
        "upstream_generated": attr.string_dict(),
        "golden": attr.label(
            doc = "The report the run must print. Without it the run must find and change nothing.",
            allow_single_file = True,
        ),
        "rustfmt_from_toolchain": attr.bool(
            default = False,
        ),
        "drop_messages": attr.bool(
            doc = "Whether the golden leaves out each diagnostic's message text, for tools whose wording changes between versions.",
        ),
        "rewrites": attr.bool(
            doc = "Whether the run must rewrite a file before it settles.",
        ),
        "runner_failure": attr.bool(
            default = False,
        ),
        "rejects": attr.bool(
            doc = "Whether the run must fail or report a finding, because no tool can parse the input.",
        ),
        "ambient_files": attr.string_dict(
            doc = "Files written, by relative path, into the directory the runner's scratch dirs live under.",
        ),
        "_runner": attr.label(
            default = "//core/quality/runner:matrix_runner",
            executable = True,
            cfg = config.exec(exec_group = "test"),
        ),
        "_quality_parse": attr.label(
            default = "//core/quality/parse:quality_parse",
            executable = True,
            cfg = config.exec(exec_group = "test"),
            doc = "Runs a case whose stages all read upstream diagnostics.",
        ),
        "_printer": attr.label(
            default = "//core/quality/result:print_result",
            executable = True,
            cfg = config.exec(exec_group = "test"),
        ),
        "_harness": attr.label(
            default = "//core/quality/runner:matrix_harness",
            executable = True,
            cfg = config.exec(exec_group = "test"),
        ),
        "_runfiles_lib": attr.label(
            default = "@rules_shell//shell/runfiles",
        ),
    },
)

BIOME_BINARY = "@dx_tools//:biome"

PLATFORM_FLAGS = ["linux_arm64", "macos_arm64", "windows_x86_64", "windows_arm64"]

def compatible(flags):
    """Returns the platforms one matrix case runs on; `flags` maps PLATFORM_FLAGS names to bool."""
    linux_arm64 = flags.get("linux_arm64", False)
    macos_arm64 = flags.get("macos_arm64", False)
    windows_x86_64 = flags.get("windows_x86_64", False)
    windows_arm64 = flags.get("windows_arm64", False)
    linux = ["@platforms//os:linux"] if linux_arm64 else platform_constraints("linux_x86_64")
    if not macos_arm64 and not windows_x86_64 and not windows_arm64:
        return linux
    if windows_x86_64 and windows_arm64:
        windows = []
    elif windows_x86_64:
        windows = ["@platforms//cpu:x86_64"]
    elif windows_arm64:
        windows = ["@platforms//cpu:aarch64"]
    else:
        windows = linux
    return on_os(linux, macos = ["@platforms//cpu:aarch64"] if macos_arm64 else linux, windows = windows)

def matrix_case_platforms(case):
    """Returns the platform ids one matrix case runs on, per PLATFORM_FLAGS and a `linux_x86_64` flag that defaults to True."""
    return (["linux_x86_64"] if case.get("linux_x86_64", True) else []) + [flag for flag in PLATFORM_FLAGS if case.get(flag, False)]

def matrix_case_size(case):
    """Returns the Bazel test size of one matrix case: its `size` key, else "small"."""
    return case.get("size", "small")

def matrix_case_tools(case):
    """Returns the tool names one matrix case really executes, mirroring the tool binding in the rule impl."""
    tools = list(case.get("tool_names", []))
    if case.get("rustfmt_from_toolchain", False) and "rustfmt" not in tools:
        tools.append("rustfmt")
    return tools

def matrix_platform_case_names(cases, platform):
    """Returns the names of the cases that run on `platform`, per `matrix_case_platforms`."""
    return [case["name"] for case in cases if platform in matrix_case_platforms(case)]

def _base_tools(case):
    bound = case.get("config_tools", []) + case.get("upstream_tools", [])
    return [t for t in matrix_case_tools(case) if t in base_dirs() and t not in bound]

_FORWARDED_DEFAULTS = {
    "srcs": [],
    "generated": {},
    "siblings": [],
    "resolves": [],
    "staged_siblings": {},
    "tool_names": [],
    "tool_binaries": [],
    "path_tool_owners": [],
    "path_tool_names": [],
    "path_tool_binaries": [],
    "path_tool_args": {},
    "rustfmt_from_toolchain": False,
    "toolfile_tools": [],
    "toolfile_srcs": [],
    "toolfile_rels": [],
    "toolfile_group_tools": [],
    "toolfile_group_prefixes": [],
    "toolfile_group_srcs": [],
    "config_tools": [],
    "config_files": [],
    "config_rels": [],
    "edition_tools": [],
    "edition_values": [],
    "dialect_tools": [],
    "dialect_values": [],
    "args_tool": "",
    "args_values": [],
    "tool_env": [],
    "upstream_tools": [],
    "upstream_srcs": [],
    "upstream_generated": {},
    "rewrites": False,
    "runner_failure": False,
    "rejects": False,
    "drop_messages": False,
    "ambient_files": {},
}

def _claimed_platforms(tool, capability, class_id):
    return {
        platform: True
        for record in SUPPORT_RECORDS
        if record["tool"] == tool and record["capability"] == capability and class_id in record["classes"]
        for platform in record["platforms"]
    }

def _case_platforms(name, stages, capability, not_on):
    """Returns the platforms that the support records claim for every tool and class of a case, less the reasoned exceptions."""
    platforms = SUPPORT_PLATFORMS
    for stage in stages:
        tool, classes, _ = stage.split(";", 2)
        for class_id in classes.split(","):
            claimed = _claimed_platforms(tool, capability, class_id)
            platforms = [platform for platform in platforms if platform in claimed]
    if not platforms:
        fail("matrix_case " + name + ": no platform is claimed for every one of " + capability + " " + " ".join(stages))
    for platform, reason in not_on.items():
        if platform not in platforms:
            fail("matrix_case " + name + ": not_on names " + platform + ", which the case would not run on")
        if not reason or "\n" in reason:
            fail("matrix_case " + name + ": not_on needs a one-line reason for " + platform)
    return [platform for platform in platforms if platform not in not_on]

def matrix_case(name, capability, tool, source_class, binary = None, src = None, srcs = None, generated = None, path = None, config = None, not_on = {}, **extra):
    """Returns one matrix case row; a list `tool` with a list `binary` makes one stage per tool."""
    if len([x for x in [src, srcs, generated] if x != None]) != 1 or generated == {}:
        fail("matrix_case " + name + ": set exactly one of src, srcs and generated")
    tools = tool if type(tool) == "list" else [tool]
    binaries = binary if type(binary) == "list" else ([binary] if binary else [])
    case = {
        "name": name,
        "capability": capability,
    }
    if binaries:
        case["tool_names"] = tools
        case["tool_binaries"] = binaries
    if src != None:
        case["srcs"] = [src]
        path = "core/quality/testdata/" + src.removeprefix(":")
    elif srcs != None:
        case["srcs"] = srcs
    else:
        case["generated"] = generated
        path = path or ",".join(sorted(generated.keys()))
    case["stages"] = ["%s;%s;%s" % (t, source_class, path) for t in tools]
    if config != None:
        case["toolfile_tools"] = [tool]
        case["toolfile_srcs"] = [config]
        case["config_tools"] = [tool]
        case["config_files"] = [config]
    case.update(extra)
    platforms = _case_platforms(name, case["stages"], capability, not_on)
    case.update({platform: platform in platforms for platform in SUPPORT_PLATFORMS})
    if "selene" in tools:
        files = case.get("toolfile_srcs", [])
        rels = list(case.get("toolfile_rels", []))
        rels += [""] * (len(files) - len(rels))
        case["toolfile_tools"] = case.get("toolfile_tools", []) + ["selene"]
        case["toolfile_srcs"] = files + ["//lua/private/quality:lua54.yml"]
        case["toolfile_rels"] = rels + ["dx-selene/lua54.yml"]
    return case

_UNPARSABLE = "{{{ (((\n\"unterminated\n<<<<<<< ]]] )\n'\n"

_ACCEPTS_ANY_TEXT = {
    "format": {
        "latexindent": "indents any text and parses no LaTeX",
    },
    "lint": {
        "ast_grep": "matches rules on a tree that recovers from syntax errors",
        "asciidoctor": "every text is an AsciiDoc document",
        "checkmake": "checks rules line by line and leaves syntax to make",
        "cmakelint": "checks style line by line; gersemi parses CMake",
        "dart": "compile errors belong to the Dart type check",
        "djlint": "matches HTML rules against any text",
        "keep_sorted": "reads only its marked blocks",
        "lychee": "reads only links",
        "spotbugs": "reads class files that javac already built",
        "typos": "checks the spelling of any text",
        "vale": "checks the prose of any text",
    },
}

def _broken_inputs(cases, goldens):
    """Derives from the first correct case of each tool one that appends text no parser accepts to its sources."""
    found = {}
    for case in sorted(cases, key = lambda case: not ("_pass" in case["name"] or "_clean" in case["name"])):
        if len(case["stages"]) != 1 or case.get("upstream_tools") or case.get("runner_failure") or "matrix/" + case["name"] + ".expected.txt" in goldens:
            continue
        if any([":fake_" in binary for binary in case.get("tool_binaries", [])]):
            continue
        tool, _, paths = case["stages"][0].split(";", 2)
        key = (case["capability"], tool)
        if key in found or not case.get("generated"):
            continue
        generated = dict(case["generated"])
        for path in paths.split(","):
            generated[path] = generated[path] + _UNPARSABLE
        found[key] = case | {
            "name": case["name"] + "_broken_input",
            "generated": generated,
            "rewrites": False,
            "rejects": tool not in _ACCEPTS_ANY_TEXT.get(case["capability"], {}),
        }
    return found.values()

def _unproven_on_correct_files(proven):
    """Lists each tool that can rewrite or report a file but that no case runs on a correct one."""
    return [
        "%s:%s" % (capability, tool)
        for tool, capabilities in REAL_ADAPTERS.items()
        for capability in ["format", "lint"]
        if capability in capabilities and "%s:%s" % (capability, tool) not in proven
    ]

def _unproven_rewrites(cases):
    """Lists each format tool that no case makes rewrite a file."""
    rewriting = {
        stage.partition(";")[0]: True
        for case in cases
        if case["capability"] == "format" and case.get("rewrites")
        for stage in case["stages"]
    }
    return [tool for tool, capabilities in REAL_ADAPTERS.items() if "format" in capabilities and tool not in rewriting]

def runner_matrix_suite(name, cases, extra_cases = []):
    """Instantiates one _runner_matrix_test per matrix case plus a suite; extra_cases are existing tests.

    A case with a matrix/<case>.expected.txt file must report exactly that. Every other case must report nothing.
    Each tool's correct case runs a second time with unparsable text appended, where the run must fail or report something.
    Every format and lint tool needs one such case, or an extra case that lists it in `correct`.
    Every format tool also needs a case with `rewrites`, so its own output is shown to settle.
    """
    goldens = {path: True for path in native.glob(["matrix/*.expected.txt"])}
    tests = []
    proven = {claim: True for case in extra_cases for claim in case.get("correct", [])}
    for case in cases + _broken_inputs(cases, goldens):
        base_tools = _base_tools(case)
        golden = "matrix/" + case["name"] + ".expected.txt"
        forwarded = {key: case.get(key, default) for key, default in _FORWARDED_DEFAULTS.items()}
        if golden not in goldens and not forwarded["runner_failure"]:
            for stage in case["stages"]:
                proven["%s:%s" % (case["capability"], stage.partition(";")[0])] = True
        _runner_matrix_test(
            name = case["name"],
            capability = case["capability"],
            stages = case["stages"],
            base_tools = base_tools,
            bases = ["//core/quality/configs/%s:config" % base_dirs()[t] for t in base_tools],
            golden = golden if goldens.pop(golden, False) else None,
            size = matrix_case_size(case),
            tags = ["no-coverage", "block-network"],
            target_compatible_with = compatible(case),
            **forwarded,
        )
        tests.append(":" + case["name"])
    if goldens:
        fail("runner_matrix_suite: no case is named after " + ", ".join(goldens.keys()))
    unproven = _unproven_on_correct_files(proven)
    if unproven:
        fail("runner_matrix_suite: add a case without a golden, so a correct file is shown to stay as it is, for " + ", ".join(unproven))
    unrewritten = _unproven_rewrites(cases)
    if unrewritten:
        fail("runner_matrix_suite: set `rewrites` on a case that changes a file, for " + ", ".join(unrewritten))
    native.test_suite(name = name, tests = tests + [":" + case["name"] for case in extra_cases])

    for platform in SUPPORT_PLATFORMS:
        if platform == "linux_x86_64":
            continue
        members = matrix_platform_case_names(cases + extra_cases, platform)
        if not members:
            fail("runner_matrix_suite: no case is flagged for " + platform + "; an empty test_suite would run every test")
        native.test_suite(name = name + "_" + platform, tests = [":" + m for m in members])
