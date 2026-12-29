"""Type-checks a Java target with javac and records the diagnostics."""

load("@rules_java//java:java_utils.bzl", "utils")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("@rules_java//java/common:java_plugin_info.bzl", "JavaPluginInfo")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits", "single_target")
load("//java/private/quality:jvm_info.bzl", "JvmAndroidSdkInfo")
load("//java/private/quality:strict_flags.bzl", "JAVAC_STRICT_FLAGS")

visibility(["//android/...", "//java/...", "//kotlin/...", "//scala/..."])

_JVM_CHECK_WORKER = {
    "requires-worker-protocol": "json",
    "supports-path-mapping": "1",
    "supports-workers": "1",
}

JVM_CHECK_FIELDS = {
    "log": "File: JSON log with the tool, its exit status and its diagnostics, or None when the check was skipped.",
    "skipped": "string: why no check ran and what to change, empty when one did.",
    "unused_deps": "[File]: the direct dependency map and the compiler's jdeps file, or empty when the target has no jdeps.",
}

JavacCheckInfo = provider(
    doc = "Output of the non-failing javac check.",
    fields = JVM_CHECK_FIELDS,
)

_JAVABUILDER_ONLY_PREFIXES = ["-XepDisableAllChecks", "-Xplugin:ErrorProne", "--should-stop=", "-XDshould-stop"]

_LEVEL_FLAGS = ["-source", "--source", "-target", "--target"]

def _last_index(tokens, flags):
    return max([-1] + [i for i, t in enumerate(tokens) if t in flags])

def _without(tokens, flags):
    return [t for i, t in enumerate(tokens) if t not in flags and (i == 0 or tokens[i - 1] not in flags)]

def javac_options(tokens):
    """Drops the toolchain flags that plain javac cannot take, keeping the last of --release and -source."""
    kept = [t for t in tokens if not any([t.startswith(p) for p in _JAVABUILDER_ONLY_PREFIXES])]
    release = _last_index(kept, ["--release"])
    if release < 0:
        return kept
    return _without(kept, ["--release"] if _last_index(kept, _LEVEL_FLAGS) > release else _LEVEL_FLAGS)

def _config_free_path(jar):
    """Returns the jar path with the bazel-out configuration segment path mapping would strip."""
    if jar.is_source:
        return jar.path
    parts = jar.path.split("/", 2)
    return "/".join([parts[0], "cfg", parts[2]])

def _known_line(jar):
    return json.encode({"known": _config_free_path(jar)})

def _jar_json(jar):
    return json.encode(_config_free_path(jar))

def _classpath_line(jar):
    if not jar.owner:
        return None
    return json.encode({"jar": _config_free_path(jar), "label": str(jar.owner)})

def unused_deps_map(target, ctx, attrs, known):
    """Writes the direct dependencies with their compile jars, the known jars and the transitive classpath."""
    name = target.label.name.removesuffix("_upstream")
    header = {"package": target.label.package, "target": name, "label": str(target.label)}

    content = ctx.actions.args()
    content.set_param_file_format("multiline")
    content.add(json.encode(header))
    at_run_time = {dep.label: True for dep in getattr(attrs, "runtime_deps", [])}
    for dep in getattr(attrs, "deps", []) + getattr(attrs, "associates", []):
        if JavaInfo not in dep:
            continue
        if dep.label in at_run_time:
            known = known + [dep[JavaInfo].compile_jars]
            continue
        if JvmAndroidSdkInfo in dep:
            known = known + [dep[JvmAndroidSdkInfo].jars]
            continue
        line = '{"dep": %s, "jars": [%%s]}' % json.encode(str(dep.label)).replace("%", "%%")
        content.add_joined(dep[JavaInfo].compile_jars, map_each = _jar_json, join_with = ",", format_joined = line, omit_if_empty = True)
    content.add_all(depset(transitive = known), map_each = _known_line)
    content.add_all(target[JavaInfo].transitive_compile_time_jars, map_each = _classpath_line)
    out = ctx.actions.declare_file("dx_jvm_deps/%s.unused_deps.jsonl" % target.label.name)
    ctx.actions.write(out, content)
    return out

def unused_deps_files(target, ctx, attrs, known):
    """Files the runner reads to find direct deps whose jars the compiler never used."""
    jdeps = [o.jdeps for o in target[JavaInfo].java_outputs if o.jdeps]
    if not jdeps or "dx-keep" in attrs.tags:
        return []
    return [unused_deps_map(target, ctx, attrs, known), jdeps[0]]

def upstream_check(attrs, check_info):
    """Returns the check_info a wrapper forwards from its upstream target."""
    upstream = single_target(attrs.upstream)
    return [upstream[check_info]] if upstream != None and check_info in upstream else []

def skipped_check(check_info, reason):
    """Returns the check_info of a target that its compiler cannot read."""
    return [check_info(log = None, skipped = reason, unused_deps = [])]

def jvm_check_args(target, ctx, tool, sources, srcjars, classpath):
    """Returns the log and the arguments every JVM compiler check starts with."""
    log = ctx.actions.declare_file("dx_%s/%s.json" % (tool, target.label.name))
    args = ctx.actions.args()
    args.set_param_file_format("multiline")
    args.use_param_file("@%s", use_always = True)
    args.add(log, format = "output=%s")
    args.add_all(sources, format_each = "source=%s")
    args.add_all(srcjars, format_each = "srcjar=%s")
    args.add_all(classpath, format_each = "classpath=%s")
    return (log, args)

def run_jvm_check(ctx, tool, log, args, inputs):
    """Runs the check worker of one JVM compiler; its attribute is `_<tool>_check`."""
    ctx.actions.run(
        mnemonic = tool.capitalize() + "Check",
        progress_message = tool + " check %{label}",
        executable = helper_target(getattr(ctx.attr, "_%s_check" % tool)).files_to_run,
        arguments = [args],
        inputs = inputs,
        outputs = [log],
        execution_requirements = _JVM_CHECK_WORKER,
        resource_set = dx_heavy_resources,
        toolchain = None,
    )

def _depset(value):
    return value if type(value) == "depset" else depset(value)

def _plugin_data(target, attrs):
    infos = [p[JavaPluginInfo].plugins for p in getattr(attrs, "plugins", []) if JavaPluginInfo in p]
    infos += [d[JavaInfo].plugins for d in getattr(attrs, "deps", []) if JavaInfo in d]
    infos.append(target[JavaInfo].plugins)
    classes = depset(transitive = [i.processor_classes for i in infos])
    jars = depset(transitive = [i.processor_jars for i in infos])
    data = depset(transitive = [i.processor_data for i in infos])
    return (classes, jars, data)

_OTHER_LANGUAGE_PREFIXES = ("scala_", "kt_", "_scala_", "_kotlin_")

_jvm_admits = language_helper_admits("jvm")

def _java_only(ctx):
    return _jvm_admits(ctx) and not ctx.rule.qualified_kind.rule_name.startswith(_OTHER_LANGUAGE_PREFIXES)

def _jvm_check_skip_impl(_target, ctx):
    if not ctx.rule.kind.startswith(_OTHER_LANGUAGE_PREFIXES):
        return []
    return skipped_check(JavacCheckInfo, "the check with Error Prone reads no Java files of a Kotlin or Scala target; move them to a java_library to check them")

jvm_check_skip_aspect = aspect(
    implementation = _jvm_check_skip_impl,
    doc = "Records why javac checks no Java files of a Kotlin or Scala target, without fetching the check's jars.",
    attr_aspects = ["upstream"],
    propagation_predicate = _jvm_admits,
)

def _jvm_check_impl(target, ctx):
    attrs = ctx.rule.attr
    if hasattr(attrs, "upstream"):
        return upstream_check(attrs, JavacCheckInfo)
    if JavaInfo not in target or target[JavaInfo].compilation_info == None or not hasattr(ctx.rule.files, "srcs"):
        return []
    sources = [f for f in ctx.rule.files.srcs if f.extension == "java"]
    srcjars = [f for f in ctx.rule.files.srcs if f.extension == "srcjar"]
    if not sources and not srcjars:
        return []
    info = target[JavaInfo].compilation_info
    (classes, processor_jars, processor_data) = _plugin_data(target, attrs)
    classpath = _depset(info.compilation_classpath)
    options = javac_options(utils.tokenize_javacopts(ctx, info.javac_options))
    boot_classpath = _depset([] if "--release" in options else info.boot_classpath)
    options += JAVAC_STRICT_FLAGS
    error_prone_flags = ctx.file._error_prone_config
    error_prone_jars = depset(transitive = [helper_target(dep)[JavaInfo].transitive_runtime_jars for dep in [ctx.attr._error_prone, ctx.attr._error_prone_dataflow]])

    (log, args) = jvm_check_args(target, ctx, "javac", sources, srcjars, classpath)
    args.add_all(boot_classpath, format_each = "bootclasspath=%s")
    args.add_all(error_prone_jars, format_each = "errorpronepath=%s")
    args.add_all(processor_jars, format_each = "processorpath=%s")
    args.add(error_prone_flags, format = "errorprone=%s")
    args.add_all(classes, format_each = "processor=%s")
    args.add_all(options, format_each = "javacopt=%s")
    run_jvm_check(ctx, "javac", log, args, depset(
        sources + srcjars + [error_prone_flags],
        transitive = [classpath, boot_classpath, processor_jars, processor_data, error_prone_jars],
    ))
    return [JavacCheckInfo(log = log, skipped = "", unused_deps = unused_deps_files(target, ctx, attrs, []))]

jvm_check_aspect = aspect(
    implementation = _jvm_check_impl,
    doc = "Type-checks a Java target with javac and records the diagnostics.",
    attr_aspects = ["upstream"],
    propagation_predicate = _java_only,
    requires = [jvm_check_skip_aspect],
    attrs = dict(_javac_check = helper_attr("javac_check"), _error_prone = helper_attr("error_prone"), _error_prone_dataflow = helper_attr("error_prone_dataflow"), _error_prone_config = attr.label(
        default = "//core/quality/configs/errorprone:config.flags",
        allow_single_file = True,
    )),
)
