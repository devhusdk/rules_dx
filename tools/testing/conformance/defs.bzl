"""Conformance suite: one language's build, test, coverage, lint, format and lock checks over a fixture."""

load("@bazel_lib//lib:transitions.bzl", "platform_transition_filegroup")
load("@dx_langs//:langs.bzl", "LANGS")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:native_test.bzl", "native_test")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_key.bzl", "only_on")
load("//core:rlocation.bzl", "runfiles_path")
load("//core:wrapper.bzl", "DxProfileToolsInfo")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/quality:families/core.bzl", "real_biome_format_aspect", "real_biome_lint_aspect", "real_docstrfmt_format_aspect", "real_format_aspect", "real_lint_aspect", "real_vale_lint_aspect")
load("//core/quality:families/xml.bzl", "real_xml_lint_aspect")
load("//core/quality:families/yaml.bzl", "real_yaml_format_aspect")
load("//core/quality:pipeline.bzl", "HAS_CHECKS_TAG")
load("//core/quality:sources.bzl", "CAPABILITIES")
load("//core/testing:check_targets.bzl", "check_tools_tests")
load("//core/testing:config_subject.bzl", "config_results", "config_subject", "config_subject_rule")
load("//core/testing:defs.bzl", "coverage_subject_settings")
load("//rust/private/quality:target_lint.bzl", "cross_lint_branches")
load("//tools/testing:rebuilt_identical.bzl", "rebuilt_identical_test")
load(":build_tools.bzl", "build_tools_test")
load(":pending.bzl", "PENDING")
load(":quality.bzl", "QUALITY_SUBJECTS")

visibility(["//..."])

TESTS = ["build_test", "coverage_test", "cross_test", "early_exit_test", "empty_test", "fail_test", "format_error_test", "format_test", "identical_test", "lint_error_test", "lint_test", "lock_test", "pass_test", "runfiles_test"]

_QUALITY_TESTS = {
    "format": ["format_test", "format_error_test"],
    "lint": ["lint_test", "lint_error_test"],
}

_QUALITY_KEYS = {
    "format": ["clean", "format_dirty", "format_source"],
    "lint": ["clean", "lint_dirty", "lint_line", "lint_rule", "lint_source"],
}

EMPTY_TEXT = "contains no tests. Add one, or remove the target."

_IDENTICAL_KEYS = ["compiles", "compiles_nothing", "given_toolchains", "rule", "targets", "tools", "unstable_mnemonics"]

_QUALITY_CONFIG = "default"

_QUALITY_CONFIGS = {
    "astro": "shared",
    "bicep": "shared",
    "dart": "tool_overrides",
    "dotnet": "shared",
    "flutter": "tool_overrides",
    "julia": "tool_overrides",
    "lua": "tool_overrides",
    "perl": "tool_overrides",
    "powershell": "tool_overrides",
    "scala": {"lint": "shared"},
    "svelte": "shared",
    "swift": "tool_overrides",
    "terraform": {"typecheck": "shared"},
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

_yaml_format_subject = config_subject_rule([real_yaml_format_aspect])

_JS_QUALITY_SUBJECTS = QUALITY_SUBJECTS["javascript"]

_PRETTIER_FORMAT_SUBJECT = {"format": _JS_QUALITY_SUBJECTS["format"]}

_CORE_QUALITY_SUBJECTS = {
    "api_spec": _JS_QUALITY_SUBJECTS,
    "asciidoc": {
        "lint": _core_lint_subject,
    },
    "astro": _JS_QUALITY_SUBJECTS,
    "cloudformation": _PRETTIER_FORMAT_SUBJECT | QUALITY_SUBJECTS["cloudformation"],
    "dockerfile": _PRETTIER_FORMAT_SUBJECT | QUALITY_SUBJECTS["dockerfile"],
    "helm": _PRETTIER_FORMAT_SUBJECT | QUALITY_SUBJECTS["kubernetes"],
    "javascript": {
        "format": _core_format_subject,
        "lint": _core_lint_subject,
    },
    "kubernetes": {"format": _yaml_format_subject} | QUALITY_SUBJECTS["kubernetes"],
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

_RUNNER = Label("//tools/testing/conformance:runner")

CASE_FILTER = "tests::conformance_case"

_CROSS_RUNNER = Label("//tools/testing/conformance:cross_runner")

# Each host cross builds to its own target here, so every host is a distinct
# cross_test case: it runs on every host under --//config:cross_tests (runner = None).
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
        **kwargs,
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
        **kwargs,
    )

def _env(mode, subject, text, pattern):
    return {
        "DX_CONFORMANCE_MODE": mode,
        "DX_CONFORMANCE_PATTERN": pattern,
        "DX_CONFORMANCE_SUBJECT": "$(rlocationpaths %s)" % subject,
        "DX_CONFORMANCE_TEXT": text,
    }

def _coverage_transition_impl(_settings, _attr):
    return coverage_subject_settings()

_coverage_transition = transition(
    implementation = _coverage_transition_impl,
    inputs = [],
    outputs = [
        "//command_line_option:collect_code_coverage",
        "//command_line_option:instrument_test_targets",
        "//command_line_option:instrumentation_filter",
    ],
)

_BazelCollectorInfo = provider(
    doc = "The coverage collector Bazel itself runs after a test.",
    fields = {"executable": "The File of the rule's _collect_cc_coverage attribute, or None."},
)

def _bazel_collector_impl(_target, ctx):
    collector = getattr(ctx.rule.executable, "_collect_cc_coverage", None)
    return [_BazelCollectorInfo(executable = collector)]

_bazel_collector_aspect = aspect(
    implementation = _bazel_collector_impl,
    doc = "Reads the attribute from which Bazel sets CC_CODE_COVERAGE_SCRIPT for every test of a rule.",
)

def _forward_subject(ctx, subject):
    executable = subject[DefaultInfo].files_to_run.executable
    collector = subject[_BazelCollectorInfo].executable if _BazelCollectorInfo in subject else None
    environment = {"CC_CODE_COVERAGE_SCRIPT": collector.path} if collector else {}
    if RunEnvironmentInfo in subject:
        environment = environment | subject[RunEnvironmentInfo].environment
    env_file = ctx.actions.declare_file(ctx.label.name + ".env")
    ctx.actions.write(env_file, "".join(["%s=%s\n" % (k, environment[k]) for k in sorted(environment)]))
    instrumented = subject[InstrumentedFilesInfo].instrumented_files.to_list() if InstrumentedFilesInfo in subject else []
    metadata = subject[InstrumentedFilesInfo].metadata_files if InstrumentedFilesInfo in subject else depset()
    manifest = ctx.actions.declare_file(ctx.label.name + ".coverage_manifest")
    ctx.actions.write(manifest, "".join(
        [f.path + "\n" for f in instrumented] +
        [(f.path if f.is_source else runfiles_path(ctx.workspace_name, f.short_path)) + "\n" for f in metadata.to_list()],
    ))
    profile_tools = [subject[DxProfileToolsInfo]] if DxProfileToolsInfo in subject else []
    return [DefaultInfo(
        files = depset([executable, env_file, manifest]),
        runfiles = subject[DefaultInfo].default_runfiles.merge(ctx.runfiles(files = [env_file, manifest] + ([collector] if collector else []), transitive_files = metadata)),
    )] + profile_tools

def _subject_impl(ctx):
    return _forward_subject(ctx, ctx.attr.subject)

def _transitioned_subject_impl(ctx):
    return _forward_subject(ctx, ctx.attr.subject[0])

dx_conformance_subject = rule(
    implementation = _subject_impl,
    attrs = {
        "subject": attr.label(cfg = "target", executable = True, mandatory = True),
    },
    doc = "Forwards the executable, runfiles and run environment of a subject.",
)

def _subject_rule(subject_cfg, aspects, doc):
    attrs = {
        "subject": attr.label(aspects = aspects, cfg = subject_cfg, executable = True, mandatory = True),
    }
    return rule(implementation = _transitioned_subject_impl, attrs = attrs, doc = doc)

_coverage_off_subject = _subject_rule(
    no_coverage_transition,
    [],
    "Forwards a subject built with code coverage off.",
)

_coverage_subject = _subject_rule(
    _coverage_transition,
    [_bazel_collector_aspect],
    "Forwards a subject built with code coverage on.",
)

def _differences(line, issue, fields):
    """Returns the arguments of rebuilt_identical_test from the fields of a pending line after the issue."""
    if "intermittent" not in fields:
        return struct(expected = fields, intermittent = {}, issue = issue)
    start = fields.index("intermittent")
    end = fields.index("because") if "because" in fields else len(fields)
    reason = " ".join(fields[end + 1:])
    if end <= start + 1 or not reason:
        fail("pending.bzl: want 'intermittent <difference>... because <reason>', got %r" % line)
    return struct(expected = fields[:start], intermittent = {difference: reason for difference in fields[start + 1:end]}, issue = issue)

def pending_error(line):
    """Returns why a line of pending.bzl is wrong, or empty when it is right."""
    fields = line.split(" ")
    if len(fields) < 5 or not fields[3].startswith("#") or not fields[3][1:].isdigit():
        return "pending.bzl: want '<lang> identical_test <platform> #<issue> <difference>...', got %r" % line
    if fields[1] != "identical_test":
        return "pending.bzl: only identical_test may be pending; a pending %s would be skipped, so fix it or give the reason in not_applicable: %r" % (fields[1], line)
    return ""

def _pending():
    """Returns the identical_test lines, by language and platform."""
    result = {}
    for line in PENDING.splitlines():
        if not line.strip():
            continue
        error = pending_error(line)
        if error:
            fail(error)
        fields = line.split(" ")
        lang, _, platform, issue = fields[:4]
        result.setdefault(lang, {})[platform] = _differences(line, issue, fields[4:])
    return result

def pending_issues():
    """Returns the numbers of the issues that the pending lines name."""
    return sorted({int(line.issue[1:]): None for platforms in _pending().values() for line in platforms.values()})

def _skipped(lang, test, not_applicable):
    skipped = {}
    for key in not_applicable:
        parts = key.split(":")
        if len(parts) > 2 or parts[0] not in TESTS:
            fail("%s: unknown not_applicable key %r" % (lang, key))
        if len(parts) == 2 and parts[1] not in HOST_PLATFORMS:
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
    allowed = [p for p in platforms if p not in skipped]
    if not allowed:
        return ["@platforms//:incompatible"]
    return only_on([Label("//tools/testing/conformance:" + p) for p in allowed])

def _identical_pending(lang):
    """Returns the arguments of rebuilt_identical_test from the pending line on the target platform."""
    pending = _pending().get(lang, {})
    lines = {Label("//tools/testing/conformance:" + platform): line for platform, line in pending.items() if platform != "*"}
    lines["//conditions:default"] = pending.get("*", struct(expected = [], intermittent = {}, issue = ""))
    return {
        "expected": select({condition: line.expected for condition, line in lines.items()}),
        "intermittent": select({condition: line.intermittent for condition, line in lines.items()}),
        "pending": select({condition: line.issue for condition, line in lines.items()}),
    }

def _entries(lang, labels, not_applicable):
    entries = []
    pending = _pending().get(lang, {})
    for test in TESTS:
        skipped = _skipped(lang, test, not_applicable)
        for platform in LANGS[lang]["platforms"]:
            reason = ""
            if "" in skipped:
                status = "n/a"
                reason = skipped[""]
            elif platform in skipped:
                status = "n/a"
                reason = skipped[platform]
            elif test == "identical_test" and ("*" in pending or platform in pending):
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
    entries = sorted(entries, key = lambda e: (e["lang"], e["capability"], e["platform"]))
    platforms = {lang: LANGS[lang]["platforms"] for lang in LANGS}
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(out, json.encode({"entries": entries, "platforms": platforms}))
    return [DefaultInfo(files = depset([out])), ConformanceManifestInfo(entries = entries)]

dx_conformance_manifest = rule(
    implementation = _aggregate_impl,
    attrs = {
        "manifests": attr.label_list(providers = [ConformanceManifestInfo]),
    },
    doc = "Writes one JSON with the entries of every language and the platforms of each.",
)

def dx_coverage_test(name, subject, covered_source, args = [], size = "small", uncovered_lines = [], **kwargs):
    """Declares a coverage test that requires every line of covered_source to run except uncovered_lines, which must be reported with no hits."""
    args_env = {"DX_CONFORMANCE_ARGS": " ".join(args)} if args else {}
    coverage_env = {"DX_CONFORMANCE_UNCOVERED": " ".join([str(line) for line in uncovered_lines])} if uncovered_lines else {}
    _coverage_off_subject(
        name = name + "_off_subject",
        subject = subject,
        testonly = True,
        visibility = ["//visibility:private"],
    )
    _case(
        name = name + "_off",
        runner = _RUNNER,
        data = [":" + name + "_off_subject"],
        env = dict(
            args_env,
            DX_CONFORMANCE_MODE = "coverage_off",
            DX_CONFORMANCE_SUBJECT = "$(rlocationpaths :%s_off_subject)" % name,
            DX_CONFORMANCE_TEXT = covered_source,
        ),
        size = size,
        **kwargs,
    )
    _coverage_subject(
        name = name + "_subject",
        subject = subject,
        testonly = True,
        visibility = ["//visibility:private"],
    )
    _case(
        name = name,
        runner = _RUNNER,
        data = [":" + name + "_subject"],
        env = dict(
            args_env | coverage_env,
            DX_CONFORMANCE_MODE = "coverage",
            DX_CONFORMANCE_SUBJECT = "$(rlocationpaths :%s_subject)" % name,
            DX_CONFORMANCE_TEXT = covered_source,
        ),
        size = size,
        **kwargs,
    )

def _quality_kinds(lang, quality, not_applicable):
    kinds = []
    for kind in sorted(_QUALITY_TESTS):
        runs = [_compatible_with(lang, test, not_applicable) != ["@platforms//:incompatible"] for test in _QUALITY_TESTS[kind]]
        if not any(runs):
            continue
        if kind not in _CORE_QUALITY_SUBJECTS.get(lang, QUALITY_SUBJECTS.get(lang, {})) and kind + "_subject" not in quality:
            fail("%s: %s tests need a %s entry in QUALITY_SUBJECTS of quality.bzl, a quality %s_subject rule, or a not_applicable entry" % (lang, kind, kind, kind))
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
    _case(
        name = name,
        runner = _RUNNER,
        data = [":" + name + "_results", source],
        env = {
            "DX_CONFORMANCE_MODE": mode,
            "DX_CONFORMANCE_SOURCE": "$(rlocationpath %s)" % source,
            "DX_CONFORMANCE_SUBJECT": "$(rlocationpaths :%s_results)" % name,
            "DX_CONFORMANCE_TEXT": text,
        },
        size = size,
        target_compatible_with = compatible,
        **kwargs,
    )

def _finding_text(rule, line):
    return "%s %d" % (rule, line)

def _lint_text(quality, kind):
    return _finding_text(quality["lint_rule"], quality["lint_line"]) if kind == "lint" else ""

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

def check_targets_error(quality, tags):
    """Returns why the suite cannot test the check targets of its fixtures, or an empty string.

    tags maps the key of each fixture to its tags, or to None for one that the package does not declare above the suite.
    """
    if tags["clean"] == None:
        return "declare the clean fixture %s in this package, above the suite, which tests its check targets" % quality["clean"]
    for kind in CAPABILITIES:
        if "no-" + kind in tags["clean"]:
            return "remove the tag no-%s from the clean fixture %s; it turns off a check that the suite tests" % (kind, quality["clean"])
    for key, found in tags.items():
        if found == None:
            return "declare the %s fixture %s in this package, above the suite, which tests its check targets" % (key, quality[key])
        if HAS_CHECKS_TAG not in found:
            return "the %s fixture %s has no check targets; declare it with a macro that passes checks" % (key, quality[key])
    return ""

def _fixture_tags(fixture):
    """Returns the tags of a fixture, or None when this package has not declared it yet."""
    label = native.package_relative_label(fixture)
    found = native.existing_rule(label.name) if label == native.package_relative_label(":" + label.name) else None
    return found["tags"] if found != None else None

def _check_target_tests(name, lang, quality, not_applicable, size, kwargs):
    """Adds the error tests of the suite again, over the check targets of its dirty fixtures, and tests that the check targets of the clean one can run every tool of its sources."""
    tags = {key: _fixture_tags(quality[key]) for key in ["clean"] + [kind + "_dirty" for kind in _QUALITY_TESTS] if key in quality}
    error = check_targets_error(quality, tags)
    if error:
        fail("%s: %s" % (lang, error))
    check_tools_tests(name = name, owner = native.package_relative_label(quality["clean"]).name)
    subjects = {}
    for kind in _QUALITY_TESTS:
        if kind + "_dirty" in quality:
            subjects |= {kind + "_dirty": quality[kind + "_dirty"] + "." + kind, kind + "_subject": config_subject}
    _quality_error_tests(name, lang, quality | subjects, not_applicable, size, kwargs)

def dx_quality_error_tests(name, lang, quality, size = "small", **kwargs):
    """Adds `<name>_lint_error_test` and `<name>_format_error_test` over more dirty fixtures of one conformance language."""
    _quality_error_tests(name, lang, quality, {}, size, kwargs)

def _quality_error_tests(name, lang, quality, not_applicable, size, kwargs):
    for kind in _quality_kinds(lang, dict(quality, clean = None), not_applicable):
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
            _compatible_with(lang, error, not_applicable),
            kwargs,
        )

def _check_target_test(name, lang, kind, mode, target, source, text, size, kwargs):
    _quality_case(name, lang, kind, mode, target, source, text, config_subject, size, [], kwargs)

def dx_format_error_test(name, lang, target, source, size = "small", **kwargs):
    """Checks that the results of a format check target rewrite source."""
    _check_target_test(name, lang, "format", "format_error", target, source, "", size, kwargs)

def dx_lint_error_test(name, lang, target, source, rule, line, size = "small", **kwargs):
    """Checks that the results of a lint check target report the rule at the line of source."""
    _check_target_test(name, lang, "lint", "lint_error", target, source, _finding_text(rule, line), size, kwargs)

def dx_typecheck_error_test(name, lang, target, source, rule, line, size = "small", **kwargs):
    """Checks that the results of a typecheck check target report the rule at the line of source."""
    _check_target_test(name, lang, "typecheck", "lint_error", target, source, _finding_text(rule, line), size, kwargs)

def dx_typecheck_test(name, lang, target, source, size = "small", **kwargs):
    """Checks that the results of a typecheck check target report nothing."""
    _check_target_test(name, lang, "typecheck", "lint", target, source, "", size, kwargs)

def dx_conformance_fail_test(name, subject, text, args = [], cases = {}, env = {}, size = "small", **kwargs):
    """Checks that the test subject, run with args and env, fails and prints text, and that its report maps each `class#name` to the status and message in cases."""
    _subject_test(name, "fail", subject, text, args, cases, env, size, kwargs)

def dx_conformance_early_exit_test(name, subject, text = "", args = [], env = {}, size = "small", **kwargs):
    """Checks that the test subject, run with args and env, passes, and with EXIT_EARLY set exits with 0 before its tests ended, does not pass and prints text."""
    _subject_test(name, "early_exit", subject, text, args, {}, env, size, kwargs)

def _subject_test(name, mode, subject, text, args, cases, env, size, kwargs):
    _coverage_off_subject(
        name = name + "_subject",
        subject = subject,
        testonly = True,
        target_compatible_with = kwargs.get("target_compatible_with", []),
        visibility = ["//visibility:private"],
    )
    _case(
        name = name,
        runner = _RUNNER,
        data = [":" + name + "_subject"],
        env = env | _env(mode, ":" + name + "_subject", text, "{case}") | ({"DX_CONFORMANCE_ARGS": " ".join(args)} if args else {}) | ({
            "DX_CONFORMANCE_CASES": "\n".join(sorted(["%s %s" % case for case in cases.items()])),
        } if cases else {}),
        size = size,
        **kwargs,
    )

def identical_targets(binary, identical, not_applicable):
    """Returns the targets that identical_test builds twice: the binary, unless the language has none that runs, and those of the suite."""
    return ([] if "build_test" in not_applicable else [binary]) + identical.get("targets", [])

def identical_error(identical, targets, runs):
    """Returns what is wrong with the identical argument of a suite, or an empty string."""
    unknown = [key for key in identical if key not in _IDENTICAL_KEYS]
    if unknown:
        return "identical has unknown key %r" % unknown[0]
    if runs and not targets:
        return "identical_test needs identical targets or a not_applicable entry"
    if runs and bool(identical.get("compiles")) == bool(identical.get("compiles_nothing")):
        return "identical needs either the mnemonics in compiles or a compiles_nothing reason"
    return ""

def empty_error(empty, runs):
    """Returns what is wrong with the empty argument of a suite, or an empty string."""
    unknown = [key for key in empty if key not in ["args", "subject", "text"]]
    if unknown:
        return "empty has unknown key %r" % unknown[0]
    if runs and not empty.get("subject"):
        return "empty_test needs an empty subject, or a not_applicable entry"
    if empty and not runs:
        return "empty is set but empty_test is not applicable"
    return ""

def early_exit_error(early_exit, runs):
    """Returns what is wrong with the early_exit argument of a suite, or an empty string."""
    unknown = [key for key in early_exit if key not in ["args", "subject", "text"]]
    if unknown:
        return "early_exit has unknown key %r" % unknown[0]
    if runs and not early_exit.get("subject"):
        return "early_exit_test needs an early_exit subject, or a not_applicable entry"
    if early_exit and not runs:
        return "early_exit is set but early_exit_test is not applicable"
    return ""

def dx_conformance_suite(name, lang, binary, expected, passing_test, failing_test, failing_case, covered_source, failing_pattern = "--- FAIL: {case}", empty = {}, identical = {}, lock = {}, runfiles = {}, quality = {}, not_applicable = {}, build_tools = {}, cross_runfile = "", cross_runfile_platforms = {}, cross_platforms = "//tools/platforms:", size = "small", early_exit = {}, **kwargs):
    """Declares the conformance tests of one language.

    empty holds the subject, a test target that loads its framework and has no test case, the args to run it with, and the text it prints when that differs from EMPTY_TEXT.
    early_exit holds the subject, a test target whose test code exits with 0 before the run ended, the args to run it with, and any text it prints.
    identical holds the arguments of the rebuilt_identical_test of the suite: more targets than binary to build twice, compiles or compiles_nothing,
    tools, given_toolchains and unstable_mnemonics, and rule for a rebuilt_identical_rule that sees the actions of another aspect.
    quality holds the clean and dirty fixtures. The error tests also run over the check targets of the dirty ones.
    build_tools maps each quality tool that a build of the binary, the passing test or an identical target reaches to the reason.
    cross_runfile_platforms maps a target platform to the one that cross_runfile is built for, when the target runs it under emulation.
    """
    if lang not in LANGS:
        fail("unknown lang %r" % lang)
    if not covered_source and "coverage_test" not in not_applicable:
        fail("%s: covered_source is required unless coverage_test is not applicable" % lang)
    for tool, reason in build_tools.items():
        if not reason:
            fail("%s: build_tools %r needs a reason" % (lang, tool))
    if lock:
        for key in ["ecosystem", "package", "manifest", "lockfile", "stale"]:
            if key not in lock:
                fail("%s: lock needs %r" % (lang, key))
        if ("binary" in lock) != ("expected" in lock):
            fail("%s: lock needs both 'binary' and 'expected', or neither" % lang)
        if _compatible_with(lang, "lock_test", not_applicable) == ["@platforms//:incompatible"]:
            fail("%s: lock is set but lock_test is not applicable" % lang)
    elif _compatible_with(lang, "lock_test", not_applicable) != ["@platforms//:incompatible"]:
        fail("%s: lock_test needs lock, or a not_applicable entry" % lang)
    if runfiles:
        for key in ["binary", "data", "expected"]:
            if key not in runfiles:
                fail("%s: runfiles needs %r" % (lang, key))
        if "tree_only" in runfiles and not runfiles["tree_only"]:
            fail("%s: runfiles tree_only needs a reason" % lang)
        if _compatible_with(lang, "runfiles_test", not_applicable) == ["@platforms//:incompatible"]:
            fail("%s: runfiles is set but runfiles_test is not applicable" % lang)
    elif _compatible_with(lang, "runfiles_test", not_applicable) != ["@platforms//:incompatible"]:
        fail("%s: runfiles_test needs runfiles, or a not_applicable entry" % lang)
    twice = identical_targets(binary, identical, not_applicable)
    identical_compatible = _compatible_with(lang, "identical_test", not_applicable)
    error = identical_error(identical, twice, identical_compatible != ["@platforms//:incompatible"])
    if error:
        fail("%s: %s" % (lang, error))
    empty_compatible = _compatible_with(lang, "empty_test", not_applicable)
    error = empty_error(empty, empty_compatible != ["@platforms//:incompatible"])
    if error:
        fail("%s: %s" % (lang, error))
    early_exit_compatible = _compatible_with(lang, "early_exit_test", not_applicable)
    error = early_exit_error(early_exit, early_exit_compatible != ["@platforms//:incompatible"])
    if error:
        fail("%s: %s" % (lang, error))
    prefix = name + "_" if name else ""
    quality_labels = _quality_tests(prefix, lang, quality, not_applicable, size, kwargs)
    if "clean" in quality:
        _check_target_tests(prefix + "check_target", lang, quality, not_applicable, size, kwargs)
    _coverage_off_subject(
        name = prefix + "pass_subject",
        subject = passing_test,
        testonly = True,
        target_compatible_with = _compatible_with(lang, "pass_test", not_applicable),
        visibility = ["//visibility:private"],
    )
    _coverage_off_subject(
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
        testonly = True,
        target_compatible_with = _compatible_with(lang, "coverage_test", not_applicable),
        visibility = ["//visibility:private"],
    )
    platform_transition_filegroup(
        name = prefix + "cross_binary",
        srcs = [binary],
        target_platform = _cross_select(lambda target: Label(cross_platforms + target)),
        testonly = True,
        target_compatible_with = _compatible_with(lang, "cross_test", not_applicable) + cross_tests_compatible_with(runner = None),
        visibility = ["//visibility:private"],
    )
    build_tools_test(
        name = prefix + "build_tools_test",
        size = "small",
        expected = sorted(build_tools),
        subjects = [binary, passing_test] + identical.get("targets", []),
        tools = LANGS[lang]["tools"],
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
        entries = json.encode(_entries(lang, {t: "//%s:%s%s" % (native.package_name(), prefix, t) for t in TESTS if (lock or t != "lock_test") and (runfiles or t != "runfiles_test") and (twice or t != "identical_test") and (empty or t != "empty_test") and (early_exit or t != "early_exit_test") and (t in quality_labels or t not in _QUALITY_TESTS["lint"] + _QUALITY_TESTS["format"])}, not_applicable)),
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
                env = _cross_select(lambda target: _env(mode, subject, cross_runfile_platforms.get(target, target), failing_pattern) | ({"DX_CONFORMANCE_CROSS_RUNFILE": cross_runfile} if cross_runfile else {}), {}),
                size = size,
                target_compatible_with = _compatible_with(lang, test, not_applicable) + cross_tests_compatible_with(runner = None),
                **kwargs,
            )
            continue
        _case(
            name = prefix + test,
            runner = _RUNNER,
            data = [subject],
            env = _env(mode, subject, text, failing_pattern),
            size = size,
            target_compatible_with = _compatible_with(lang, test, not_applicable),
            **kwargs,
        )

    _case(
        name = prefix + "coverage_off_test",
        runner = _RUNNER,
        data = [":" + prefix + "coverage_off_subject"],
        env = _env("coverage_off", ":" + prefix + "coverage_off_subject", covered_source, failing_pattern),
        size = size,
        target_compatible_with = _compatible_with(lang, "coverage_test", not_applicable),
        **kwargs,
    )

    if empty:
        dx_conformance_fail_test(
            name = prefix + "empty_test",
            size = size,
            args = empty.get("args", []),
            subject = empty["subject"],
            target_compatible_with = empty_compatible,
            text = empty.get("text", EMPTY_TEXT),
            **kwargs,
        )

    if early_exit:
        dx_conformance_early_exit_test(
            name = prefix + "early_exit_test",
            size = size,
            args = early_exit.get("args", []),
            subject = early_exit["subject"],
            target_compatible_with = early_exit_compatible,
            text = early_exit.get("text", ""),
            **kwargs,
        )

    if twice:
        identical.get("rule", rebuilt_identical_test)(
            name = prefix + "identical_test",
            size = "medium",
            compiles = identical.get("compiles", []),
            compiles_nothing = identical.get("compiles_nothing", ""),
            given_toolchains = identical.get("given_toolchains", []),
            target_compatible_with = identical_compatible,
            targets = twice,
            tools = identical.get("tools", []),
            unstable_mnemonics = identical.get("unstable_mnemonics", []),
            **(_identical_pending(lang) | kwargs),
        )

    if lock:
        _case(
            name = prefix + "lock_test",
            runner = _RUNNER,
            data = [lock["lockfile"], lock["manifest"], lock["stale"], Label("//cli/depcheck")] + ([lock["binary"]] if "binary" in lock else []),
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
            **kwargs,
        )

    if runfiles:
        _case(
            name = prefix + "runfiles_test",
            runner = _RUNNER,
            data = [runfiles["binary"]],
            env = {
                "DX_CONFORMANCE_ARGS": "_main/%s/%s" % (native.package_name(), runfiles["data"]),
                "DX_CONFORMANCE_MODE": "runfiles",
                "DX_CONFORMANCE_SUBJECT": "$(rlocationpaths %s)" % runfiles["binary"],
                "DX_CONFORMANCE_TEXT": runfiles["expected"],
            } | (select({
                "//conditions:default": {"DX_CONFORMANCE_TREE_ONLY": runfiles["tree_only"]},
                "@platforms//os:windows": {},
            }) if "tree_only" in runfiles else {}),
            size = size,
            target_compatible_with = _compatible_with(lang, "runfiles_test", not_applicable),
            **kwargs,
        )
