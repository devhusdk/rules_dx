"""The libFuzzer binary rule and runner shared by the fuzz macros."""

load("//core:outputs.bzl", "dx_pick_kwargs")
load("//core:platform_key.bzl", "except_on", "exe_name", "on_os", "on_windows", "only_on")
load("//core:wrapper.bzl", "dx_run_env_attrs", "dx_run_environment", "dx_runtime_dlls", "dx_runtime_dlls_attr", "dx_symlink_with_siblings")
load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE")
load(":fuzz_bench.bzl", "dx_public_tags", "merge_tags", "split_runner_kwargs")
load(":no_coverage.bzl", "no_coverage_transition")

visibility(["//cc/...", "//core/...", "//d/...", "//dart/...", "//dotnet/...", "//elixir/...", "//erlang/...", "//fortran/...", "//go/...", "//java/...", "//javascript/...", "//lua/...", "//ocaml/...", "//php/...", "//python/...", "//ruby/...", "//rust/...", "//swift/...", "//typescript/..."])

DX_LLVM_ASAN_DYLIB = on_os([], macos = [Label("@llvm//runtimes/compiler-rt:clang_rt.asan.shared")])

def _asan_fuzzer_transition_impl(_settings, attr):
    return {
        "@llvm//config:asan": attr.asan,
        "@llvm//config:fuzzer": attr.pinned_libfuzzer,
    }

_asan_fuzzer_transition = transition(
    implementation = _asan_fuzzer_transition_impl,
    inputs = [],
    outputs = ["@llvm//config:asan", "@llvm//config:fuzzer"],
)

DxFuzzBinaryInfo = provider(
    doc = "The sanitizer settings a `dx_fuzz_binary` applies to its binary.",
    fields = {"asan": "Whether AddressSanitizer is on.", "fuzzer": "Whether the pinned libFuzzer is linked."},
)

def _dx_fuzz_binary_impl(ctx):
    binary = ctx.attr.binary
    executable, dlls = dx_symlink_with_siblings(ctx, binary[DefaultInfo].files_to_run.executable, dx_runtime_dlls(ctx))
    runfiles = ctx.runfiles(files = [executable] + dlls).merge(binary[DefaultInfo].default_runfiles)
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        DxFuzzBinaryInfo(asan = ctx.attr.asan, fuzzer = ctx.attr.pinned_libfuzzer),
    ]

dx_fuzz_binary = rule(
    implementation = _dx_fuzz_binary_impl,
    attrs = dx_runtime_dlls_attr() | {
        "runtime_dlls": attr.label_list(doc = "Shared libraries symlinked next to the executable, such as the AddressSanitizer dylib on macOS.", allow_files = [".dll", ".dylib"]),
        "binary": attr.label(doc = "Binary the runner executes.", executable = True, cfg = "target", mandatory = True),
        "data": attr.label_list(doc = "Files that `args` may expand; `binary` brings them at run time.", allow_files = True),
        "asan": attr.bool(default = True, doc = "Build `binary` with AddressSanitizer."),
        "pinned_libfuzzer": attr.bool(default = True, doc = "Link the pinned LLVM's libFuzzer. Off when the binary brings its own."),
    },
    cfg = _asan_fuzzer_transition,
    executable = True,
    toolchains = [COREUTILS_TOOLCHAIN_TYPE],
    doc = "Builds `binary` with the pinned LLVM's AddressSanitizer runtime when `asan` is on and, unless `pinned_libfuzzer` is off, its libFuzzer.",
)

def _without_fuzz_tag(tags):
    """Returns `tags` without the tag by which `dx fuzz` finds a target."""
    return [tag for tag in tags or [] if tag != "dx-fuzz"]

def dx_fuzz_binary_select(name, *, tags = None, visibility = None, testonly = True, target_compatible_with = None, deprecation = None, windows_libfuzzer = False, **kwargs):
    """Declares a fuzz binary with sanitized and unsanitized variants. The Windows one links the pinned libFuzzer only with windows_libfuzzer."""
    inner_tags = _without_fuzz_tag(tags)
    windows = only_on([Label("@platforms//os:windows")])
    not_windows = except_on([Label("@platforms//os:windows")])
    dx_fuzz_binary(
        name = name + "_asan",
        asan = True,
        testonly = testonly,
        tags = inner_tags,
        target_compatible_with = (target_compatible_with or []) + not_windows,
        visibility = ["//visibility:private"],
        **kwargs,
    )
    dx_fuzz_binary(
        name = name + "_noasan",
        asan = False,
        testonly = testonly,
        tags = inner_tags,
        target_compatible_with = (target_compatible_with or []) + windows,
        visibility = ["//visibility:private"],
        **(kwargs | {"pinned_libfuzzer": windows_libfuzzer}),
    )
    native.alias(
        name = name,
        actual = on_windows(":" + name + "_noasan", ":" + name + "_asan"),
        deprecation = deprecation,
        testonly = testonly,
        tags = tags,
        target_compatible_with = target_compatible_with,
        visibility = visibility,
    )

def _dx_fuzz_run_impl(ctx):
    runner = ctx.attr.runner[0][DefaultInfo].files_to_run.executable
    executable = ctx.actions.declare_file(exe_name(ctx.label.name, runner.extension == "exe"))
    ctx.actions.symlink(output = executable, target_file = runner, is_executable = True)
    runfiles = ctx.runfiles(files = [executable] + ctx.files.data).merge_all(
        [ctx.attr.runner[0][DefaultInfo].default_runfiles] + [data[DefaultInfo].default_runfiles for data in ctx.attr.data],
    )
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        dx_run_environment(ctx, RunEnvironmentInfo({"DX_RUNTIME_TOOL": "fuzz_run"})),
    ]

_dx_fuzz_run = rule(
    implementation = _dx_fuzz_run_impl,
    doc = "The runner executable that `dx fuzz` calls for one fuzz binary.",
    attrs = dx_run_env_attrs() | {
        "data": attr.label_list(doc = "Files the runner needs at run time.", allow_files = True),
        "runner": attr.label(doc = "The dx-runtime binary.", default = Label("@dx_prebuilt//:runtime"), executable = True, cfg = no_coverage_transition),
    },
    executable = True,
)

_TEST_ATTRS = ("flaky", "local", "shard_count", "size", "timeout")

def dx_fuzz_kind_rejection(name, kind):
    """Returns why the fuzz target `name` cannot be a rule of `kind`, or None: `bazel test` runs every test rule."""
    if kind.endswith("_test"):
        return "{}: a fuzz target cannot be a test rule, or `bazel test` would run it. Declare it with an executable rule.".format(name)
    return None

def dx_fuzz_attr_rejection(name, attrs):
    """Returns the rejection for test attributes on the fuzz target `name`, or None."""
    given = [attr for attr in _TEST_ATTRS if attr in attrs]
    if given:
        return "{}: a fuzz target is not a test, so it takes no {}. Remove {}.".format(name, ", ".join(given), "it" if len(given) == 1 else "them")
    return None

def dx_fuzz_runner(name, fuzz, engine = "libfuzzer", target = "", harness = None, args = None, env = None, data = None, toolchains = None, tags = None, visibility = None):
    """Defines the runner for a fuzz binary, with the tags of that binary except dx-fuzz. The fuzz binary runs with args and env, which may expand the labels in data and the make variables of toolchains. The target `name` must not be a test rule."""
    declared = native.existing_rule(name)
    rejection = dx_fuzz_kind_rejection(name, declared["kind"]) if declared else None
    if rejection:
        fail(rejection)
    _dx_fuzz_run(
        name = name + "_run",
        args = [engine, "$(rootpath {})".format(fuzz)] + ([target] if target else []) + (["$(rootpath {})".format(harness)] if harness else []) + (["--program-args"] + args + ["--end-program-args"] if args else []),
        data = [fuzz] + ([harness] if harness else []) + ((data or []) if args or env else []),
        env = env,
        tags = _without_fuzz_tag(tags),
        testonly = True,
        toolchains = toolchains,
        visibility = visibility,
    )

def dx_fuzz_target(name, rule, *, tags = None, visibility = None, engine = "libfuzzer", target = "", fuzz = None, harness = None, run_env = None, **attrs):
    """Declares a fuzz binary and its runner, which runs it with the args in attrs and with run_env."""
    rule(
        name = name,
        testonly = True,
        tags = merge_tags(tags, "dx-fuzz"),
        visibility = visibility,
        **attrs,
    )
    dx_fuzz_runner(name, fuzz or ":" + name, engine = engine, target = target, harness = harness, args = attrs.get("args"), env = run_env, data = attrs.get("data"), toolchains = attrs.get("toolchains"), tags = tags, visibility = visibility)

_MSVC_LINKOPTS = [
    "clang_rt.fuzzer.lib",
    "clang_rt.sancov_sections.lib",
    "/NODEFAULTLIB:clang_rt.ubsan_standalone.lib",
    "/NODEFAULTLIB:clang_rt.ubsan_standalone_cxx.lib",
]

def _by_libfuzzer(msvc, windows, unix, without):
    return select({
        Label("//core:windows_msvc_libfuzzer"): msvc,
        Label("//core:windows_libfuzzer"): windows,
        Label("@llvm//config:fuzzer_enabled"): unix,
        "//conditions:default": without,
    })

def dx_msvc_libfuzzer_linkopts():
    """Returns the link flags of a Windows binary that links the pinned libFuzzer, for a rule without a driver."""
    return _by_libfuzzer(_MSVC_LINKOPTS, [], [], [])

def dx_libfuzzer_flags():
    """Returns the compile flags of code below a binary that links the pinned libFuzzer, without AddressSanitizer on Windows."""
    return _by_libfuzzer(["-fsanitize=fuzzer"], [], ["-fsanitize=fuzzer,address"], [])

def dx_libfuzzer_inputs(name, driver_rule, driver_tags, msvc = False, **driver_kwargs):
    """Declares the fuzz driver and returns the compile flags, link flags and deps of a fuzz binary. With msvc, it links the pinned libFuzzer, without AddressSanitizer, on Windows too."""
    driver_rule(
        name = name + "_fuzz_driver",
        testonly = True,
        tags = driver_tags,
        visibility = ["//visibility:private"],
        **driver_kwargs,
    )
    driven = [":" + name + "_fuzz_driver"]
    unix = ["-fsanitize=fuzzer,address"]
    return struct(
        copts = _by_libfuzzer(["-fsanitize=fuzzer"] if msvc else [], [], unix, []),
        linkopts = _by_libfuzzer(_MSVC_LINKOPTS if msvc else [], [], unix, []),
        driver = _by_libfuzzer([] if msvc else driven, driven, [], driven),
    )

def dx_fuzz_test(
        name,
        binary_rule,
        binary_kwargs,
        tags = None,
        visibility = None,
        pinned_libfuzzer = True,
        fuzz_rule = None,
        fuzz_kwargs = None,
        engine = "libfuzzer",
        target = "",
        compatible_with = None,
        windows_libfuzzer = False,
        **kwargs):
    """Declares the private binary, the fuzz binary and its runner. compatible_with limits only the fuzz binary, for a binary_rule that adds its own limits."""
    rejection = dx_fuzz_attr_rejection(name, kwargs)
    if rejection:
        fail(rejection)
    build, run = split_runner_kwargs(kwargs)
    run.pop("env", None)
    if kwargs.get("args") or kwargs.get("env"):
        run.update(dx_pick_kwargs(kwargs, ("data",)))
    user_compatible_with = build.pop("target_compatible_with", None) or []
    run["target_compatible_with"] = user_compatible_with + (compatible_with or [])
    build |= binary_kwargs
    build["target_compatible_with"] = user_compatible_with + (binary_kwargs.get("target_compatible_with") or [])
    binary_rule(
        name = name + "_bin",
        visibility = ["//visibility:private"],
        testonly = True,
        tags = dx_public_tags(name, _without_fuzz_tag(tags)),
        **build,
    )
    if fuzz_rule == None:
        fuzz_rule = dx_fuzz_binary_select
        fuzz_kwargs = {"binary": ":" + name + "_bin", "pinned_libfuzzer": pinned_libfuzzer, "windows_libfuzzer": windows_libfuzzer} | (fuzz_kwargs or {})
    dx_fuzz_target(name, fuzz_rule, tags = tags, visibility = visibility, engine = engine, target = target, run_env = kwargs.get("env"), **(run | (fuzz_kwargs or {})))
