"""Type-checks a Kotlin target with kotlinc and records the diagnostics."""

load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("@rules_java//java/common:java_plugin_info.bzl", "JavaPluginInfo")
load("@rules_kotlin//kotlin/internal:defs.bzl", "KspPluginInfo", "KtCompilerPluginInfo", "KtJvmInfo", "KtPluginConfiguration")
load("@rules_kotlin//kotlin/internal:opts.bzl", "KotlincOptions", "kotlinc_options_to_flags")
load("@rules_kotlin//kotlin/internal/jvm:compile.bzl", "COMMON_SOURCES_FLAG", "multiplatform_flags")
load("//core/quality:quality_tool.bzl", "helper_attr")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//java/private/quality:jvm_check.bzl", "JVM_CHECK_FIELDS", "jvm_check_args", "run_jvm_check", "skipped_check", "unused_deps_files", "upstream_check")
load("//java/private/quality:strict_flags.bzl", "KOTLINC_STRICT_FLAGS")

visibility(["//android/tests/...", "//kotlin/..."])

KotlincCheckInfo = provider(
    doc = "Output of the non-failing kotlinc check.",
    fields = JVM_CHECK_FIELDS,
)

_KT_TOOLCHAIN_TYPE = "@rules_kotlin//kotlin/internal:kt_toolchain_type"

_KOTLINC_JARS = [
    "annotations-13.0.jar",
    "kotlin-compiler.jar",
    "kotlin-daemon.jar",
    "kotlin-reflect.jar",
    "kotlin-script-runtime.jar",
    "kotlin-stdlib.jar",
    "kotlinx-coroutines-core-jvm.jar",
]

def _kotlinc_flags(toolchain, opts):
    """The kotlinc flags rules_kotlin compiles with: the target's options replace the toolchain's."""
    flags = list(kotlinc_options_to_flags(opts)) if opts else []
    for (value, toolchain_value, flag) in [
        (getattr(opts, "jvm_target", None), toolchain.jvm_target, "-jvm-target"),
        (getattr(opts, "api_version", None), toolchain.api_version, "-api-version"),
        (getattr(opts, "language_version", None), toolchain.language_version, "-language-version"),
    ]:
        if not value and toolchain_value:
            flags += [flag, toolchain_value]
    return flags

def _plugin_targets(attrs):
    """The plugins a Kotlin target lists and those its deps export."""
    targets = list(getattr(attrs, "plugins", []))
    for dep in getattr(attrs, "deps", []):
        if KtJvmInfo in dep:
            targets += dep[KtJvmInfo].exported_compiler_plugins.to_list()
    return targets

def _kotlin_plugins(targets):
    """Jars and options of the compiler plugins among the targets."""
    plugins = {}
    configs = {}
    for t in targets:
        if KtCompilerPluginInfo in t:
            plugins[t[KtCompilerPluginInfo].id] = t[KtCompilerPluginInfo]
        if KtPluginConfiguration in t:
            configs.setdefault(t[KtPluginConfiguration].id, []).append(t[KtPluginConfiguration])
    jars = []
    options = []
    for plugin in plugins.values():
        if not plugin.compile:
            continue
        classpath = [plugin.classpath]
        opts = list(plugin.options)
        if plugin.id in configs:
            cfg = plugin.merge_cfgs(plugin, configs[plugin.id])
            classpath.append(cfg.classpath)
            opts += cfg.options
        jars.append(depset(transitive = classpath))
        options += ["plugin:%s:%s=%s" % (plugin.id, o.key, o.value) for o in opts]
    return (depset(transitive = jars), options)

def _kotlinc_jar(f):
    return f.path if f.basename in _KOTLINC_JARS and f.dirname.endswith("/lib") else None

def _kotlinc_check(target, ctx, attrs):
    toolchain = ctx.toolchains[_KT_TOOLCHAIN_TYPE]
    if toolchain == None or not hasattr(ctx.rule.files, "srcs"):
        return []
    sources = [f for f in ctx.rule.files.srcs if f.extension in ["kt", "kts", "java"]]
    srcjars = [f for f in ctx.rule.files.srcs if f.extension == "srcjar"]
    if not [f for f in sources if f.extension != "java"] and not srcjars:
        return []
    plugin_targets = _plugin_targets(attrs)
    processors = [t.label for t in plugin_targets if JavaPluginInfo in t or KspPluginInfo in t]
    if processors:
        return skipped_check(KotlincCheckInfo, "the check cannot run the annotation processor %s; move sources that do not need it to a target without it" % str(processors[0]).replace("@@//", "//"))
    (plugin_jars, plugin_options) = _kotlin_plugins(plugin_targets)
    kotlin_home = toolchain.kotlin_home.files
    deps = [d for d in getattr(attrs, "deps", []) + getattr(attrs, "associates", []) if JavaInfo in d]
    classpath = depset(
        transitive = [d[JavaInfo].transitive_compile_time_jars for d in deps] +
                     [toolchain.jvm_stdlibs.transitive_compile_time_jars],
    )
    friends = target[KtJvmInfo].module_jars
    opts = attrs.kotlinc_opts[KotlincOptions] if getattr(attrs, "kotlinc_opts", None) else toolchain.kotlinc_options
    common_srcs = getattr(ctx.rule.files, "common_srcs", [])
    flags = _kotlinc_flags(toolchain, opts) + multiplatform_flags(sources, common_srcs)
    flags = [flag for flag in KOTLINC_STRICT_FLAGS if flag not in flags] + flags

    (log, args) = jvm_check_args(target, ctx, "kotlinc", sources, srcjars, classpath)
    args.add_all(kotlin_home, map_each = _kotlinc_jar, format_each = "compiler=%s")
    args.add_all(plugin_jars, format_each = "plugin=%s")
    args.add_all(plugin_options, format_each = "pluginopt=%s")
    args.add_all(friends, format_each = "friend=%s")
    args.add_all(flags, format_each = "kotlincopt=%s")
    args.add_joined(common_srcs, join_with = ",", format_joined = "kotlincopt=" + COMMON_SOURCES_FLAG)
    args.add(target[KtJvmInfo].module_name, format = "module=%s")
    run_jvm_check(ctx, "kotlinc", log, args, depset(
        sources + srcjars,
        transitive = [kotlin_home, classpath, plugin_jars, friends],
    ))
    known = [toolchain.jvm_stdlibs.transitive_compile_time_jars]
    return [KotlincCheckInfo(log = log, skipped = "", unused_deps = unused_deps_files(target, ctx, attrs, known))]

def _kotlinc_check_impl(target, ctx):
    attrs = ctx.rule.attr
    if hasattr(attrs, "upstream"):
        return upstream_check(attrs, KotlincCheckInfo)
    if KtJvmInfo not in target:
        return []
    return _kotlinc_check(target, ctx, attrs)

kotlinc_check_aspect = aspect(
    implementation = _kotlinc_check_impl,
    doc = "Type-checks a Kotlin target with kotlinc and records the diagnostics.",
    attr_aspects = ["upstream"],
    propagation_predicate = language_helper_admits("jvm"),
    toolchains = [config_common.toolchain_type(_KT_TOOLCHAIN_TYPE, mandatory = False)],
    attrs = dict(_kotlinc_check = helper_attr("kotlinc_check")),
)
