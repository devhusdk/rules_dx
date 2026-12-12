"""Conformance suite: one language's build, test, coverage, lint, format and lock checks over a fixture."""

load("@bazel_lib//lib:transitions.bzl", "platform_transition_filegroup")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:native_test.bzl", "native_test")
load("//core:platform_key.bzl", "on_windows", "only_on")
load("//core:rlocation.bzl", "runfiles_path")
load("//core/modules:langs.bzl", "LANGS")
load("//core/modules:platforms.bzl", "SUPPORTED_PLATFORMS")
load("//core/quality:families/core.bzl", "real_biome_format_aspect", "real_biome_lint_aspect", "real_docstrfmt_format_aspect", "real_format_aspect", "real_lint_aspect", "real_vale_lint_aspect")
load("//core/quality:families/xml.bzl", "real_xml_lint_aspect")
load("//core/quality/testdata:config_subject.bzl", "config_results", "config_subject_rule")
load("//rust:defs.bzl", "rust_test")
load("//rust/private/quality:target_lint.bzl", "cross_lint_branches")
load(":pending.bzl", "PENDING")
load(":quality.bzl", "QUALITY_SUBJECTS")

TESTS = ["build_test", "coverage_test", "cross_test", "fail_test", "format_error_test", "format_test", "lint_error_test", "lint_test", "lock_test", "pass_test", "runfiles_test"]

_QUALITY_TESTS = {
    "format": ["format_test", "format_error_test"],
    "lint": ["lint_test", "lint_error_test"],
}

_QUALITY_KEYS = {
    "format": ["clean", "format_dirty", "format_source"],
    "lint": ["clean", "lint_dirty", "lint_line", "lint_rule", "lint_source"],
}

_QUALITY_CONFIG = "default"

_QUALITY_CONFIGS = {
    "ansible": "shared",
    "api_spec": {"format": "shared"},
    "apple": "objc",
    "asciidoc": "shared",
    "astro": "shared",
    "avro": {"format": "shared"},
    "bicep": "shared",
    "capnproto": {"format": "shared"},
    "cmake": {"format": "shared"},
    "csharp": "shared",
    "dart": "tool_overrides",
    "dotnet": "shared",
    "elixir": "tool_overrides",
    "erlang": "tool_overrides",
    "flatbuffers": {"format": "shared"},
    "flutter": "tool_overrides",
    "fsharp": "shared",
    "haskell": "shared",
    "helm": "shared",
    "julia": "tool_overrides",
    "lua": "tool_overrides",
    "make": {"format": "shared"},
    "ocaml": {"lint": "shared"},
    "perl": "tool_overrides",
    "php": "tool_overrides",
    "powershell": "tool_overrides",
    "qt": {"format": "tool_overrides"},
    "rego": {"format": "shared"},
    "rst": "shared",
    "ruby": "tool_overrides",
    "scala": {"lint": "shared"},
    "sql": "shared",
    "svelte": "shared",
    "swift": "tool_overrides",
    "terraform": {"format": "shared"},
    "thrift": {"format": "shared"},
    "vue": "shared",
}

def quality_config(lang, kind):
    """Returns the test configuration of one language's lint or format tests."""
    config = _QUALITY_CONFIGS.get(lang, _QUALITY_CONFIG)
    if type(config) == "dict":
        return config.get(kind, _QUALITY_CONFIG)
    return config

_core_format_subject = config_subject_rule([real_format_aspect, real_biome_format_aspect, real_docstrfmt_format_aspect])

_core_lint_subject = config_subject_rule([real_lint_aspect, real_biome_lint_aspect, real_vale_lint_aspect])

_JS_QUALITY_SUBJECTS = QUALITY_SUBJECTS["javascript"]

_CORE_QUALITY_SUBJECTS = {
    "asciidoc": {
        "lint": _core_lint_subject,
    },
    "astro": _JS_QUALITY_SUBJECTS,
    "javascript": {
        "format": _core_format_subject,
        "lint": _core_lint_subject,
    },
    "mdx": {
        "format": _JS_QUALITY_SUBJECTS["format"],
        "lint": _core_lint_subject,
    },
    "rst": {
        "format": _core_format_subject,
        "lint": _core_lint_subject,
    },
    "svelte": _JS_QUALITY_SUBJECTS,
    "typescript": {
        "format": _core_format_subject,
        "lint": _core_lint_subject,
    },
    "vue": _JS_QUALITY_SUBJECTS,
}

_CONFORMANCE_QUALITY = Label("//tools/testing/conformance:conformance_quality")

_RUNFILES_MANIFEST = Label("//tools/testing/conformance:runfiles_manifest.rs")

_RUNNER = Label("//tools/testing/conformance:runner_test.rs")

_RUNNER_SRCS = [_RUNNER, _RUNFILES_MANIFEST]

_RUNNER_DEPS = [_CONFORMANCE_QUALITY, Label("//tools/testing:dx_testing")]

CASE_FILTER = "tests::conformance_case"

_CROSS_RUNNER = Label("//tools/testing/conformance:cross_runner")

_FLAG = Label("//tools/testing/conformance/subject:subject")

CROSS_TARGETS = {
    "linux_arm64": "linux_x86_64",
    "linux_x86_64": "linux_arm64",
    "macos_arm64": "linux_arm64",
    "windows_arm64": "windows_x86_64",
    "windows_x86_64": "windows_arm64",
}

def _cross_select(value, cross_lint = None):
    branches = {Label("//tools/testing/conformance:" + host): value(target) for host, target in CROSS_TARGETS.items()}
    branches["//conditions:default"] = value(CROSS_TARGETS["linux_x86_64"])
    if cross_lint != None:
        branches |= cross_lint_branches(cross_lint)
    return select(branches)

def _case(name, runner, data, env, **kwargs):
    """Declares one conformance case: a native_test that runs only the runner's ignored case fn."""
    native_test(
        name = name,
        src = runner,
        args = ["--ignored", "--exact", CASE_FILTER],
        data = data,
        env = env,
        **kwargs
    )

def dx_cross_case(name, subject, platform, **kwargs):
    """Declares a cross case asserting every image in subject targets platform."""
    _case(
        name = name,
        runner = _CROSS_RUNNER,
        data = [subject],
        env = {
            "DX_CONFORMANCE_SUBJECT": "$(rlocationpaths %s)" % subject,
            "DX_CONFORMANCE_TEXT": platform,
        },
        **kwargs
    )

def _env(mode, subject, text, pattern):
    return {
        "DX_CONFORMANCE_MODE": mode,
        "DX_CONFORMANCE_PATTERN": pattern,
        "DX_CONFORMANCE_SUBJECT": "$(rlocationpaths %s)" % subject,
        "DX_CONFORMANCE_TEXT": text,
    }

def _subject_transition_impl(_settings, _attr):
    return {str(_FLAG): True}

subject_transition = transition(
    implementation = _subject_transition_impl,
    inputs = [],
    outputs = [str(_FLAG)],
)

def _coverage_off_transition_impl(_settings, _attr):
    return {"//command_line_option:collect_code_coverage": False, str(_FLAG): True}

_coverage_off_transition = transition(
    implementation = _coverage_off_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:collect_code_coverage", str(_FLAG)],
)

WINDOWS_GCC_COVERAGE_OFF = ["-gcc_coverage_map_format"]

COVERAGE_INSTRUMENTATION_FILTER = "^//"

def coverage_subject_settings(features, windows):
    """Returns the build settings of a coverage subject."""
    if windows:
        features = features + [f for f in WINDOWS_GCC_COVERAGE_OFF if f not in features]
    return {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:features": features,
        "//command_line_option:instrument_test_targets": True,
        "//command_line_option:instrumentation_filter": COVERAGE_INSTRUMENTATION_FILTER,
        str(_FLAG): True,
    }

def _coverage_transition_impl(settings, attr):
    return coverage_subject_settings(settings["//command_line_option:features"], attr.windows)

_coverage_transition = transition(
    implementation = _coverage_transition_impl,
    inputs = ["//command_line_option:features"],
    outputs = [
        "//command_line_option:collect_code_coverage",
        "//command_line_option:features",
        "//command_line_option:instrument_test_targets",
        "//command_line_option:instrumentation_filter",
        str(_FLAG),
    ],
)

def _subject_impl(ctx):
    subject = ctx.attr.subject[0]
    executable = subject[DefaultInfo].files_to_run.executable
    environment = subject[RunEnvironmentInfo].environment if RunEnvironmentInfo in subject else {}
    env_file = ctx.actions.declare_file(ctx.label.name + ".env")
    ctx.actions.write(env_file, "".join(["%s=%s\n" % (k, environment[k]) for k in sorted(environment)]))
    instrumented = subject[InstrumentedFilesInfo].instrumented_files.to_list() if InstrumentedFilesInfo in subject else []
    metadata = subject[InstrumentedFilesInfo].metadata_files if InstrumentedFilesInfo in subject else depset()
    manifest = ctx.actions.declare_file(ctx.label.name + ".coverage_manifest")
    ctx.actions.write(manifest, "".join(
        [f.path + "\n" for f in instrumented] +
        [runfiles_path(ctx.workspace_name, f.short_path) + "\n" for f in metadata.to_list()],
    ))
    return [DefaultInfo(
        files = depset([executable, env_file, manifest]),
        runfiles = subject[DefaultInfo].default_runfiles.merge(ctx.runfiles(files = [env_file, manifest], transitive_files = metadata)),
    )]

def _subject_rule(subject_cfg, extra_attrs, doc):
    attrs = {
        "subject": attr.label(cfg = subject_cfg, executable = True, mandatory = True),
    }
    attrs.update(extra_attrs)
    return rule(implementation = _subject_impl, attrs = attrs, doc = doc)

dx_conformance_subject = _subject_rule(
    subject_transition,
    {},
    "Forwards the executable, runfiles and run environment of a subject built with the subject flag on.",
)

_coverage_off_subject = _subject_rule(
    _coverage_off_transition,
    {},
    "Forwards a subject built with the subject flag on and code coverage off.",
)

_coverage_subject = _subject_rule(
    _coverage_transition,
    {
        "windows": attr.bool(),
    },
    "Forwards a subject built with the subject flag and code coverage on.",
)

def subject_compatible_with():
    """Returns the target_compatible_with of a subject: built only under the subject transition."""
    return only_on([Label("//tools/testing/conformance/subject:subject_on")])

def _pending():
    result = {}
    for line in PENDING.splitlines():
        if not line.strip():
            continue
        fields = line.split(" ")
        if len(fields) != 3:
            fail("pending.bzl: want '<lang> <test> <platform>', got %r" % line)
        lang, test, platform = fields
        result.setdefault(lang, {}).setdefault(test, []).append(platform)
    return result

def _all_pending(lang):
    tests = _pending().get(lang, {})
    return all([test in tests and "*" in tests[test] for test in TESTS])

def pending_langs():
    """Returns the languages whose every suite test is pending on every platform."""
    return [lang for lang in LANGS if _all_pending(lang)]

def suite_langs():
    """Returns the languages that declare a conformance suite."""
    return [lang for lang in LANGS if not _all_pending(lang)]

def _skipped(lang, test, not_applicable):
    skipped = {}
    for key in not_applicable:
        parts = key.split(":")
        if len(parts) > 2 or parts[0] not in TESTS:
            fail("%s: unknown not_applicable key %r" % (lang, key))
        if len(parts) == 2 and parts[1] not in SUPPORTED_PLATFORMS:
            fail("%s: unknown platform in not_applicable key %r" % (lang, key))
        if parts[0] == test:
            skipped[parts[1] if len(parts) == 2 else ""] = not_applicable[key]
    return skipped

def _compatible_with(lang, test, not_applicable):
    platforms = LANGS[lang]["platforms"]
    if not platforms:
        fail("%s: lang.json platforms is empty" % lang)
    skipped = _skipped(lang, test, not_applicable)
    if "" in skipped:
        return ["@platforms//:incompatible"]
    pending = _pending().get(lang, {}).get(test, [])
    if "*" in pending:
        return ["@platforms//:incompatible"]
    allowed = [p for p in platforms if p not in skipped and p not in pending]
    if not allowed:
        return ["@platforms//:incompatible"]
    return only_on([Label("//tools/testing/conformance:" + p) for p in allowed])

def _entries(lang, labels, not_applicable):
    entries = []
    pending = _pending().get(lang, {})
    for test in TESTS:
        skipped = _skipped(lang, test, not_applicable)
        for platform in LANGS[lang]["platforms"] or ["*"]:
            reason = ""
            if "" in skipped:
                status = "n/a"
                reason = skipped[""]
            elif platform in skipped:
                status = "n/a"
                reason = skipped[platform]
            elif "*" in pending.get(test, []) or platform in pending.get(test, []):
                status = "pending"
                reason = "pending"
            else:
                status = "run"
            entries.append({
                "capability": test,
                "label": labels.get(test, ""),
                "lang": lang,
                "platform": platform,
                "reason": reason,
                "status": status,
            })
    return entries

ConformanceManifestInfo = provider(
    doc = "Conformance manifest entries of one language.",
    fields = {"entries": "List of entry dicts: lang, label, capability, platform, status, reason."},
)

def _manifest_impl(ctx):
    entries = json.decode(ctx.attr.entries)
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(out, json.encode({"entries": entries}))
    return [DefaultInfo(files = depset([out])), ConformanceManifestInfo(entries = entries)]

_manifest = rule(
    implementation = _manifest_impl,
    attrs = {"entries": attr.string(mandatory = True)},
)

def _aggregate_impl(ctx):
    entries = []
    for dep in ctx.attr.manifests:
        entries.extend(dep[ConformanceManifestInfo].entries)
    for lang in ctx.attr.pending_langs:
        entries.extend(_entries(lang, {}, {}))
    entries = sorted(entries, key = lambda e: (e["lang"], e["capability"], e["platform"]))
    platforms = {lang: LANGS[lang]["platforms"] for lang in LANGS}
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(out, json.encode({"entries": entries, "platforms": platforms}))
    return [DefaultInfo(files = depset([out])), ConformanceManifestInfo(entries = entries)]

dx_conformance_manifest = rule(
    implementation = _aggregate_impl,
    attrs = {
        "manifests": attr.label_list(providers = [ConformanceManifestInfo]),
        "pending_langs": attr.string_list(),
    },
    doc = "Writes one JSON with the entries of every language and the platforms of each.",
)

def dx_coverage_test(name, subject, covered_source, args = [], size = "small", **kwargs):
    """Declares a coverage test that requires covered_source to be fully executed."""
    args_env = {"DX_CONFORMANCE_ARGS": " ".join(args)} if args else {}
    _coverage_off_subject(
        name = name + "_off_subject",
        subject = subject,
        testonly = True,
        visibility = ["//visibility:private"],
    )
    rust_test(
        name = name + "_off",
        srcs = _RUNNER_SRCS,
        crate_root = _RUNNER,
        data = [":" + name + "_off_subject"],
        deps = _RUNNER_DEPS,
        env = dict(
            args_env,
            DX_CONFORMANCE_MODE = "coverage_off",
            DX_CONFORMANCE_SUBJECT = "$(rlocationpaths :%s_off_subject)" % name,
            DX_CONFORMANCE_TEXT = covered_source,
        ),
        size = size,
        **kwargs
    )
    _coverage_subject(
        name = name + "_subject",
        subject = subject,
        windows = on_windows(True, False),
        testonly = True,
        visibility = ["//visibility:private"],
    )
    rust_test(
        name = name,
        srcs = _RUNNER_SRCS,
        crate_root = _RUNNER,
        data = [":" + name + "_subject"],
        deps = _RUNNER_DEPS,
        env = dict(
            args_env,
            DX_CONFORMANCE_MODE = "coverage",
            DX_CONFORMANCE_SUBJECT = "$(rlocationpaths :%s_subject)" % name,
            DX_CONFORMANCE_TEXT = covered_source,
        ),
        size = size,
        **kwargs
    )

def _quality_kinds(lang, quality, not_applicable):
    kinds = []
    for kind in sorted(_QUALITY_TESTS):
        runs = [_compatible_with(lang, test, not_applicable) != ["@platforms//:incompatible"] for test in _QUALITY_TESTS[kind]]
        if not any(runs):
            continue
        if kind not in _CORE_QUALITY_SUBJECTS.get(lang, QUALITY_SUBJECTS.get(lang, {})) and kind + "_subject" not in quality:
            fail("%s: %s tests need a lang.json quality.aspects %s entry, a quality %s_subject rule, or a pending or not_applicable entry" % (lang, kind, kind, kind))
        for key in _QUALITY_KEYS[kind]:
            if key not in quality:
                fail("%s: quality needs %r" % (lang, key))
        kinds.append(kind)
    return kinds

def _quality_case(name, lang, kind, mode, fixture, source, text, subject_rule, size, compatible, kwargs):
    subject_rule(
        name = name + "_subject",
        config = quality_config(lang, kind),
        target = fixture,
        testonly = True,
        target_compatible_with = compatible,
        visibility = ["//visibility:private"],
    )
    config_results(
        name = name + "_results",
        config = quality_config(lang, kind),
        subject = ":" + name + "_subject",
        testonly = True,
        target_compatible_with = compatible,
        visibility = ["//visibility:private"],
    )
    rust_test(
        name = name,
        srcs = _RUNNER_SRCS,
        crate_root = _RUNNER,
        data = [":" + name + "_results", source],
        deps = _RUNNER_DEPS,
        env = {
            "DX_CONFORMANCE_MODE": mode,
            "DX_CONFORMANCE_SOURCE": "$(rlocationpath %s)" % source,
            "DX_CONFORMANCE_SUBJECT": "$(rlocationpaths :%s_results)" % name,
            "DX_CONFORMANCE_TEXT": text,
        },
        size = size,
        target_compatible_with = compatible,
        **kwargs
    )

def _lint_text(quality, kind):
    return "%s %d" % (quality["lint_rule"], quality["lint_line"]) if kind == "lint" else ""

def _quality_subject(lang, quality, kind):
    return quality.get(kind + "_subject") or (_CORE_QUALITY_SUBJECTS[lang] if lang in _CORE_QUALITY_SUBJECTS else QUALITY_SUBJECTS[lang])[kind]

def _quality_tests(prefix, lang, quality, not_applicable, size, kwargs):
    labels = []
    for kind in _quality_kinds(lang, quality, not_applicable):
        clean, error = _QUALITY_TESTS[kind]
        for test, fixture, mode in [(clean, quality["clean"], kind), (error, quality[kind + "_dirty"], kind + "_error")]:
            _quality_case(
                prefix + test,
                lang,
                kind,
                mode,
                fixture,
                quality[kind + "_source"],
                _lint_text(quality, kind),
                _quality_subject(lang, quality, kind),
                size,
                _compatible_with(lang, test, not_applicable),
                kwargs,
            )
            labels.append(test)
    return labels

_jupyter_lint_subject = config_subject_rule([real_lint_aspect])

_xml_lint_subject = config_subject_rule([real_xml_lint_aspect])

_FAMILY_LINT_SUBJECTS = {
    "jupyter": _jupyter_lint_subject,
    "xml": _xml_lint_subject,
}

def dx_family_lint_tests(name, family, clean, lint_dirty, lint_source, lint_rule, lint_line, size = "small", **kwargs):
    """Adds `<name>lint_test` and `<name>lint_error_test` for a file family that has no conformance language, run under the default config."""
    quality = {"lint_line": lint_line, "lint_rule": lint_rule}
    for test, fixture, mode in [("lint_test", clean, "lint"), ("lint_error_test", lint_dirty, "lint_error")]:
        _quality_case(
            name + test,
            family,
            "lint",
            mode,
            fixture,
            lint_source,
            _lint_text(quality, "lint"),
            _FAMILY_LINT_SUBJECTS[family],
            size,
            [],
            kwargs,
        )

def dx_quality_error_tests(name, lang, quality, size = "small", **kwargs):
    """Adds `<name>_lint_error_test` and `<name>_format_error_test` over more dirty fixtures of one conformance language."""
    for kind in _quality_kinds(lang, dict(quality, clean = None), {}):
        _, error = _QUALITY_TESTS[kind]
        _quality_case(
            name + "_" + error,
            lang,
            kind,
            kind + "_error",
            quality[kind + "_dirty"],
            quality[kind + "_source"],
            _lint_text(quality, kind),
            _quality_subject(lang, quality, kind),
            size,
            _compatible_with(lang, error, {}),
            kwargs,
        )

def dx_conformance_suite(name, lang, binary, expected, passing_test, failing_test, failing_case, covered_source, failing_pattern = "--- FAIL: {case}", lock = {}, runfiles = {}, quality = {}, not_applicable = {}, cross_runfile = "", cross_platforms = "//tools/platforms", size = "small", **kwargs):
    """Declares the conformance tests of one language."""
    if lang not in LANGS:
        fail("unknown lang %r" % lang)
    if _all_pending(lang):
        fail("%s: every test is pending on every platform; remove the `*` lines" % lang)
    if not covered_source and "coverage_test" not in not_applicable:
        fail("%s: covered_source is required unless coverage_test is not applicable" % lang)
    if lock:
        for key in ["ecosystem", "package", "manifest", "lockfile", "stale"]:
            if key not in lock:
                fail("%s: lock needs %r" % (lang, key))
        if ("binary" in lock) != ("expected" in lock):
            fail("%s: lock needs both 'binary' and 'expected', or neither" % lang)
        if _compatible_with(lang, "lock_test", not_applicable) == ["@platforms//:incompatible"]:
            fail("%s: lock is set but lock_test is pending or not applicable" % lang)
    elif _compatible_with(lang, "lock_test", not_applicable) != ["@platforms//:incompatible"]:
        fail("%s: lock_test needs lock, or a pending or not_applicable entry" % lang)
    if runfiles:
        for key in ["binary", "data", "expected"]:
            if key not in runfiles:
                fail("%s: runfiles needs %r" % (lang, key))
        if "tree_only" in runfiles and not runfiles["tree_only"]:
            fail("%s: runfiles tree_only needs a reason" % lang)
        if _compatible_with(lang, "runfiles_test", not_applicable) == ["@platforms//:incompatible"]:
            fail("%s: runfiles is set but runfiles_test is pending or not applicable" % lang)
    elif _compatible_with(lang, "runfiles_test", not_applicable) != ["@platforms//:incompatible"]:
        fail("%s: runfiles_test needs runfiles, or a pending or not_applicable entry" % lang)
    prefix = name + "_" if name else ""
    quality_labels = _quality_tests(prefix, lang, quality, not_applicable, size, kwargs)
    dx_conformance_subject(
        name = prefix + "pass_subject",
        subject = passing_test,
        testonly = True,
        target_compatible_with = _compatible_with(lang, "pass_test", not_applicable),
        visibility = ["//visibility:private"],
    )
    dx_conformance_subject(
        name = prefix + "fail_subject",
        subject = failing_test,
        testonly = True,
        target_compatible_with = _compatible_with(lang, "fail_test", not_applicable),
        visibility = ["//visibility:private"],
    )
    _coverage_off_subject(
        name = prefix + "coverage_off_subject",
        subject = passing_test,
        testonly = True,
        target_compatible_with = _compatible_with(lang, "coverage_test", not_applicable),
        visibility = ["//visibility:private"],
    )
    _coverage_subject(
        name = prefix + "coverage_subject",
        subject = passing_test,
        windows = on_windows(True, False),
        testonly = True,
        target_compatible_with = _compatible_with(lang, "coverage_test", not_applicable),
        visibility = ["//visibility:private"],
    )
    platform_transition_filegroup(
        name = prefix + "cross_binary",
        srcs = [binary],
        target_platform = _cross_select(lambda target: Label(cross_platforms + ":" + target)),
        testonly = True,
        target_compatible_with = _compatible_with(lang, "cross_test", not_applicable) + cross_tests_compatible_with(),
        visibility = ["//visibility:private"],
    )
    runs = {
        "build_test": (binary, "build", expected),
        "coverage_test": (":" + prefix + "coverage_subject", "coverage", covered_source),
        "cross_test": (":" + prefix + "cross_binary", "cross", None),
        "pass_test": (":" + prefix + "pass_subject", "pass", ""),
        "fail_test": (":" + prefix + "fail_subject", "fail", failing_case),
    }
    _manifest(
        name = prefix + "manifest",
        entries = json.encode(_entries(lang, {t: "//%s:%s%s" % (native.package_name(), prefix, t) for t in TESTS if (lock or t != "lock_test") and (runfiles or t != "runfiles_test") and (t in quality_labels or t not in _QUALITY_TESTS["lint"] + _QUALITY_TESTS["format"])}, not_applicable)),
        visibility = ["//:__subpackages__"],
    )
    for test, (subject, mode, text) in runs.items():
        if test == "lock_test":
            continue
        if mode == "cross":
            _case(
                name = prefix + test,
                runner = _CROSS_RUNNER,
                data = _cross_select(lambda _target: [subject], []),
                env = _cross_select(lambda target: _env(mode, subject, target, failing_pattern) | ({"DX_CONFORMANCE_CROSS_RUNFILE": cross_runfile} if cross_runfile else {}), {}),
                size = size,
                target_compatible_with = _compatible_with(lang, test, not_applicable) + cross_tests_compatible_with(),
                **kwargs
            )
            continue
        rust_test(
            name = prefix + test,
            srcs = _RUNNER_SRCS,
            crate_root = _RUNNER,
            data = [subject],
            deps = _RUNNER_DEPS,
            env = _env(mode, subject, text, failing_pattern),
            size = size,
            target_compatible_with = _compatible_with(lang, test, not_applicable),
            **kwargs
        )

    rust_test(
        name = prefix + "coverage_off_test",
        srcs = _RUNNER_SRCS,
        crate_root = _RUNNER,
        data = [":" + prefix + "coverage_off_subject"],
        deps = _RUNNER_DEPS,
        env = _env("coverage_off", ":" + prefix + "coverage_off_subject", covered_source, failing_pattern),
        size = size,
        target_compatible_with = _compatible_with(lang, "coverage_test", not_applicable),
        **kwargs
    )

    if lock:
        rust_test(
            name = prefix + "lock_test",
            srcs = _RUNNER_SRCS,
            crate_root = _RUNNER,
            data = [lock["lockfile"], lock["manifest"], lock["stale"], Label("//cli/depcheck")] + ([lock["binary"]] if "binary" in lock else []),
            deps = _RUNNER_DEPS,
            env = {
                "DX_CONFORMANCE_DEPCHECK": "$(rlocationpath %s)" % Label("//cli/depcheck"),
                "DX_CONFORMANCE_ECOSYSTEM": lock["ecosystem"],
                "DX_CONFORMANCE_LOCK": "$(rlocationpath %s)" % lock["lockfile"],
                "DX_CONFORMANCE_MANIFEST": "$(rlocationpath %s)" % lock["manifest"],
                "DX_CONFORMANCE_MODE": "lock",
                "DX_CONFORMANCE_PACKAGE": lock["package"],
                "DX_CONFORMANCE_STALE": "$(rlocationpath %s)" % lock["stale"],
                "DX_CONFORMANCE_SUBJECT": "$(rlocationpaths %s)" % lock["binary"] if "binary" in lock else "",
                "DX_CONFORMANCE_TEXT": lock.get("expected", ""),
            },
            size = size,
            target_compatible_with = _compatible_with(lang, "lock_test", not_applicable),
            **kwargs
        )

    if runfiles:
        rust_test(
            name = prefix + "runfiles_test",
            srcs = _RUNNER_SRCS,
            crate_root = _RUNNER,
            data = [runfiles["binary"]],
            deps = _RUNNER_DEPS,
            env = {
                "DX_CONFORMANCE_ARGS": "_main/%s/%s" % (native.package_name(), runfiles["data"]),
                "DX_CONFORMANCE_MODE": "runfiles",
                "DX_CONFORMANCE_SUBJECT": "$(rlocationpaths %s)" % runfiles["binary"],
                "DX_CONFORMANCE_TEXT": runfiles["expected"],
            } | ({"DX_CONFORMANCE_TREE_ONLY": runfiles["tree_only"]} if "tree_only" in runfiles else {}),
            size = size,
            target_compatible_with = _compatible_with(lang, "runfiles_test", not_applicable),
            **kwargs
        )
