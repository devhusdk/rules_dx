"""No-install, network-denied consumer qualification targets."""

load("//cc/private/toolchain:pins.bzl", "GCC_VERSION", "LLVM_CLANG_VERSION", "MSVC_CL_BUILD")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_support.bzl", "compatible_with", "platform_support")
load("//rust:defs.bzl", "rust_test")
load("//tools/testing:nested_bazel.bzl", "NESTED_BAZEL_DATA", "NESTED_BAZEL_ENV", "NESTED_BAZEL_NETWORK_ENV", "NESTED_BAZEL_NETWORK_TAGS", "NESTED_BAZEL_TAGS", "nested_bazel_size")

COMPILER_PRODUCERS = {
    "gcc": "GCC: (GNU) " + GCC_VERSION,
    "llvm": "clang version " + LLVM_CLANG_VERSION,
    "msvc": "msvc 261." + MSVC_CL_BUILD,
}

MSVC_C_PRODUCER = "msvc 260." + MSVC_CL_BUILD

def _hermetic_manifest_impl(ctx):
    """Writes the consumer manifest and carries every file it names."""
    compiler = ctx.attr.compiler
    if compiler and compiler not in COMPILER_PRODUCERS:
        fail("%s: unknown compiler %r, want one of %s" % (ctx.label, compiler, sorted(COMPILER_PRODUCERS)))
    files = []
    for target, dest in ctx.attr.files.items():
        srcs = target.files.to_list()
        if len(srcs) != 1:
            fail("%s must name exactly one file for %s" % (target.label, dest))
        files.append({"dest": dest, "src": srcs[0].short_path})
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(out, json.encode_indent({
        "bazelversion": ctx.file._bazelversion.short_path,
        "compiler": {"name": compiler, "producer": COMPILER_PRODUCERS.get(compiler, "")},
        "coverage": ctx.attr.coverage,
        "covered": ctx.attr.covered,
        "dx": ctx.executable.dx.short_path if ctx.attr.dx else "",
        "failures": ctx.attr.failures,
        "fetch_fails": ctx.attr.fetch_fails,
        "generate": ctx.attr.generate,
        "files": files,
        "label": ctx.attr.qualification,
        "lint_findings": ctx.attr.lint_findings,
        "languages": ctx.attr.languages,
        "module": ctx.attr.module,
        "module_file": ctx.file._module.short_path,
        "module_fragment": ctx.file.module_fragment.short_path if ctx.file.module_fragment else "",
        "patterns": ctx.attr.patterns,
        "platform": ctx.attr.platform,
        "repo_name": ctx.attr.repo_name,
        "workspace_dir": ctx.attr.workspace_dir,
    }, indent = "  ") + "\n")
    runfiles = ctx.runfiles(
        files = [out, ctx.file._bazelversion, ctx.file._module] + ([ctx.file.module_fragment] if ctx.file.module_fragment else []) + ctx.files.files + ctx.files.srcs,
    )
    if ctx.attr.dx:
        runfiles = runfiles.merge(ctx.attr.dx[0][DefaultInfo].default_runfiles)
    return [DefaultInfo(files = depset([out]), runfiles = runfiles)]

hermetic_manifest = rule(
    implementation = _hermetic_manifest_impl,
    doc = "Describes one consumer workspace for hermetic qualification.",
    attrs = {
        "compiler": attr.string(doc = "Compiler the consumer artifacts must be built by (gcc, llvm or msvc); empty skips the check."),
        "coverage": attr.string_list(doc = "Consumer target patterns to run under coverage with the network denied."),
        "covered": attr.string_list(doc = "Consumer source paths the coverage report must show as hit."),
        "dx": attr.label(cfg = no_coverage_transition, executable = True, doc = "dx binary the consumer runs; only smoke consumers set it, so golden checks do not rebuild on dx edits."),
        "failures": attr.string_dict(doc = "Manual consumer targets that must fail to build, mapped to the log marker of the failure."),
        "fetch_fails": attr.bool(doc = "The consumer must fail at repository fetch: only the failures run, and no archive may be downloaded."),
        "generate": attr.bool(doc = "Run dx generate on the patterns with the network allowed before the fetch probe."),
        "files": attr.label_keyed_string_dict(
            allow_files = True,
            doc = "Consumer files mapped to their workspace-relative paths.",
        ),
        "languages": attr.string_list(mandatory = True, doc = "Languages this consumer qualifies."),
        "lint_findings": attr.string_dict(doc = "Findings dx lint must report, as tool:rule mapped to a decimal count; empty skips the lint probe."),
        "module": attr.string(mandatory = True, doc = "Consumer module name."),
        "module_fragment": attr.label(
            allow_single_file = True,
            doc = "MODULE.bazel lines added to the dx init snippet; appended to the dx init snippet.",
        ),
        "patterns": attr.string_list(mandatory = True, doc = "Consumer target patterns to fetch, build and test."),
        "platform": attr.string(doc = "Platform label passed to every consumer bazel command as --platforms; empty leaves the consumer default."),
        "qualification": attr.string(mandatory = True, doc = "Label of the qualification test."),
        "repo_name": attr.string(mandatory = True, doc = "Repository name the consumer gives rules_dx."),
        "srcs": attr.label_list(allow_files = True, doc = "rules_dx sources the consumer build reads."),
        "workspace_dir": attr.string(mandatory = True, doc = "Consumer workspace directory name."),
        "_bazelversion": attr.label(allow_single_file = True, default = "//:.bazelversion"),
        "_module": attr.label(allow_single_file = True, default = "//:MODULE.bazel"),
    },
)

PLATFORM_SUPPORT = platform_support(
    "//tools/testing/hermetic:defs.bzl",
    "HERMETIC_COMPATIBLE_WITH",
    [["@platforms//os:linux"], ["@platforms//os:macos"], ["@platforms//os:windows"]],
    [Label("@platforms//os:linux"), Label("@platforms//os:macos"), Label("@platforms//os:windows")],
)

HERMETIC_COMPATIBLE_WITH = compatible_with(PLATFORM_SUPPORT)

QUALIFICATION_TAGS = [
    "exclusive",
    "hermetic-qualification",
    "manual",
    "no-cache",
    "no-coverage",
    "no-remote",
    "no-sandbox",
    "requires-network",
]

def hermetic_qualification(
        name,
        languages,
        files,
        patterns,
        module_fragment = None,
        coverage = [],
        covered = [],
        compiler = "",
        failures = {},
        fetch_fails = False,
        generate = False,
        lint_findings = {},
        module = "hermetic_consumer",
        platform = "",
        repo_name = "my_dx",
        srcs = None,
        smoke = False,
        compatible_with = HERMETIC_COMPATIBLE_WITH,
        consumer_rows = [],
        workspace_dir = "consumer ws",
        **kwargs):
    """Declares a consumer manifest and a golden check; smoke instead runs the consumer on the nested Bazel harness."""
    srcs = srcs or []
    hermetic_manifest(
        name = name + "_manifest",
        testonly = True,
        compiler = compiler,
        coverage = coverage,
        covered = covered,
        dx = "//dx/launch:dx" if smoke else None,
        failures = failures,
        fetch_fails = fetch_fails,
        generate = generate,
        files = files,
        languages = languages,
        lint_findings = lint_findings,
        module = module,
        module_fragment = module_fragment,
        patterns = patterns,
        platform = platform,
        qualification = "//%s:%s" % (native.package_name(), name),
        repo_name = repo_name,
        srcs = srcs,
        target_compatible_with = HERMETIC_COMPATIBLE_WITH,
        workspace_dir = workspace_dir,
    )
    if not smoke:
        if kwargs:
            fail("hermetic_qualification %s takes %s only with smoke = True" % (name, ", ".join(sorted(kwargs))))
        golden = "//tools/testing/hermetic:golden/%s.txt" % name
        rust_test(
            name = name,
            srcs = ["//tools/testing/hermetic:manifest_golden_test.rs"],
            crate_root = "//tools/testing/hermetic:manifest_golden_test.rs",
            data = [":" + name + "_manifest", golden],
            env = {
                "DX_GOLDEN": "$(rootpath %s)" % golden,
                "DX_HERMETIC_MANIFEST": "$(rootpath :%s_manifest)" % name,
            },
            size = "small",
            tags = ["hermetic-golden"] + ["consumer-row:" + row for row in consumer_rows],
            target_compatible_with = compatible_with,
            deps = [
                "//tools/testing:dx_testing",
                "@crates//:serde_json",
            ],
        )
        return
    nested_bazel_test(
        name = name,
        timeout = kwargs.pop("timeout", "moderate"),
        srcs = ["//tools/testing/hermetic:harness_qualification_test.rs"],
        crate_root = "//tools/testing/hermetic:harness_qualification_test.rs",
        cache = name,
        cache_locks = kwargs.pop("cache_locks"),
        data = [":" + name + "_manifest", "//:lang_json", "//:module_srcs"] + select({
            "@platforms//os:windows": [],
            "//conditions:default": ["//core/coreutils:applets"],
        }),
        env = select({
            "@platforms//os:windows": {"DX_HERMETIC_MANIFEST": "$(rootpath :%s_manifest)" % name},
            "//conditions:default": {
                "DX_COREUTILS": "$(rootpaths //core/coreutils:applets)",
                "DX_HERMETIC_MANIFEST": "$(rootpath :%s_manifest)" % name,
            },
        }),
        tags = ["hermetic-consumer"] + ["consumer-row:" + row for row in consumer_rows],
        target_compatible_with = compatible_with,
        deps = [
            "//tools/testing:dx_testing",
            "//tools/testing/hermetic",
            "//tools/testing/nested:dx_nested",
            "//tools/testing/nested:dx_nested_fixtures",
        ],
        **kwargs
    )

def nested_bazel_test(name, *, network = False, cache = None, cache_locks = None, caches = "shared", data = None, env = None, size = None, tags = None, target_compatible_with = None, **kwargs):
    """Declares a rust_test that runs a nested Bazel with the shared tags, env, the cache set `cache` whose locks are `cache_locks`, and `caches = "private"` to stay off the shared cache root."""
    target_compatible_with = target_compatible_with or []
    cache_data = []
    cache_env = {}
    cache_tags = []
    if bool(cache) != bool(cache_locks):
        fail("cache and cache_locks go together")
    if caches not in ("shared", "private"):
        fail("%s: caches is %r, want \"shared\" or \"private\"" % (name, caches))
    if cache:
        repository_cache = "@nested_cache_%s//:cache" % cache
        locks = cache_locks
        cache_data = [repository_cache, locks]
        cache_env = {
            "DX_NESTED_CACHE_SET": cache,
            "DX_NESTED_LOCKS": "$(rlocationpaths %s)" % locks,
            "DX_NESTED_REPOSITORY_CACHE": "$(rlocationpath %s)" % repository_cache,
        }
        cache_tags = ["nested-cache"]
    if caches == "private":
        cache_env["DX_NESTED_CACHES"] = "private"
    rust_test(
        name = name,
        size = nested_bazel_size(name, size),
        data = (data or []) + cache_data + NESTED_BAZEL_DATA,
        env = {"RUST_TEST_THREADS": "1"} | (NESTED_BAZEL_NETWORK_ENV if network else NESTED_BAZEL_ENV) | cache_env | (env or {}),
        tags = (NESTED_BAZEL_NETWORK_TAGS if network else NESTED_BAZEL_TAGS) + cache_tags + (tags or []),
        target_compatible_with = target_compatible_with,
        **kwargs
    )
