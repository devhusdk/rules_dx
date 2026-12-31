"""Keyword-argument defaults shared by the java wrappers."""

load("@rules_java//java/common/rules:java_helper.bzl", "helper")
load("//core:wrapper.bzl", "dx_append_flags", "dx_prepend_flags", "dx_src_path", "dx_warnings_as_errors", "dx_warnings_flags")

visibility(["//java/tests", "//kotlin/private", "//scala/private"])

JAVA_LINT = "all,-processing,-serial"

# Why: ReturnValueIgnored also sets CheckReturnValue. A second entry for that name would undo an OFF of the user for either one.
JAVA_ERROR_PRONE_CHECKS = [
    "EmptyCatch",
    "CatchAndPrintStackTrace",
    "InterruptedExceptionSwallowed",
    "ReturnValueIgnored",
    "FutureReturnValueIgnored",
    "ReferenceEquality",
    "UnusedVariable",
    "UnusedMethod",
    "MissingOverride",
    "MissingCasesInEnumSwitch",
    "StringSplitter",
    "DefaultCharset",
    "JdkObsolete",
    "JavaUtilDate",
    "FieldCanBeFinal",
    "ThrowSpecificExceptions",
]

_ERROR_PRONE_DEFAULT_ERRORS = ["ReturnValueIgnored"]

def java_javacopts_with_warnings_as_errors(kwargs):
    """Returns kwargs with -Xlint:all, the Error Prone checks and -Werror on javacopts, before the user's own javacopts. warnings_as_errors = False drops -Werror and reports those checks as warnings, except the ones Error Prone itself makes errors."""
    _, severity = dx_warnings_as_errors(kwargs, "ERROR", "WARN")
    out = dx_warnings_flags(kwargs, "javacopts", ["-Werror"])
    return dx_prepend_flags(out, "javacopts", ["-Xlint:" + JAVA_LINT, "-parameters"] + ["-Xep:%s:%s" % (check, "ERROR" if check in _ERROR_PRONE_DEFAULT_ERRORS else severity) for check in JAVA_ERROR_PRONE_CHECKS])

_LANGUAGE_17 = Label("//java/private/toolchain/hub:language_17")

_LANGUAGE_17_ANDROID = Label("//java/private/toolchain/hub:language_17_android")

_SYSTEM_MODULE_FLAGS = ["--add-exports", "--add-reads", "--patch-module"]

def java_select_at_17(value, otherwise):
    """Returns a select of value at Java language level 17 outside Android, else otherwise."""
    return select({
        _LANGUAGE_17_ANDROID: otherwise,
        _LANGUAGE_17: value,
        "//conditions:default": otherwise,
    })

def java_release_kwargs(kwargs):
    """Returns java_* kwargs that compile with --release 17 at level 17, unless javac would refuse it or the target brings its own platform classes."""
    own = str(kwargs.get("javacopts"))
    if kwargs.get("bootclasspath") != None or any([flag in own for flag in _SYSTEM_MODULE_FLAGS]):
        return kwargs
    release = java_select_at_17(["--release", "17"], [])
    return dict(kwargs, javacopts = release + (kwargs.get("javacopts") or []))

# Why: a select key for Android targets, not a limit.
_ANDROID = Label("@platforms//os:android")

_ANDROID_SDK_API = Label("//android/private/library:sdk_api")

def jvm_platforms_name_android(platforms):
    """Returns whether a platforms list can hold an Android platform; a label can stand for any platform."""
    return any([entry.startswith("android") or ":" in entry or "/" in entry for entry in platforms or []])

def jvm_android_kwargs(srcs, kwargs):
    """Returns kwargs of a library that compiles against the Android SDK where it builds for Android."""
    if not srcs or not jvm_platforms_name_android(kwargs.get("platforms")):
        return kwargs
    return dx_append_flags(kwargs, "deps", select({_ANDROID: [_ANDROID_SDK_API], "//conditions:default": []}))

def java_android_kwargs(srcs, kwargs):
    """Returns java_library kwargs whose javac also takes the Android SDK as the platform classes."""
    out = jvm_android_kwargs(srcs, kwargs)
    if out == kwargs or kwargs.get("bootclasspath") != None:
        return out
    return dict(out, bootclasspath = select({_ANDROID: _ANDROID_SDK_API, "//conditions:default": None}))

def java_entry_class(name, srcs, package):
    """Returns the class java_* infers for the wrapper name, or None without a Java root."""
    path = None
    if type(srcs) == "list":
        for src in srcs:
            src_path = dx_src_path(package, src)
            if src_path != None and src_path.split("/")[-1] == name + ".java":
                path = src_path[:-len(".java")]
                break
    if path == None:
        path = helper.get_relative(package, name)
    segments = helper.java_segments(path)
    return ".".join(segments) if segments != None else None

def _java_unset(value):
    """Returns whether an entry attribute counts as unset."""
    return value == None or value == ""

def _java_entry_wanted(srcs, kwargs, attr):
    """Returns whether upstream would infer attr for these kwargs."""
    if not _java_unset(kwargs.get(attr)):
        return False
    use_testrunner = kwargs.get("use_testrunner")
    create_executable = kwargs.get("create_executable")
    if attr == "test_class":
        return use_testrunner == None or use_testrunner == True
    if create_executable != None and create_executable != True:
        return False
    if use_testrunner != None and use_testrunner != False:
        return False
    return srcs != None and srcs != []

def java_entry_kwargs(name, srcs, package, kwargs, attr):
    """Returns kwargs with attr set to the inferred class when upstream would infer one."""
    if not _java_entry_wanted(srcs, kwargs, attr):
        return kwargs
    entry = java_entry_class(name, srcs, package)
    if entry == None:
        return kwargs
    return dict(kwargs, **{attr: entry})

def java_entry_error(name, srcs, package, kwargs, attr):
    """Returns the error for a wrapper that needs attr but cannot infer it, or None."""
    if not _java_entry_wanted(srcs, kwargs, attr):
        return None
    if java_entry_class(name, srcs, package) != None:
        return None
    kind = "java_test" if attr == "test_class" else "java_binary"
    return "%s //%s:%s: cannot infer %s from srcs or package; set %s." % (kind, package, name, attr, attr)

def junit_console_kwargs(kwargs):
    """Returns the kwargs of a test on the JUnit console launcher with the listeners that fail it when it contains no test or ends before its tests did."""
    if kwargs.get("main_class") != "org.junit.platform.console.ConsoleLauncher":
        return kwargs
    return dx_append_flags(kwargs, "runtime_deps", [Label("//java/private/junit:console_listeners")])

_JUNIT_RUNNERS = {
    "junit_platform": struct(
        library = Label("//java/private/junit:platform_runner"),
        main_class = "dx.junit.PlatformRunner",
    ),
}

def junit_runner_kwargs(kind, name, kwargs, runners = _JUNIT_RUNNERS):
    """Returns the kwargs of a test with its runner attribute turned into a main class, and the rejection for a bad runner."""
    out = {attr: value for attr, value in kwargs.items() if attr != "runner"}
    runner = kwargs.get("runner")
    if runner == None:
        return out, None
    where = "%s //%s:%s runner" % (kind, native.package_name(), name)
    if runner not in runners:
        return out, "%s must be %s, got %r." % (where, " or ".join(["\"%s\"" % known for known in sorted(runners)]), runner)
    if not _java_unset(kwargs.get("main_class")) or kwargs.get("use_testrunner") == False:
        return out, "%s sets the main class; remove runner, or remove main_class and use_testrunner." % where
    out["main_class"] = runners[runner].main_class
    return dx_append_flags(out, "runtime_deps", [runners[runner].library]), None

def jvm_test_classes_kwargs(name, srcs, kwargs, inferred_class):
    """Returns the kwargs of a test on a dx or Bazel runner with every test class of its srcs selected, unless it names its class. The rules need a class: without an inferred one it is the target name, which the runner passes over."""
    if not srcs or not _java_unset(kwargs.get("test_class")) or kwargs.get("use_testrunner") == False:
        return kwargs
    out = kwargs
    if _java_unset(kwargs.get("main_class")):
        out = dx_append_flags(kwargs, "runtime_deps", [Label("//java/private/junit:junit4_runner")])
        out["main_class"] = "dx.junit.JUnit4Runner"
    elif kwargs["main_class"] != _JUNIT_RUNNERS["junit_platform"].main_class:
        return kwargs
    jar = "/".join([part for part in [native.repo_name() or "_main", native.package_name(), name + "_upstream.jar"] if part])
    out = dx_append_flags(out, "jvm_flags", ["-Ddx.test_jar=" + jar])
    return dict(out, test_class = inferred_class or name)

def java_test_main_class(name, srcs, package, kwargs, runner):
    """Returns the main class a java_test forwards."""
    if not _java_unset(kwargs.get("main_class")):
        return kwargs["main_class"]
    if kwargs.get("use_testrunner") != False:
        return runner
    return java_entry_kwargs(name, srcs, package, kwargs, "main_class").get("main_class")
