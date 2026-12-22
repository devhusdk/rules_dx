"""Project-owned Starlark testing facade."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform_key.bzl", "exe_name", "strip_exe", "target_is_windows", "windows_os_attr")
load("//core:rlocation.bzl", "rlocation_path")
load(":providers.bzl", "DxSubjectInfo", "display_label")

DxAspectInfo = provider(
    doc = "Aspect observations derived without subject cooperation.",
    fields = {
        "fields": "Observations the aspect saw.",
    },
)

DxConfigInfo = provider(
    doc = "Configuration observations a subject rule exposes to starlark_test.",
    fields = {
        "fields": "Configuration observations.",
    },
)

def _dx_aspect_note_impl(target, ctx):
    """Derives one aspect note without subject cooperation."""
    fields = {
        "aspect_seen": "True",
        "subject_label": display_label(target.label),
    }
    if DxSubjectInfo in target:
        fields["field_count"] = str(len(target[DxSubjectInfo].fields.keys()))
        fields["has_subject"] = "True"
    else:
        fields["field_count"] = "0"
        fields["has_subject"] = "False"
    seen = []
    for dep in getattr(ctx.rule.attr, "deps", []):
        if DxAspectInfo in dep:
            label = dep[DxAspectInfo].fields.get("subject_label", "")
            if label != "":
                seen.append(label)
    if len(seen) > 0:
        fields["transitive"] = ",".join(sorted(seen))
    fields["transitive_count"] = str(len(seen))
    return [DxAspectInfo(fields = fields)]

dx_aspect_note = aspect(
    implementation = _dx_aspect_note_impl,
    doc = "Derives one aspect note for a target.",
    attr_aspects = ["deps"],
)

def fake_file(**fields):
    """Builds a stand-in File with the given fields for BUILD files."""
    return struct(**fields)

def label_string(label):
    """Returns the Label for a string, for BUILD files."""
    return Label(label)

def expect_equal(name, actual, expected):
    """Builds one equality-check record as a JSON string."""
    return json.encode({
        "actual": actual,
        "expected": expected,
        "kind": "equal",
        "name": name,
    })

def expect_true(name, actual):
    """Builds one boolean-true record."""
    return json.encode({
        "actual": actual,
        "kind": "true",
        "name": name,
        "passed": actual == True,
    })

def expect_false(name, actual):
    """Builds one boolean-false record."""
    return json.encode({
        "actual": actual,
        "kind": "false",
        "name": name,
        "passed": actual == False,
    })

def expect_contains(name, haystack, needle):
    """Builds one membership record (string substring, list/tuple element, dict key); only a failing record carries the haystack."""
    haystack_type = type(haystack)
    if haystack_type == "string":
        if type(needle) != "string":
            fail("expect_contains: needle must be string when haystack is string, got " + type(needle))
        passed = needle in haystack
    elif haystack_type == "list" or haystack_type == "tuple":
        passed = needle in haystack
    elif haystack_type == "dict":
        passed = needle in haystack
    else:
        fail("expect_contains: haystack must be string, list, tuple, or dict, got " + haystack_type)
    record = {
        "kind": "contains",
        "name": name,
        "needle": needle,
        "passed": passed,
    }
    if not passed:
        record["haystack"] = haystack
    return json.encode(record)

def expect_match(name, value, want):
    """Builds one stringified-substring record."""
    if type(want) != "string":
        fail("expect_match: want must be string, got " + type(want))
    return json.encode({
        "kind": "match",
        "name": name,
        "passed": want in str(value),
        "value": value,
        "want": want,
    })

def _require_keys(record, keys, raw):
    """Fails analysis when a check record lacks one of the required keys."""
    for key in keys:
        if key not in record:
            fail("starlark_test: check record is missing key '" + key + "': " + raw)

def _harness_check_record(raw):
    """Normalizes one JSON check record into a manifest entry with string fields."""
    record = json.decode(raw)
    _require_keys(record, ("kind",), raw)
    kind = record["kind"]
    if kind == "equal":
        _require_keys(record, ("name", "expected", "actual"), raw)
        return {
            "actual": str(record["actual"]),
            "expected": str(record["expected"]),
            "kind": "equal",
            "name": str(record["name"]),
        }
    if kind == "true" or kind == "false":
        _require_keys(record, ("name", "actual", "passed"), raw)
        return {
            "actual": str(record["actual"]),
            "kind": kind,
            "name": str(record["name"]),
            "passed": str(record["passed"]),
        }
    if kind == "contains":
        _require_keys(record, ("name", "needle", "passed"), raw)
        entry = {
            "kind": "contains",
            "name": str(record["name"]),
            "needle": str(record["needle"]),
            "passed": str(record["passed"]),
        }
        if record["passed"] != True:
            _require_keys(record, ("haystack",), raw)
            entry["haystack"] = str(record["haystack"])
        return entry
    if kind == "match":
        _require_keys(record, ("name", "value", "want", "passed"), raw)
        return {
            "kind": "match",
            "name": str(record["name"]),
            "passed": str(record["passed"]),
            "value": str(record["value"]),
            "want": str(record["want"]),
        }
    fail("starlark_test: unknown check kind '" + kind + "': " + raw)

def _validate_common(mode, ctx):
    """Fails analysis when a test declares no evidence in any channel."""
    attr = ctx.attr
    if len(attr.checks) == 0 and len(attr.subjects) == 0 and len(attr.file_checks) == 0 and len(attr.file_blocks) == 0 and len(attr.file_line_endings) == 0:
        fail("starlark_test (" + mode + " mode): no evidence: " +
             "provide checks, subjects, file_checks, file_blocks, or file_line_endings")

_HARNESS_MANIFEST_VERSION = 2

_HARNESS_MANIFEST_ENV = "STARLARK_HARNESS_MANIFEST"

def _file_check_files(target, attr):
    """Returns the files of one target of a file attribute, failing analysis when it has none."""
    target_files = target.files.to_list()
    if len(target_files) == 0:
        fail("starlark_test: " + attr + " target has no files: " + str(target.label))
    return sorted(target_files, key = lambda f: f.short_path)

def _harness_file_entries(ctx):
    """Renders one manifest file entry per staged file behind file_checks and file_blocks."""
    entries = []
    staged = []
    for target in sorted(ctx.attr.file_checks.keys(), key = lambda t: str(t.label)):
        files = _file_check_files(target, "file_checks")
        want = ctx.attr.file_checks[target]
        required = [line for line in want.split("\n") if line != ""]
        if len(required) == 0:
            fail("starlark_test: file_checks value is empty for " + str(target.label))
        for f in files:
            entries.append({
                "key": rlocation_path(ctx, f),
                "label": display_label(target.label),
                "needles": required,
            })
            staged.append(f)
    for target in sorted(ctx.attr.file_blocks.keys(), key = lambda t: str(t.label)):
        files = _file_check_files(target, "file_blocks")
        blocks = json.decode(ctx.attr.file_blocks[target])
        if type(blocks) != "list" or len(blocks) == 0:
            fail("starlark_test: file_blocks value is empty for " + str(target.label))
        for block in blocks:
            if type(block) != "string":
                fail("starlark_test: file_blocks block is not a string for " + str(target.label))
            if block == "":
                fail("starlark_test: file_blocks block is empty for " + str(target.label))
        for f in files:
            entries.append({
                "key": rlocation_path(ctx, f),
                "label": display_label(target.label),
                "needles": blocks,
            })
            staged.append(f)
    for target in sorted(ctx.attr.file_line_endings.keys(), key = lambda t: str(t.label)):
        kind = ctx.attr.file_line_endings[target]
        if kind not in ("crlf", "lf"):
            fail("starlark_test: file_line_endings value must be crlf or lf for " + str(target.label))
        for f in _file_check_files(target, "file_line_endings"):
            entries.append({
                "key": rlocation_path(ctx, f),
                "label": display_label(target.label),
                "line_endings": kind,
                "needles": [],
            })
            staged.append(f)
    return (entries, staged)

def _write_harness(ctx, records, observations):
    """Writes the v2 manifest and runs it through the native harness binary."""
    (entries, staged) = _harness_file_entries(ctx)
    manifest = ctx.actions.declare_file(ctx.label.name + "_starlark_manifest.json")
    ctx.actions.write(
        manifest,
        json.encode({
            "checks": records,
            "files": entries,
            "name": display_label(ctx.label),
            "observations": observations,
            "version": _HARNESS_MANIFEST_VERSION,
        }) + "\n",
    )
    harness = ctx.executable._harness
    executable = ctx.actions.declare_file(exe_name(ctx.label.name, target_is_windows(ctx)))
    ctx.actions.symlink(output = executable, target_file = harness)
    transitive = []
    for target in ctx.attr.file_checks.keys() + ctx.attr.file_blocks.keys() + ctx.attr.file_line_endings.keys():
        transitive.append(target[DefaultInfo].default_runfiles.files)
    runfiles = ctx.runfiles(
        files = staged + [manifest],
        transitive_files = depset(transitive = transitive),
    )
    runfiles = runfiles.merge(ctx.attr._harness[0][DefaultInfo].default_runfiles)
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        RunEnvironmentInfo({_HARNESS_MANIFEST_ENV: rlocation_path(ctx, manifest)}),
        OutputGroupInfo(starlark_manifest = depset([manifest])),
    ]

def _check_records(ctx):
    """Normalizes every declared check record in declaration order."""
    return [_harness_check_record(raw) for raw in ctx.attr.checks]

def _load_test_impl(ctx):
    _validate_common("load", ctx)
    if len(ctx.attr.checks) == 0:
        fail("starlark_test (load mode): checks must be non-empty: " +
             "load tests assert values computed while test files load")
    if len(ctx.attr.subjects) != 0:
        fail("starlark_test (load mode): subjects must be empty: " +
             "load tests observe loading, not analysis")
    return _write_harness(ctx, _check_records(ctx), [])

def _unit_test_impl(ctx):
    _validate_common("unit", ctx)
    if len(ctx.attr.checks) == 0:
        fail("starlark_test (unit mode): checks must be non-empty: " +
             "unit tests assert pure function results")
    if len(ctx.attr.subjects) != 0:
        fail("starlark_test (unit mode): subjects must be empty: " +
             "unit tests take no analysis subjects")
    return _write_harness(ctx, _check_records(ctx), [])

def _observe_subjects(subjects):
    """Renders one observation block per subject target."""
    lines = []
    for target in sorted(subjects, key = lambda t: str(t.label)):
        lines.append("subject " + display_label(target.label))
        info = target[DefaultInfo]
        for f in sorted(info.files.to_list(), key = lambda f: f.basename):
            lines.append("file " + strip_exe(f.basename))
        if DxSubjectInfo in target:
            fields = target[DxSubjectInfo].fields
            for key in sorted(fields.keys()):
                lines.append("field " + key + "=" + fields[key])
        if DxAspectInfo in target:
            aspect_fields = target[DxAspectInfo].fields
            for key in sorted(aspect_fields.keys()):
                lines.append("aspect_field " + key + "=" + aspect_fields[key])
        if DxConfigInfo in target:
            config_fields = target[DxConfigInfo].fields
            for key in sorted(config_fields.keys()):
                lines.append("config_field " + key + "=" + config_fields[key])
    return lines

def _analysis_test_impl(ctx):
    _validate_common("analysis", ctx)
    if len(ctx.attr.subjects) == 0:
        fail("starlark_test (analysis mode): subjects must be non-empty: " +
             "analysis tests observe subject targets")
    if "" in ctx.attr.ignored_observations:
        fail("starlark_test (analysis mode): ignored_observations holds an empty prefix: " +
             "it would leave every observed line out of the comparison")
    observed = _observe_subjects(ctx.attr.subjects)
    records = _check_records(ctx)
    if ctx.attr.expected_observations != "":
        expected = ctx.attr.expected_observations
        if target_is_windows(ctx) and ctx.attr.windows_expected_observations != "":
            expected = ctx.attr.windows_expected_observations
        compared = [
            line
            for line in observed
            if not any([line.startswith(prefix) for prefix in ctx.attr.ignored_observations])
        ]
        records.append({
            "actual": "\n".join(compared),
            "expected": expected.strip(),
            "kind": "equal",
            "name": "observations",
        })
    return _write_harness(ctx, records, observed)

def _execution_test_impl(ctx):
    _validate_common("execution", ctx)
    if len(ctx.attr.file_checks) == 0 and len(ctx.attr.file_blocks) == 0 and len(ctx.attr.file_line_endings) == 0:
        fail("starlark_test (execution mode): file_checks, file_blocks, or file_line_endings must be non-empty: " +
             "execution tests assert on files read while the test runs")
    if len(ctx.attr.subjects) != 0:
        fail("starlark_test (execution mode): subjects must be empty: " +
             "execution tests read runfiles, not analysis subjects")
    return _write_harness(ctx, _check_records(ctx), [])

_common_attrs = {
    "_harness": attr.label(
        cfg = no_coverage_transition,
        default = Label("//tools/testing:starlark_harness"),
        executable = True,
    ),
    "_windows_os": windows_os_attr(),
    "checks": attr.string_list(
        doc = "JSON check records asserting expected against actual values.",
    ),
    "expected_observations": attr.string(
        doc = "Expected observation text compared with the observed subject data.",
        default = "",
    ),
    "windows_expected_observations": attr.string(
        doc = "Expected observation text used instead on Windows targets.",
        default = "",
    ),
    "ignored_observations": attr.string_list(
        doc = "Observed lines starting with any of these prefixes are left out of the comparison.",
    ),
    "file_blocks": attr.label_keyed_string_dict(
        doc = "Map from file targets to JSON lists of multi-line blocks each file must contain.",
        allow_files = True,
    ),
    "file_line_endings": attr.label_keyed_string_dict(
        doc = "Map from file targets to crlf or lf, the only line ending each file may use.",
        allow_files = True,
    ),
    "file_checks": attr.label_keyed_string_dict(
        doc = "Map from file targets to newline separated substrings each file must contain.",
        allow_files = True,
    ),
    "subjects": attr.label_list(
        doc = "Analysis subject targets whose fields and files are observed.",
        aspects = [dx_aspect_note],
    ),
}

_starlark_load_test = rule(
    implementation = _load_test_impl,
    test = True,
    attrs = _common_attrs,
)

_starlark_unit_test = rule(
    implementation = _unit_test_impl,
    test = True,
    attrs = _common_attrs,
)

_starlark_analysis_test = rule(
    implementation = _analysis_test_impl,
    test = True,
    attrs = _common_attrs,
)

_starlark_execution_test = rule(
    implementation = _execution_test_impl,
    test = True,
    attrs = _common_attrs,
)

_starlark_load_binary = rule(
    implementation = _load_test_impl,
    doc = "Executable that runs a Starlark load test.",
    executable = True,
    attrs = _common_attrs,
)

_starlark_unit_binary = rule(
    implementation = _unit_test_impl,
    doc = "Executable that runs a Starlark unit test.",
    executable = True,
    attrs = _common_attrs,
)

_starlark_analysis_binary = rule(
    implementation = _analysis_test_impl,
    doc = "Executable that runs a Starlark analysis test.",
    executable = True,
    attrs = _common_attrs,
)

_starlark_execution_binary = rule(
    implementation = _execution_test_impl,
    doc = "Executable that runs a Starlark execution test.",
    executable = True,
    attrs = _common_attrs,
)

_BINARIES = {
    "analysis": _starlark_analysis_binary,
    "execution": _starlark_execution_binary,
    "load": _starlark_load_binary,
    "unit": _starlark_unit_binary,
}

_MODES = {
    "analysis": _starlark_analysis_test,
    "execution": _starlark_execution_test,
    "load": _starlark_load_test,
    "unit": _starlark_unit_test,
}

def starlark_test(name, *, mode, checks = [], subjects = [], expected_observations = "", windows_expected_observations = "", ignored_observations = [], file_checks = {}, file_blocks = {}, file_line_endings = {}, **kwargs):
    """Instantiates one test target in the given mode."""
    if mode not in _MODES:
        fail("starlark_test: unknown mode '" + mode + "': want one of " +
             ", ".join(sorted(_MODES.keys())))
    kwargs.setdefault("size", "small")
    _MODES[mode](
        name = name,
        checks = checks,
        subjects = subjects,
        expected_observations = expected_observations,
        windows_expected_observations = windows_expected_observations,
        ignored_observations = ignored_observations,
        file_checks = file_checks,
        file_line_endings = file_line_endings,
        file_blocks = {label: json.encode(blocks) for label, blocks in file_blocks.items()},
        **kwargs
    )

def load_tests(*check_functions):
    """Makes a macro that declares one load-mode starlark_test over the checks the functions return."""

    def tests(name, **kwargs):
        starlark_test(
            name = name,
            mode = "load",
            checks = [check for function in check_functions for check in function()],
            **kwargs
        )

    return tests

def starlark_binary(name, *, mode, checks = [], subjects = [], expected_observations = "", windows_expected_observations = "", ignored_observations = [], file_checks = {}, file_blocks = {}, file_line_endings = {}, **kwargs):
    """Instantiates the harness of starlark_test as a non-test executable."""
    if mode not in _BINARIES:
        fail("starlark_binary: unknown mode '" + mode + "': want one of " +
             ", ".join(sorted(_BINARIES.keys())))
    kwargs.setdefault("testonly", True)
    _BINARIES[mode](
        name = name,
        checks = checks,
        subjects = subjects,
        expected_observations = expected_observations,
        windows_expected_observations = windows_expected_observations,
        ignored_observations = ignored_observations,
        file_checks = file_checks,
        file_line_endings = file_line_endings,
        file_blocks = {label: json.encode(blocks) for label, blocks in file_blocks.items()},
        **kwargs
    )

def target_test(check, **kwargs):
    """Makes an analysis test that runs check(env, target) against the target under test."""

    def impl(ctx):
        env = analysistest.begin(ctx)
        check(env, analysistest.target_under_test(env))
        return analysistest.end(env)

    return analysistest.make(impl, **kwargs)

def actions_test(check, **kwargs):
    """Makes an analysis test that runs check(env, actions) against the actions of the target under test."""

    def impl(ctx):
        env = analysistest.begin(ctx)
        check(env, analysistest.target_actions(env))
        return analysistest.end(env)

    return analysistest.make(impl, **kwargs)
