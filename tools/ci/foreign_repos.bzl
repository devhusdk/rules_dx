"""Tests that the linux analysis of a package does not reach the toolchain repos of macOS or Windows."""

load("@llvm//platforms:common.bzl", "SUPPORTED_EXECS")
load("@llvm//toolchain:selects.bzl", "platform_resource_dir")
load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_TYPE")
load("@rules_perl//perl:platforms.bzl", PERL_PLATFORMS = "PLATFORMS")
load("//cc/private/toolchain/msvc:repos.bzl", MSVC_HUB = "HUB_NAME", MSVC_RUNTIME = "RUNTIME_NAME", WINDOWS_SDK = "SDK_NAME")
load("//core/modules:platforms.bzl", "PLATFORMS")
load("//d/private/toolchain:pins.bzl", "LDC_CELLS", "LDC_CROSS_CELLS")
load("//d/private/toolchain:repos.bzl", "ldc_release_repository_name", "ldc_repository_name")
load("//deploy/private/release/cosign:cosign.bzl", "COSIGN_PLATFORMS")
load("//rust/private/quality:host.bzl", "CLIPPY_ALL_HOSTS_TAG")

visibility(["//cc/private/toolchain/clang_cl", "//deploy/private/release", "//deploy/private/release/notice", "//perl/tests"])

def _repo_name(apparent):
    return Label("@" + apparent + "//:BUILD.bazel").repo_name

def _perl_os(platform):
    oses = [Label(c).name for c in platform.target_compatible_with if Label(c).package == "os"]
    if len(oses) != 1:
        fail("rules_perl platform %s must carry exactly one @platforms//os constraint, got %s" % (platform.name, platform.target_compatible_with))
    return oses[0]

def foreign_repos(host_os):
    """Returns the canonical names of the toolchain repos that serve only other hosts than `host_os`."""
    return sorted(
        [platform_resource_dir(os, cpu).repo_name for os, cpu in SUPPORTED_EXECS if host_os != os] +
        [_repo_name("cosign_" + key) for key, pin in COSIGN_PLATFORMS.items() if host_os != pin["os"]] +
        [_repo_name(ldc_repository_name(cell)) for cell in LDC_CELLS if host_os != PLATFORMS[cell]["os"]] +
        [_repo_name(ldc_release_repository_name(cell)) for cell in ["macos_arm64", "windows_x86_64"] if host_os != PLATFORMS[cell]["os"]] +
        [_repo_name(ldc_repository_name(name)) for name, cross in LDC_CROSS_CELLS.items() if host_os != PLATFORMS[cross.host]["os"]] +
        [_repo_name("perl_" + p.name) for p in PERL_PLATFORMS if host_os != _perl_os(p)] +
        [_repo_name(name) for name in [MSVC_HUB, MSVC_RUNTIME, WINDOWS_SDK]],
    )

def reached_llvm_repo_message():
    """Returns the failure message a linux host gets when its analysis reaches its own llvm repo, per exec cpu."""
    return select({
        "@platforms//cpu:" + cpu: "reaches the foreign toolchain repos " + platform_resource_dir("linux", cpu).repo_name
        for cpu in ["x86_64", "aarch64"]
    })

_TOOLCHAIN_TYPES = [
    CC_TOOLCHAIN_TYPE,
    Label("//d:toolchain_type"),
    Label("//perl:exec_toolchain_type"),
    Label("//perl:toolchain_type"),
    Label("//python/private/toolchain:toolchain_type"),
    Label("@llvm//toolchain/reset:toolchain_type"),
    Label("@rules_rust//rust:toolchain_type"),
]

_ReposInfo = provider("The canonical repo names a target's analysis reaches.", fields = ["repos"])

def _targets(value):
    if type(value) == "Target":
        return [value]
    if type(value) == "list":
        return [item for item in value if type(item) == "Target"]
    if type(value) == "dict":
        return [item for pair in value.items() for item in pair if type(item) == "Target"]
    return []

def _repos(target):
    return target[_ReposInfo].repos if _ReposInfo in target else depset([target.label.repo_name])

def _repos_aspect_impl(target, ctx):
    deps = [dep for name in dir(ctx.rule.attr) for dep in _targets(getattr(ctx.rule.attr, name))]
    deps += [ctx.rule.toolchains[t] for t in _TOOLCHAIN_TYPES if t in ctx.rule.toolchains and ctx.rule.toolchains[t] != None]
    return [_ReposInfo(repos = depset([target.label.repo_name], transitive = [_repos(dep) for dep in deps]))]

_repos_aspect = aspect(
    implementation = _repos_aspect_impl,
    attr_aspects = ["*"],
    toolchains_aspects = [str(t) for t in _TOOLCHAIN_TYPES],
)

def _foreign_repos_test_impl(ctx):
    reached = sorted([repo for repo in _repos(ctx.attr.target).to_list() if repo in ctx.attr.foreign])
    if reached:
        fail("the analysis of %s reaches the foreign toolchain repos %s" % (ctx.attr.target.label, ", ".join(reached)))
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.write(script, "#!/bin/sh\nexit 0\n", is_executable = True)
    return [DefaultInfo(executable = script)]

foreign_repos_test = rule(
    implementation = _foreign_repos_test_impl,
    doc = "Fails analysis when `target` reaches any repo in `foreign`.",
    attrs = {
        "foreign": attr.string_list(mandatory = True),
        "target": attr.label(aspects = [_repos_aspect], mandatory = True),
    },
    test = True,
)

def _foreign_repos_tests_impl(name, visibility):
    foreign = foreign_repos("linux")
    for rule_name, rule in native.existing_rules().items():
        tags = rule.get("tags", ())
        if "manual" in tags or CLIPPY_ALL_HOSTS_TAG in tags:
            continue
        foreign_repos_test(
            name = "%s_%s_test" % (name, rule_name),
            size = "small",
            foreign = foreign,
            target = ":" + rule_name,
            target_compatible_with = ["@platforms//os:linux"],
            visibility = visibility,
        )

foreign_repos_tests = macro(
    implementation = _foreign_repos_tests_impl,
    doc = "Adds one linux `foreign_repos_test` per non-manual rule of the package, wherever the BUILD file declares it, except cross-host clippy tests.",
    finalizer = True,
)
