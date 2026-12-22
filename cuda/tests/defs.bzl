"""Test helpers for the dx CUDA family."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_cuda//cuda/private:providers.bzl", "CudaInfo")
load("//core:platform_key.bzl", "strip_exe", "target_is_windows", "windows_os_attr")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//core/testing:defs.bzl", "target_test")
load("//cuda/private:defs.bzl", "cuda_gpu_env")
load("//cuda/private/toolchain:check.bzl", "in_component")

visibility("private")

_COMPILER = "@rules_cuda//cuda:compiler"

def _clang_transition_impl(_settings, _attr):
    return {_COMPILER: "clang"}

_clang_transition = transition(
    implementation = _clang_transition_impl,
    inputs = [],
    outputs = [_COMPILER],
)

def _with_clang_impl(ctx):
    return [DefaultInfo(files = ctx.attr.target[0][DefaultInfo].files)]

with_clang_compiler = rule(
    implementation = _with_clang_impl,
    doc = "Analyzes one target with @rules_cuda//cuda:compiler set to clang.",
    attrs = {
        "target": attr.label(doc = "Target to analyze.", mandatory = True, cfg = _clang_transition),
    },
)

LABEL_SRCS = [Label("//cuda/tests:k.cu"), Label("//cuda/tests:main.cc")]

CudaCompileInfo = provider(
    doc = "Command lines of the nvcc compile actions of one target.",
    fields = {"commands": "List of (executable path, argv) tuples."},
)

def _compile_aspect_impl(target, ctx):
    commands = []
    if ctx.rule.kind in ("cuda_library", "cuda_objects"):
        for action in target.actions:
            if action.mnemonic == "CudaCompile":
                commands.append((action.argv[0], action.argv))
    upstream = getattr(ctx.rule.attr, "upstream", None)
    deps = upstream if type(upstream) == "list" else [upstream]
    for dep in deps:
        if dep != None and CudaCompileInfo in dep:
            commands.extend(dep[CudaCompileInfo].commands)
    return [CudaCompileInfo(commands = commands)]

_compile_aspect = aspect(
    implementation = _compile_aspect_impl,
    attr_aspects = ["upstream"],
)

_HOST_COMPILER_ATTRS = {"_windows_os": windows_os_attr()}

def _host_compiler(ctx):
    return "msvc_runtime" if target_is_windows(ctx) else "llvm"

def _assert_host_compiler(env, argv, allow_unsupported, host_compiler):
    if allow_unsupported:
        ccbin = argv[argv.index("-ccbin") + 1] if "-ccbin" in argv else ""
        asserts.true(env, host_compiler in ccbin, "-ccbin must come from the " + host_compiler + " module, got " + ccbin)
    asserts.equals(env, allow_unsupported, "--allow-unsupported-compiler" in argv, "--allow-unsupported-compiler in argv")

def _hermetic_impl(ctx):
    env = analysistest.begin(ctx)
    commands = analysistest.target_under_test(env)[CudaCompileInfo].commands
    asserts.true(env, len(commands) > 0, "expected at least one CudaCompile action")
    for executable, argv in commands:
        asserts.true(env, in_component(executable, "nvcc") and strip_exe(executable).endswith("nvcc/bin/nvcc"), "nvcc must come from the cuda_nvcc component, got " + executable)
        asserts.true(env, "-ccbin" in argv, "nvcc must get -ccbin")
        _assert_host_compiler(env, argv, ctx.attr.allow_unsupported, _host_compiler(ctx))
        for arg in argv:
            for part in arg.replace("=", " ").replace(",", " ").split(" "):
                asserts.false(env, part.startswith("/usr") or part.startswith("-I/usr") or part.startswith("-isystem/usr"), "argument reads the host system: " + arg)
    return analysistest.end(env)

hermetic_toolchain_test = analysistest.make(
    _hermetic_impl,
    doc = "Asserts nvcc, its host compiler and its include paths are all pinned repositories.",
    attrs = {"allow_unsupported": attr.bool(default = True)} | _HOST_COMPILER_ATTRS,
    extra_target_under_test_aspects = [_compile_aspect],
)

def _coverage_keep_impl(env, target):
    commands = target[CudaCompileInfo].commands
    asserts.true(env, len(commands) > 0, "expected at least one CudaCompile action")
    for _, argv in commands:
        asserts.true(env, "--keep-dir" in argv, "a coverage compile must keep nvcc intermediates in --keep-dir")
        asserts.false(env, "--objdir-as-tempdir" in argv, "--objdir-as-tempdir moves kept files out of --keep-dir")

coverage_keep_test = target_test(
    _coverage_keep_impl,
    doc = "Asserts a coverage compile keeps nvcc intermediates where the coverage collector reads them.",
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:instrumentation_filter": "^//cuda/tests/fixtures/saxpy[/:]",
    },
    extra_target_under_test_aspects = [_compile_aspect],
)

CudaLinkedCompilesInfo = provider(
    doc = "What the default outputs and coverage metadata of one cuda_library or cuda_objects build.",
    fields = {
        "compiles": "Number of CudaCompile actions they reach.",
        "objects": "Paths of the default outputs of the cuda_objects deps of an rdc cuda_library.",
        "read": "Dict of the paths the actions they reach read.",
    },
)

def _linked_compiles(target):
    producers = {}
    for action in target.actions:
        for output in action.outputs.to_list():
            producers[output.path] = action
    pending = [f.path for f in target[DefaultInfo].files.to_list() + target[InstrumentedFilesInfo].metadata_files.to_list()]
    seen = {}
    read = {}
    compiles = 0
    for _ in range(len(target.actions)):
        if not pending:
            break
        next_pending = []
        for path in pending:
            action = producers.get(path)
            if action == None:
                continue
            key = action.outputs.to_list()[0].path
            if key in seen:
                continue
            seen[key] = True
            if action.mnemonic == "CudaCompile":
                compiles += 1
                continue
            for f in action.inputs.to_list():
                read[f.path] = True
                next_pending.append(f.path)
        pending = next_pending
    return compiles, read

def _linked_compiles_aspect_impl(target, ctx):
    upstream = getattr(ctx.rule.attr, "upstream", None)
    if upstream != None:
        dep = upstream[0] if type(upstream) == "list" else upstream
        return [dep[CudaLinkedCompilesInfo]] if CudaLinkedCompilesInfo in dep else []
    if ctx.rule.kind not in ("cuda_library", "cuda_objects"):
        return []
    compiles, read = _linked_compiles(target)
    objects = []
    if getattr(ctx.rule.attr, "rdc", False):
        for dep in ctx.rule.attr.deps:
            if CudaInfo in dep and dep[CudaInfo].rdc_objects.to_list():
                objects.extend([f.path for f in dep[DefaultInfo].files.to_list()])
    return [CudaLinkedCompilesInfo(compiles = compiles, objects = objects, read = read)]

_linked_compiles_aspect = aspect(
    implementation = _linked_compiles_aspect_impl,
    attr_aspects = ["upstream"],
)

def _linked_compiles_impl(env, target):
    info = target[CudaLinkedCompilesInfo]
    asserts.equals(env, 1, info.compiles, "nvcc compiles the default outputs and coverage metadata reach")
    for path in info.objects:
        asserts.true(env, path in info.read, "the archive executables link must hold the default output " + path)

linked_compiles_test = target_test(
    _linked_compiles_impl,
    doc = "Asserts building a one-source CUDA target runs nvcc once, for the objects executables link.",
    extra_target_under_test_aspects = [_linked_compiles_aspect],
)

gcc_opt_linked_compiles_test = target_test(
    _linked_compiles_impl,
    doc = "Asserts the gcc opt build of a one-source CUDA target runs nvcc once, for the non-PIC objects executables link.",
    config_settings = {
        str(Label("//cc:compiler")): "gcc",
        "//command_line_option:compilation_mode": "opt",
    },
    extra_target_under_test_aspects = [_linked_compiles_aspect],
)

coverage_linked_compiles_test = target_test(
    _linked_compiles_impl,
    doc = "Asserts the coverage build of a one-source CUDA target runs nvcc once, keeping the files of the objects executables link.",
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:instrumentation_filter": "^//cuda/tests/fixtures/saxpy[/:]",
    },
    extra_target_under_test_aspects = [_linked_compiles_aspect],
)

def _strict_flags_impl(ctx):
    env = analysistest.begin(ctx)
    commands = analysistest.target_under_test(env)[CudaCompileInfo].commands
    asserts.true(env, len(commands) > 0, "expected at least one CudaCompile action")
    for _, argv in commands:
        for flag in ctx.attr.present:
            asserts.true(env, flag in argv, "nvcc must get " + flag)
        for flag in ctx.attr.absent:
            asserts.false(env, flag in argv, "nvcc must not get " + flag)
    return analysistest.end(env)

strict_flags_test = analysistest.make(
    _strict_flags_impl,
    doc = "Asserts which strict warning flags reach nvcc.",
    attrs = {
        "absent": attr.string_list(doc = "Flags nvcc must not get."),
        "present": attr.string_list(doc = "Flags nvcc must get."),
    },
    extra_target_under_test_aspects = [_compile_aspect],
)

def _component_sources_impl(env, target):
    asserts.true(env, QualitySourcesInfo in target, "component must declare its owned sources so real aspects skip it")
    if QualitySourcesInfo in target:
        asserts.equals(env, {}, target[QualitySourcesInfo].direct_sources)

component_sources_test = target_test(
    _component_sources_impl,
    doc = "Asserts a cuda_component_library owns no sources, so lint and format aspects do not read the redistributable.",
)

CudaDeviceLinkInfo = provider(
    doc = "CudaDeviceLink actions of a target and its upstream dependencies.",
    fields = {"links": "List of (argv, input paths) tuples."},
)

def _link_aspect_impl(target, ctx):
    links = []
    if ctx.rule.kind in ("cuda_library", "cuda_objects"):
        for action in target.actions:
            if action.mnemonic == "CudaDeviceLink":
                links.append((action.argv, [f.path for f in action.inputs.to_list()]))
    upstream = getattr(ctx.rule.attr, "upstream", None)
    deps = upstream if type(upstream) == "list" else [upstream]
    for dep in deps:
        if dep != None and CudaDeviceLinkInfo in dep:
            links.extend(dep[CudaDeviceLinkInfo].links)
    return [CudaDeviceLinkInfo(links = links)]

_link_aspect = aspect(
    implementation = _link_aspect_impl,
    attr_aspects = ["upstream"],
)

def _device_link_impl(ctx):
    env = analysistest.begin(ctx)
    links = analysistest.target_under_test(env)[CudaDeviceLinkInfo].links
    asserts.true(env, len(links) > 0, "expected at least one CudaDeviceLink action")
    for argv, inputs in links:
        asserts.true(env, "-ccbin" in argv, "device link must get -ccbin")
        _assert_host_compiler(env, argv, ctx.attr.allow_unsupported, _host_compiler(ctx))
        asserts.true(env, any(["cuda_crt" in arg for arg in argv]), "device link must get the cuda_crt include path")
        for arg in argv:
            for part in arg.replace("=", " ").replace(",", " ").split(" "):
                asserts.false(env, part.startswith("/usr") or part.startswith("-I/usr") or part.startswith("-isystem/usr"), "argument reads the host system: " + arg)
        asserts.true(env, any([path.endswith("crt/host_defines.h") for path in inputs]), "device link must declare crt/host_defines.h as an input")
    return analysistest.end(env)

device_link_hermetic_test = analysistest.make(
    _device_link_impl,
    doc = "Asserts the device link gets its host compiler and crt headers from pinned repositories.",
    attrs = {"allow_unsupported": attr.bool(default = True)} | _HOST_COMPILER_ATTRS,
    extra_target_under_test_aspects = [_link_aspect],
)

CudaActionEnvInfo = provider(
    doc = "Environments of the nvcc actions of a target and its upstream dependencies.",
    fields = {"envs": "List of (mnemonic, environment dict) tuples."},
)

def _env_aspect_impl(target, ctx):
    envs = []
    if ctx.rule.kind in ("cuda_library", "cuda_objects"):
        envs = [(action.mnemonic, action.env) for action in target.actions if action.mnemonic in ("CudaCompile", "CudaDeviceLink")]
    upstream = getattr(ctx.rule.attr, "upstream", None)
    deps = upstream if type(upstream) == "list" else [upstream]
    for dep in deps:
        if dep != None and CudaActionEnvInfo in dep:
            envs.extend(dep[CudaActionEnvInfo].envs)
    return [CudaActionEnvInfo(envs = envs)]

_env_aspect = aspect(
    implementation = _env_aspect_impl,
    attr_aspects = ["upstream"],
)

def _no_host_temp_impl(env, target):
    envs = target[CudaActionEnvInfo].envs
    asserts.equals(env, ["CudaCompile", "CudaDeviceLink"], sorted({mnemonic: True for mnemonic, _ in envs}))
    for mnemonic, action_env in envs:
        asserts.equals(env, [], [name for name in action_env if name in ("TEMP", "TMP")], mnemonic + " must leave the temp directory to Bazel")

no_host_temp_test = target_test(
    _no_host_temp_impl,
    doc = "Asserts no nvcc action names the temp directory of the user who fetched the toolchain.",
    extra_target_under_test_aspects = [_env_aspect],
)

gcc_hermetic_toolchain_test = analysistest.make(
    _hermetic_impl,
    doc = "Asserts nvcc under the gcc toolchain does not get --allow-unsupported-compiler.",
    attrs = {"allow_unsupported": attr.bool(default = False)} | _HOST_COMPILER_ATTRS,
    config_settings = {str(Label("//cc:compiler")): "gcc"},
    extra_target_under_test_aspects = [_compile_aspect],
)

gcc_device_link_hermetic_test = analysistest.make(
    _device_link_impl,
    doc = "Asserts the device link under the gcc toolchain does not get --allow-unsupported-compiler.",
    attrs = {"allow_unsupported": attr.bool(default = False)} | _HOST_COMPILER_ATTRS,
    config_settings = {str(Label("//cc:compiler")): "gcc"},
    extra_target_under_test_aspects = [_link_aspect],
)

_GPU_COMPUTE_CAPABILITY = str(Label("//cuda:gpu_compute_capability"))
_GPU_DRIVER = str(Label("//cuda:gpu_driver"))

def _gpu_device_transition_impl(_settings, attr):
    return {
        _GPU_COMPUTE_CAPABILITY: attr.compute_capability,
        _GPU_DRIVER: attr.driver,
    }

_gpu_device_transition = transition(
    implementation = _gpu_device_transition_impl,
    inputs = [],
    outputs = [_GPU_COMPUTE_CAPABILITY, _GPU_DRIVER],
)

def _with_gpu_device_impl(ctx):
    target = ctx.attr.target[0][DefaultInfo]
    built = target.files_to_run.executable
    executable = ctx.actions.declare_file(ctx.label.name + ("." + built.extension if built.extension else ""))
    ctx.actions.symlink(output = executable, target_file = built, is_executable = True)
    return [DefaultInfo(
        files = depset([executable]),
        runfiles = ctx.runfiles([executable] + [f for f in target.default_runfiles.files.to_list() if f != built]),
    )]

with_gpu_device = rule(
    implementation = _with_gpu_device_impl,
    doc = "Builds one executable for a declared GPU device.",
    attrs = {
        "compute_capability": attr.string(doc = "Declared compute capability, as X.Y.", mandatory = True),
        "driver": attr.string(doc = "Declared CUDA driver version, as X.Y.", mandatory = True),
        "target": attr.label(doc = "Executable to build.", mandatory = True, cfg = _gpu_device_transition),
    },
)

GpuTestTagsInfo = provider(
    doc = "Tags of one GPU cuda_test.",
    fields = {"tags": "List of tags."},
)

def _gpu_tags_aspect_impl(_target, ctx):
    return [GpuTestTagsInfo(tags = ctx.rule.attr.tags)]

_gpu_tags_aspect = aspect(implementation = _gpu_tags_aspect_impl)

_GPU_TEST_REFUSED = ["exclusive", "external", "local", "manual", "no-cache", "no-remote", "no-sandbox"]

def _gpu_test_declared_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    found = target[GpuTestTagsInfo].tags
    asserts.true(env, "resources:gpu:1" in found, "a GPU cuda_test must count one gpu resource, got " + str(found))
    asserts.true(env, "requires-gpu" in found, "a GPU cuda_test must carry requires-gpu, got " + str(found))
    asserts.equals(env, [], [name for name in _GPU_TEST_REFUSED if name in found])
    run_env = target[RunEnvironmentInfo].environment
    for key, value in cuda_gpu_env(ctx.attr.min_compute_capability, ctx.attr.min_driver).items():
        asserts.equals(env, value, run_env.get(key), key)
    return analysistest.end(env)

gpu_test_declared_test = analysistest.make(
    _gpu_test_declared_impl,
    doc = "Asserts a GPU cuda_test, analyzed for a declared GPU device, is compatible, counts the gpu resource and gets its requirements as env.",
    attrs = {
        "min_compute_capability": attr.string(mandatory = True),
        "min_driver": attr.string(mandatory = True),
    },
    config_settings = {
        _GPU_COMPUTE_CAPABILITY: "12.0",
        _GPU_DRIVER: "13.4",
    },
    extra_target_under_test_aspects = [_gpu_tags_aspect],
)
