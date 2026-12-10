"""Analysis proofs for the declared ruff tool override."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:canonical.bzl", "strip_canonical")
load("//core:failure_test.bzl", "failure_test")
load("//core/private/testing:providers.bzl", "DxSubjectInfo")
load("//core/quality:quality_tool.bzl", "quality_tool_binary", "quality_tool_single_file")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "QualityToolsInfo", "single_target")
load("//core/quality:unavailable_tool.bzl", "DxUnavailableToolInfo")
load(
    "//core/quality/testdata:all_languages.bzl",
    "real_cc_format_aspect",
    "real_cc_lint_aspect",
    "real_dart_format_aspect",
    "real_elixir_format_aspect",
    "real_elixir_lint_aspect",
    "real_erlang_format_aspect",
    "real_erlang_lint_aspect",
    "real_erlang_typecheck_aspect",
    "real_julia_format_aspect",
    "real_julia_typecheck_aspect",
    "real_lua_typecheck_aspect",
    "real_perl_format_aspect",
    "real_perl_lint_aspect",
    "real_php_lint_aspect",
    "real_php_typecheck_aspect",
    "real_python_format_aspect",
    "real_python_lint_aspect",
    "real_ruby_typecheck_aspect",
    "real_zig_format_aspect",
    "real_zig_lint_aspect",
)
load("//core/quality/testdata:config_subject.bzl", "config_subject_rule")
load("//dart/private:dart_config.bzl", "DartConfigInfo")
load("//perl/private:defs.bzl", "PERL_COMPATIBLE_WITH")

visibility("private")

_TOOL_FLAG = "//config:tool_ruff"
_ALTERNATE_SHORT = "core/quality/testdata/alternate_ruff_bin"
_PYTHON_TOOL_FLAGS = ["//config:tool_pydoclint", "//config:tool_ruff", "//config:tool_ty"]
_PYTHON_TOOLS_OFF = {str(Label(flag)): str(Label("//config:off_tool")) for flag in _PYTHON_TOOL_FLAGS}
_PYTHON_OFF_SETTINGS = dict(_PYTHON_TOOLS_OFF, **{str(Label("//config:workspace")): str(Label("//config:default_workspace_policy"))})
TOOL_OVERRIDE_CONFIGS = ["ruff_alternate", "ruff_empty", "ruff_pair", "ruff_raw", "shared", "tool_overrides"]

_override_subject = config_subject_rule([], [DxSubjectInfo])

def _subject(name, target, config, target_compatible_with = None):
    """Declares a subject that builds target under config and returns its label."""
    _override_subject(
        name = name,
        config = config,
        tags = ["manual"],
        target = target,
        target_compatible_with = target_compatible_with,
        testonly = True,
    )
    return ":" + name

def _tool_override_subject_impl(ctx):
    """Exposes the resolved ruff binary path beside the real aspect results."""
    fields = {
        "label": strip_canonical(str(ctx.attr.target.label)),
        "ruff": quality_tool_single_file(ctx.attr._ruff, "ruff").short_path,
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

tool_override_subject = rule(
    implementation = _tool_override_subject_impl,
    attrs = {
        "_ruff": attr.label(default = _TOOL_FLAG),
        "target": attr.label(
            aspects = [real_python_lint_aspect, real_python_format_aspect],
            mandatory = True,
        ),
    },
)

def _qml_sources_impl(ctx):
    """Provides QML sources for the qmlformat flag proofs."""
    return [
        DefaultInfo(files = depset(ctx.files.srcs)),
        QualitySourcesInfo(direct_sources = {"qml": depset(ctx.files.srcs)}),
    ]

qml_sources = rule(
    implementation = _qml_sources_impl,
    attrs = {"srcs": attr.label_list(allow_files = [".qml"])},
)

def _qml_subject_impl(_ctx):
    """Applies the real format aspect to a QML target."""
    return [DefaultInfo(files = depset([]))]

qml_subject = rule(
    implementation = _qml_subject_impl,
    attrs = {
        "target": attr.label(
            aspects = [real_cc_format_aspect],
            mandatory = True,
        ),
    },
)

def _qml_lint_subject_impl(ctx):
    """Applies the real lint aspect to a QML target and exposes its lint results and skip notes."""
    groups = ctx.attr.target[OutputGroupInfo]
    results = getattr(groups, "dx_results", depset()).to_list()
    skips = getattr(groups, "dx_skips", depset()).to_list()
    unavailable = DxUnavailableToolInfo in quality_tool_binary(ctx.attr._qmllint, "qmllint")
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {
            "results": ",".join([f.short_path for f in results]),
            "skips": ",".join([f.short_path for f in skips]),
            "unavailable": str(unavailable),
        }),
    ]

qml_lint_subject = rule(
    implementation = _qml_lint_subject_impl,
    attrs = {
        "target": attr.label(
            aspects = [real_cc_lint_aspect],
            mandatory = True,
        ),
        "_qmllint": attr.label(default = "//config:tool_qmllint"),
    },
)

def _perl_subject_impl(ctx):
    """Exposes the resolved perltidy binary and the format results beside the real aspect."""
    tool = quality_tool_binary(ctx.attr._perltidy, "perltidy")[DefaultInfo].files_to_run.executable
    wrapper = ctx.attr.target[QualityToolsInfo].tools["perltidy"].executable
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    fields = {
        "perltidy": tool.short_path if tool else "",
        "results": ",".join([f.short_path for f in results]),
        "wrapper": wrapper.short_path if wrapper else "",
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

perl_subject = rule(
    implementation = _perl_subject_impl,
    attrs = {
        "_perltidy": attr.label(default = "//config:tool_perltidy"),
        "target": attr.label(
            aspects = [real_perl_format_aspect],
            mandatory = True,
        ),
    },
)

def _zig_subject_impl(ctx):
    """Exposes the resolved zig_fmt binary and the format results beside the real aspect."""
    tool = quality_tool_binary(ctx.attr._zig_fmt, "zig_fmt")[DefaultInfo].files_to_run.executable
    wrapper = ctx.attr.target[QualityToolsInfo].tools["zig_fmt"].executable
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    fields = {
        "results": ",".join([f.short_path for f in results]),
        "wrapper": wrapper.short_path if wrapper else "",
        "zig_fmt": tool.short_path if tool else "",
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

zig_subject = rule(
    implementation = _zig_subject_impl,
    attrs = {
        "_zig_fmt": attr.label(default = "//config:tool_zig_fmt"),
        "target": attr.label(
            aspects = [real_zig_format_aspect],
            mandatory = True,
        ),
    },
)

def _zig_lint_subject_impl(ctx):
    """Exposes the resolved zig_ast_check binary and the lint results beside the real aspect."""
    tool = quality_tool_binary(ctx.attr._zig_ast_check, "zig_ast_check")[DefaultInfo].files_to_run.executable
    wrapper = ctx.attr.target[QualityToolsInfo].tools["zig_ast_check"].executable
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    fields = {
        "results": ",".join([f.short_path for f in results]),
        "wrapper": wrapper.short_path if wrapper else "",
        "zig_ast_check": tool.short_path if tool else "",
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

zig_lint_subject = rule(
    implementation = _zig_lint_subject_impl,
    attrs = {
        "_zig_ast_check": attr.label(default = "//config:tool_zig_ast_check"),
        "target": attr.label(
            aspects = [real_zig_lint_aspect],
            mandatory = True,
        ),
    },
)

def _dart_subject_impl(ctx):
    """Exposes the resolved dart binary and the format results beside the real aspect."""
    tool = quality_tool_binary(ctx.attr._dart, "dart")[DefaultInfo].files_to_run.executable
    wrapper = ctx.attr.target[QualityToolsInfo].tools["dart"].executable
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    fields = {
        "results": ",".join([f.short_path for f in results]),
        "wrapper": wrapper.short_path if wrapper else "",
        "dart": tool.short_path if tool else "",
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

dart_subject = rule(
    implementation = _dart_subject_impl,
    attrs = {
        "_dart": attr.label(default = "//config:tool_dart"),
        "target": attr.label(
            aspects = [real_dart_format_aspect],
            mandatory = True,
        ),
    },
)

def _julia_subject_impl(ctx):
    """Exposes the resolved julia_format binary and the format results beside the real aspect."""
    tool = quality_tool_binary(ctx.attr._julia_format, "julia_format")[DefaultInfo].files_to_run.executable
    wrapper = ctx.attr.target[QualityToolsInfo].tools["julia_format"].executable
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    fields = {
        "results": ",".join([f.short_path for f in results]),
        "wrapper": wrapper.short_path if wrapper else "",
        "julia_format": tool.short_path if tool else "",
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

julia_subject = rule(
    implementation = _julia_subject_impl,
    attrs = {
        "_julia_format": attr.label(default = "//config:tool_julia_format"),
        "target": attr.label(
            aspects = [real_julia_format_aspect],
            mandatory = True,
        ),
    },
)

def _erlang_subject_impl(ctx):
    """Exposes the resolved erlfmt binary and the format results beside the real aspect."""
    tool = quality_tool_binary(ctx.attr._erlfmt, "erlfmt")[DefaultInfo].files_to_run.executable
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    fields = {
        "erlfmt": tool.short_path if tool else "",
        "results": ",".join([f.short_path for f in results]),
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

erlang_subject = rule(
    implementation = _erlang_subject_impl,
    attrs = {
        "_erlfmt": attr.label(default = "//config:tool_erlfmt"),
        "target": attr.label(
            aspects = [real_erlang_format_aspect],
            mandatory = True,
        ),
    },
)

def _erlang_typecheck_subject_impl(ctx):
    """Exposes the dialyzer request files beside the real aspect."""
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = {"results": ",".join([f.short_path for f in results])})]

erlang_typecheck_subject = rule(
    implementation = _erlang_typecheck_subject_impl,
    attrs = {
        "_dialyzer": attr.label(default = "//config:tool_dialyzer"),
        "target": attr.label(
            aspects = [real_erlang_typecheck_aspect],
            mandatory = True,
        ),
    },
)

def _julia_typecheck_subject_impl(ctx):
    """Exposes the jet request files beside the real aspect."""
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = {"results": ",".join([f.short_path for f in results])})]

julia_typecheck_subject = rule(
    implementation = _julia_typecheck_subject_impl,
    attrs = {
        "_jet": attr.label(default = "//config:tool_jet"),
        "target": attr.label(
            aspects = [real_julia_typecheck_aspect],
            mandatory = True,
        ),
    },
)

def _lua_typecheck_subject_impl(ctx):
    """Exposes the luals request files beside the real aspect."""
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = {"results": ",".join([f.short_path for f in results])})]

lua_typecheck_subject = rule(
    implementation = _lua_typecheck_subject_impl,
    attrs = {
        "_luals": attr.label(default = "//config:tool_luals"),
        "target": attr.label(
            aspects = [real_lua_typecheck_aspect],
            mandatory = True,
        ),
    },
)

def _ruby_typecheck_subject_impl(ctx):
    """Exposes the sorbet request files beside the real aspect."""
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = {"results": ",".join([f.short_path for f in results])})]

ruby_typecheck_subject = rule(
    implementation = _ruby_typecheck_subject_impl,
    attrs = {
        "_sorbet": attr.label(default = "//config:tool_sorbet"),
        "target": attr.label(
            aspects = [real_ruby_typecheck_aspect],
            mandatory = True,
        ),
    },
)

def _php_typecheck_subject_impl(ctx):
    """Exposes the phpstan request files beside the real aspect."""
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = {"results": ",".join([f.short_path for f in results])})]

php_typecheck_subject = rule(
    implementation = _php_typecheck_subject_impl,
    attrs = {
        "_phpstan": attr.label(default = "//config:tool_phpstan"),
        "target": attr.label(
            aspects = [real_php_typecheck_aspect],
            mandatory = True,
        ),
    },
)

def _php_lint_subject_impl(ctx):
    """Exposes the phpcs lint results beside the real aspect."""
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = {"results": ",".join([f.short_path for f in results])})]

php_lint_subject = rule(
    implementation = _php_lint_subject_impl,
    attrs = {
        "_phpcs": attr.label(default = "//config:tool_phpcs"),
        "target": attr.label(
            aspects = [real_php_lint_aspect],
            mandatory = True,
        ),
    },
)

def _erlang_lint_subject_impl(ctx):
    """Exposes the resolved elvis binary and the lint results beside the real aspect."""
    tool = quality_tool_binary(ctx.attr._elvis, "elvis")[DefaultInfo].files_to_run.executable
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    fields = {
        "elvis": tool.short_path if tool else "",
        "results": ",".join([f.short_path for f in results]),
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

erlang_lint_subject = rule(
    implementation = _erlang_lint_subject_impl,
    attrs = {
        "_elvis": attr.label(default = "//config:tool_elvis"),
        "target": attr.label(
            aspects = [real_erlang_lint_aspect],
            mandatory = True,
        ),
    },
)

def _elixir_subject_impl(ctx):
    """Exposes the resolved mix format launcher and the format results beside the real aspect."""
    tool = quality_tool_binary(ctx.attr._mix_format, "mix_format")[DefaultInfo].files_to_run.executable
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    fields = {
        "mix_format": tool.short_path if tool else "",
        "results": ",".join([f.short_path for f in results]),
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

elixir_subject = rule(
    implementation = _elixir_subject_impl,
    attrs = {
        "_mix_format": attr.label(default = "//config:tool_mix_format"),
        "target": attr.label(
            aspects = [real_elixir_format_aspect],
            mandatory = True,
        ),
    },
)

def _stem(path):
    """Returns the executable file name without a Windows .exe or .bat suffix."""
    name = path.split("/")[-1]
    for suffix in (".exe", ".bat"):
        if name.endswith(suffix):
            return name[:-len(suffix)]
    return name

def _subject_under_test(env):
    """Unwraps the possibly transitioned target under test."""
    return single_target(env.ctx.attr.target_under_test)

def _default_impl(ctx):
    """Asserts the managed ruff stays selected without the override flag."""
    env = analysistest.begin(ctx)
    ruff = _subject_under_test(env)[DxSubjectInfo].fields["ruff"]
    asserts.true(env, "alternate_ruff" not in ruff, "default ruff must stay managed, got " + ruff)
    asserts.true(env, ruff.split("/")[-1] in ["ruff", "ruff.exe"], "default ruff must be the managed binary, got " + ruff)
    return analysistest.end(env)

_tool_override_default_test = analysistest.make(_default_impl)

def _selected_impl(ctx):
    """Asserts the flag selects the declared alternate ruff binary."""
    env = analysistest.begin(ctx)
    ruff = _subject_under_test(env)[DxSubjectInfo].fields["ruff"]
    asserts.true(env, ruff == _ALTERNATE_SHORT, "want the declared alternate ruff, got " + ruff)
    return analysistest.end(env)

_tool_override_selected_test = analysistest.make(_selected_impl)

def _perl_lint_subject_impl(ctx):
    """Exposes the resolved perlcritic binary and the lint results beside the real aspect."""
    tool = quality_tool_binary(ctx.attr._perlcritic, "perlcritic")[DefaultInfo].files_to_run.executable
    wrapper = ctx.attr.target[QualityToolsInfo].tools["perlcritic"].executable
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    fields = {
        "perlcritic": tool.short_path if tool else "",
        "results": ",".join([f.short_path for f in results]),
        "wrapper": wrapper.short_path if wrapper else "",
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

perl_lint_subject = rule(
    implementation = _perl_lint_subject_impl,
    attrs = {
        "_perlcritic": attr.label(default = "//config:tool_perlcritic"),
        "target": attr.label(
            aspects = [real_perl_lint_aspect],
            mandatory = True,
        ),
    },
)

def _perlcritic_default_impl(ctx):
    """Asserts the flag defaults to the shipped perlcritic."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, _stem(fields["perlcritic"]) == "perlcritic", "want the shipped perlcritic, got " + fields["perlcritic"])
    asserts.true(env, _stem(fields["wrapper"]) == "perlcritic", "want perlcritic, got " + fields["wrapper"])
    asserts.true(env, fields["results"] != "", "want a lint stage result for the D target")
    return analysistest.end(env)

_perlcritic_default_test = analysistest.make(_perlcritic_default_impl)

def _perlcritic_wired_impl(ctx):
    """Asserts the flag wires perlcritic and a lint stage result."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, _stem(fields["perlcritic"]) == "perlcritic", "want perlcritic, got " + fields["perlcritic"])
    asserts.true(env, fields["results"] != "", "want a lint stage result for the D target")
    return analysistest.end(env)

_perlcritic_set_test = analysistest.make(_perlcritic_wired_impl)

def perlcritic_flag_tests(name, subject):
    """Instantiates the perlcritic flag proofs; Perl targets build only on rules_perl platforms."""
    _perlcritic_default_test(
        name = name + "_default_test",
        size = "small",
        target_compatible_with = PERL_COMPATIBLE_WITH,
        target_under_test = _subject(name + "_default_test_subject", subject, "shared", PERL_COMPATIBLE_WITH),
    )
    _perlcritic_set_test(
        name = name + "_set_test",
        size = "small",
        target_compatible_with = PERL_COMPATIBLE_WITH,
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides", PERL_COMPATIBLE_WITH),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _perltidy_default_impl(ctx):
    """Asserts an unset flag falls back to the wrapper's perltidy."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.equals(env, "", fields["perltidy"])
    asserts.true(env, _stem(fields["wrapper"]).endswith("bin_perltidy"), "want perltidy, got " + fields["wrapper"])
    asserts.true(env, fields["results"] != "", "want a format stage result for the Perl target")
    return analysistest.end(env)

_perltidy_default_test = analysistest.make(_perltidy_default_impl)

def _perltidy_wired_impl(ctx):
    """Asserts the flag wires perltidy and a format stage result."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, _stem(fields["perltidy"]).endswith("perltidy"), "want perltidy, got " + fields["perltidy"])
    asserts.true(env, fields["results"] != "", "want a format stage result for the Perl target")
    return analysistest.end(env)

_perltidy_set_test = analysistest.make(_perltidy_wired_impl)

def perltidy_flag_tests(name, subject):
    """Instantiates the perltidy flag proofs; Perl targets build only on rules_perl platforms."""
    _perltidy_default_test(
        name = name + "_default_test",
        size = "small",
        target_compatible_with = PERL_COMPATIBLE_WITH,
        target_under_test = _subject(name + "_default_test_subject", subject, "shared", PERL_COMPATIBLE_WITH),
    )
    _perltidy_set_test(
        name = name + "_set_test",
        size = "small",
        target_compatible_with = PERL_COMPATIBLE_WITH,
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides", PERL_COMPATIBLE_WITH),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _zig_default_impl(ctx):
    """Asserts an unset flag falls back to the wrapper's compiler."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.equals(env, "", fields["zig_fmt"])
    asserts.true(env, fields["wrapper"].endswith("/zig") or fields["wrapper"].endswith("/zig.exe"), "want the zig compiler, got " + fields["wrapper"])
    asserts.true(env, fields["results"] != "", "want a format stage result for the zig target")
    return analysistest.end(env)

_zig_fmt_default_test = analysistest.make(_zig_default_impl)

def _zig_wired_impl(ctx):
    """Asserts the flag wires the Zig compiler and a format stage result."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, fields["zig_fmt"].endswith("/zig") or fields["zig_fmt"].endswith("/zig.exe"), "want the zig compiler, got " + fields["zig_fmt"])
    asserts.true(env, fields["results"] != "", "want a format stage result for the zig target")
    return analysistest.end(env)

_zig_fmt_set_test = analysistest.make(_zig_wired_impl)

def zig_fmt_flag_tests(name, subject):
    """Instantiates the zig_fmt flag proofs."""
    _zig_fmt_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _zig_fmt_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _zig_ast_check_default_impl(ctx):
    """Asserts an unset flag falls back to the wrapper's compiler."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.equals(env, "", fields["zig_ast_check"])
    asserts.true(env, fields["wrapper"].endswith("/zig") or fields["wrapper"].endswith("/zig.exe"), "want the zig compiler, got " + fields["wrapper"])
    asserts.true(env, fields["results"] != "", "want a lint stage result for the zig target")
    return analysistest.end(env)

_zig_ast_check_default_test = analysistest.make(_zig_ast_check_default_impl)

def _zig_ast_check_wired_impl(ctx):
    """Asserts the flag wires the Zig compiler and a lint stage result."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, fields["zig_ast_check"].endswith("/zig") or fields["zig_ast_check"].endswith("/zig.exe"), "want the zig compiler, got " + fields["zig_ast_check"])
    asserts.true(env, fields["results"] != "", "want a lint stage result for the zig target")
    return analysistest.end(env)

_zig_ast_check_set_test = analysistest.make(_zig_ast_check_wired_impl)

def zig_ast_check_flag_tests(name, subject):
    """Instantiates the zig_ast_check flag proofs."""
    _zig_ast_check_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _zig_ast_check_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _dart_default_impl(ctx):
    """Asserts an unset flag falls back to the dart binary the wrapper carries."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.equals(env, "", fields["dart"])
    asserts.equals(env, "dart", _stem(fields["wrapper"]))
    asserts.true(env, fields["results"] != "", "want a format stage result for the dart target")
    return analysistest.end(env)

_dart_format_default_test = analysistest.make(_dart_default_impl)

def _dart_wired_impl(ctx):
    """Asserts the flag wires the dart binary and a format stage result."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.equals(env, "dart", _stem(fields["dart"]))
    asserts.true(env, fields["results"] != "", "want a format stage result for the dart target")
    return analysistest.end(env)

_dart_format_set_test = analysistest.make(_dart_wired_impl)

def dart_format_flag_tests(name, subject):
    """Instantiates the dart flag proofs."""
    _dart_format_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _dart_format_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _julia_default_impl(ctx):
    """Asserts an unset flag falls back to the wrapper's formatter."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.equals(env, "", fields["julia_format"])
    asserts.true(env, fields["wrapper"].split("/")[-1].startswith("julia_format"), "want the julia formatter, got " + fields["wrapper"])
    asserts.true(env, fields["results"] != "", "want a format stage result for the julia target")
    return analysistest.end(env)

_julia_format_default_test = analysistest.make(_julia_default_impl)

def _julia_wired_impl(ctx):
    """Asserts the flag wires the Julia formatter and a format stage result."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, fields["julia_format"].split("/")[-1].startswith("julia_format"), "want the julia formatter, got " + fields["julia_format"])
    asserts.true(env, fields["results"] != "", "want a format stage result for the julia target")
    return analysistest.end(env)

_julia_format_set_test = analysistest.make(_julia_wired_impl)

def julia_format_flag_tests(name, subject):
    """Instantiates the julia_format flag proofs."""
    _julia_format_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _julia_format_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _erlfmt_wired_impl(ctx):
    """Asserts the flag wires the erlfmt escript and a format stage result."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, _stem(fields["erlfmt"]) == "erlfmt", "want the erlfmt escript, got " + fields["erlfmt"])
    asserts.true(env, fields["results"] != "", "want a format stage result for the erlang target")
    return analysistest.end(env)

_erlfmt_default_test = analysistest.make(_erlfmt_wired_impl)

_erlfmt_set_test = analysistest.make(_erlfmt_wired_impl)

def erlfmt_flag_tests(name, subject):
    """Instantiates the erlfmt flag proofs."""
    _erlfmt_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _erlfmt_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _elixir_lint_subject_impl(ctx):
    """Exposes the resolved credo launcher and the lint results beside the real aspect."""
    tool = quality_tool_binary(ctx.attr._credo, "credo")[DefaultInfo].files_to_run.executable
    results = getattr(ctx.attr.target[OutputGroupInfo], "dx_results", depset()).to_list()
    fields = {
        "credo": tool.short_path if tool else "",
        "results": ",".join([f.short_path for f in results]),
    }
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = fields)]

elixir_lint_subject = rule(
    implementation = _elixir_lint_subject_impl,
    attrs = {
        "_credo": attr.label(default = "//config:tool_credo"),
        "target": attr.label(
            aspects = [real_elixir_lint_aspect],
            mandatory = True,
        ),
    },
)

def _credo_wired_impl(ctx):
    """Asserts the flag wires the credo launcher and a lint stage result."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, _stem(fields["credo"]) == "credo", "want the credo launcher, got " + fields["credo"])
    asserts.true(env, fields["results"] != "", "want a lint stage result for the elixir target")
    return analysistest.end(env)

_credo_default_test = analysistest.make(_credo_wired_impl)

_credo_set_test = analysistest.make(_credo_wired_impl)

def credo_flag_tests(name, subject):
    """Instantiates the credo flag proofs."""
    _credo_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _credo_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _elvis_wired_impl(ctx):
    """Asserts the flag wires the elvis escript and a lint stage result."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, _stem(fields["elvis"]) == "elvis", "want the elvis escript, got " + fields["elvis"])
    asserts.true(env, fields["results"] != "", "want a lint stage result for the erlang target")
    return analysistest.end(env)

_elvis_default_test = analysistest.make(_elvis_wired_impl)

_elvis_set_test = analysistest.make(_elvis_wired_impl)

def elvis_flag_tests(name, subject):
    """Instantiates the elvis flag proofs."""
    _elvis_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _elvis_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _mix_format_wired_impl(ctx):
    """Asserts the flag wires the mix format launcher and a format stage result."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, _stem(fields["mix_format"]) == "mix_format", "want the mix format launcher, got " + fields["mix_format"])
    asserts.true(env, fields["results"] != "", "want a format stage result for the elixir target")
    return analysistest.end(env)

_mix_format_default_test = analysistest.make(_mix_format_wired_impl)

_mix_format_set_test = analysistest.make(_mix_format_wired_impl)

def mix_format_flag_tests(name, subject):
    """Instantiates the mix format flag proofs."""
    _mix_format_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _mix_format_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _qmllint_default_impl(ctx):
    """Asserts the defaulted qmllint flag yields a lint stage result, or a skip note where Qt has no cell."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    if fields["unavailable"] == "True":
        asserts.equals(env, "", fields["results"], "want no lint stage result where qmllint is unavailable")
        asserts.true(env, fields["skips"] != "", "want a skip note where qmllint is unavailable")
    else:
        asserts.true(env, fields["results"] != "", "want a lint stage result for the qml target")
    return analysistest.end(env)

_qmllint_default_test = analysistest.make(_qmllint_default_impl)

def qmllint_flag_tests(name, subject):
    """Instantiates the qmllint default proof; the flag defaults to the shipped qmllint, so there is no unset failure."""
    _qmllint_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    return [
        ":" + name + "_default_test",
    ]

def qmlformat_flag_tests(name, subject):
    """Instantiates the missing qmlformat flag proof."""
    failure_test(
        name = name + "_unset_test",
        size = "small",
        target = _subject(name + "_unset_test_subject", subject, "shared"),
        expected_failure_substring = "set --@rules_dx//config:tool_qmlformat=@rules_dx//config:tool_qmlformat_fallback",
    )
    return [
        ":" + name + "_unset_test",
    ]

_ToolFlagProbeInfo = provider("The ruff binary basename the tool flag gave a probe, here and in its exec dep.", fields = ["seen", "exec_seen"])

def _ruff_basename(ctx):
    """Returns the basename of the ruff binary the tool flag names in this configuration."""
    return quality_tool_single_file(ctx.attr._ruff, "ruff").basename

def _tool_flag_probe_impl(ctx):
    """Reports the ruff binary this configuration sees and the one its exec dep saw."""
    exec_seen = ctx.attr.exec_probe[_ToolFlagProbeInfo].seen if ctx.attr.exec_probe else None
    return [_ToolFlagProbeInfo(seen = _ruff_basename(ctx), exec_seen = exec_seen)]

_tool_flag_probe = rule(
    implementation = _tool_flag_probe_impl,
    attrs = {
        "exec_probe": attr.label(cfg = "exec", providers = [_ToolFlagProbeInfo]),
        "_ruff": attr.label(default = _TOOL_FLAG),
    },
)

def _exec_scope_impl(ctx):
    """Asserts the ruff override reaches the target configuration and stops at the exec transition."""
    env = analysistest.begin(ctx)
    probe = analysistest.target_under_test(env)[_ToolFlagProbeInfo]
    asserts.equals(env, "alternate_ruff_bin", probe.seen)
    asserts.true(env, probe.exec_seen in ["ruff", "ruff.exe"], "exec ruff must be the managed binary, got " + str(probe.exec_seen))
    return analysistest.end(env)

_exec_scope_test = analysistest.make(
    _exec_scope_impl,
    config_settings = {str(Label(_TOOL_FLAG)): str(Label("//core/quality/testdata:alternate_ruff_tool"))},
)

def tool_override_tests(name, subject):
    """Instantiates the ruff override selection and rejection proofs."""
    _tool_override_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "default"),
    )
    _tool_override_selected_test(
        name = name + "_selected_test",
        size = "small",
        target_under_test = _subject(name + "_selected_test_subject", subject, "ruff_alternate"),
    )
    failure_test(
        name = name + "_rejects_pair_test",
        size = "small",
        target = _subject(name + "_rejects_pair_test_subject", subject, "ruff_pair"),
        expected_failure_substring = "two_ruffs' must produce a single file",
    )
    failure_test(
        name = name + "_rejects_empty_test",
        size = "small",
        target = _subject(name + "_rejects_empty_test_subject", subject, "ruff_empty"),
        expected_failure_substring = "no_ruff' must produce a single file",
    )
    failure_test(
        name = name + "_rejects_raw_test",
        size = "small",
        target = _subject(name + "_rejects_raw_test_subject", subject, "ruff_raw"),
        expected_failure_substring = "--@rules_dx//config:tool_ruff names @@//core/quality/testdata:alternate_ruff, which is not a dx_quality_tool; wrap it: dx_quality_tool(name = ..., binary = \"@@//core/quality/testdata:alternate_ruff\") from @rules_dx//core:defs.bzl",
    )
    _tool_flag_probe(
        name = name + "_exec_scope_exec_probe",
        tags = ["manual"],
        testonly = True,
    )
    _tool_flag_probe(
        name = name + "_exec_scope_probe",
        exec_probe = ":" + name + "_exec_scope_exec_probe",
        tags = ["manual"],
        testonly = True,
    )
    _exec_scope_test(
        name = name + "_exec_scope_test",
        size = "small",
        target_under_test = ":" + name + "_exec_scope_probe",
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_selected_test",
        ":" + name + "_exec_scope_test",
        ":" + name + "_rejects_pair_test",
        ":" + name + "_rejects_empty_test",
        ":" + name + "_rejects_raw_test",
    ]

def _off_flag_impl(ctx):
    """Asserts a tool flag set off resolves to the one-file unavailable stub."""
    env = analysistest.begin(ctx)
    tool = quality_tool_binary(analysistest.target_under_test(env), "ruff")
    asserts.true(env, DxUnavailableToolInfo in tool, "want DxUnavailableToolInfo")
    asserts.equals(env, 1, len(tool[DefaultInfo].files.to_list()))
    asserts.true(env, tool[DefaultInfo].files_to_run.executable != None, "want an executable")
    return analysistest.end(env)

_off_flag_test = analysistest.make(_off_flag_impl, config_settings = _PYTHON_TOOLS_OFF)

def _python_off_impl(ctx):
    """Asserts the python aspects analyze with every python tool flag set off."""
    env = analysistest.begin(ctx)
    ruff = _subject_under_test(env)[DxSubjectInfo].fields["ruff"]
    asserts.true(env, ruff.split("/")[-1] in ["off_tool_stub", "off_tool_stub.exe"], "want the off tool, got " + ruff)
    return analysistest.end(env)

_python_off_test = analysistest.make(_python_off_impl, config_settings = _PYTHON_OFF_SETTINGS)

def python_off_tests(name, subject):
    """Instantiates the proofs that the python tool flags accept the off tool."""
    _python_off_test(
        name = name + "_aspects_test",
        size = "small",
        target_under_test = subject,
    )
    tests = [":" + name + "_aspects_test"]
    for flag in _PYTHON_TOOL_FLAGS:
        test_name = name + "_" + flag.split(":")[-1] + "_test"
        _off_flag_test(
            name = test_name,
            size = "small",
            target_under_test = flag,
        )
        tests.append(":" + test_name)
    return tests

def _dialyzer_wired_impl(ctx):
    """Asserts the flag wires a typecheck stage result for the erlang target."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, fields["results"] != "", "want a typecheck stage result for the erlang target")
    return analysistest.end(env)

_dialyzer_default_test = analysistest.make(_dialyzer_wired_impl)

_dialyzer_set_test = analysistest.make(_dialyzer_wired_impl)

def dialyzer_flag_tests(name, subject):
    """Instantiates the dialyzer flag proofs."""
    _dialyzer_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _dialyzer_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

_dialyzer_elixir_default_test = analysistest.make(_dialyzer_wired_impl)

_dialyzer_elixir_set_test = analysistest.make(_dialyzer_wired_impl)

def dialyzer_elixir_flag_tests(name, subject):
    """Instantiates the dialyzer flag proofs for an elixir_app."""
    _dialyzer_elixir_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _dialyzer_elixir_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _phpcs_wired_impl(ctx):
    """Asserts the flag wires a lint stage result for the php target."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, fields["results"] != "", "want a lint stage result for the php target")
    return analysistest.end(env)

_phpcs_default_test = analysistest.make(_phpcs_wired_impl)

_phpcs_set_test = analysistest.make(_phpcs_wired_impl)

def phpcs_flag_tests(name, subject):
    """Instantiates the phpcs flag proofs."""
    _phpcs_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _phpcs_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _phpstan_wired_impl(ctx):
    """Asserts the flag wires a typecheck stage result for the php target."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, fields["results"] != "", "want a typecheck stage result for the php target")
    return analysistest.end(env)

_phpstan_default_test = analysistest.make(_phpstan_wired_impl)

_phpstan_set_test = analysistest.make(_phpstan_wired_impl)

def phpstan_flag_tests(name, subject):
    """Instantiates the phpstan flag proofs."""
    _phpstan_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _phpstan_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _luals_wired_impl(ctx):
    """Asserts the flag wires a typecheck stage result for the lua target."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, fields["results"] != "", "want a typecheck stage result for the lua target")
    return analysistest.end(env)

_luals_default_test = analysistest.make(_luals_wired_impl)

_luals_set_test = analysistest.make(_luals_wired_impl)

def luals_flag_tests(name, subject):
    """Instantiates the luals flag proofs."""
    _luals_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _luals_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _jet_wired_impl(ctx):
    """Asserts the flag wires a typecheck stage result for the julia target."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, fields["results"] != "", "want a typecheck stage result for the julia target")
    return analysistest.end(env)

_jet_default_test = analysistest.make(_jet_wired_impl)

_jet_set_test = analysistest.make(_jet_wired_impl)

def jet_flag_tests(name, subject):
    """Instantiates the jet flag proofs."""
    _jet_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _jet_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _sorbet_wired_impl(ctx):
    """Asserts the flag wires a typecheck stage result for the ruby target."""
    env = analysistest.begin(ctx)
    fields = _subject_under_test(env)[DxSubjectInfo].fields
    asserts.true(env, fields["results"] != "", "want a typecheck stage result for the ruby target")
    return analysistest.end(env)

_sorbet_default_test = analysistest.make(_sorbet_wired_impl)

_sorbet_set_test = analysistest.make(_sorbet_wired_impl)

def sorbet_flag_tests(name, subject):
    """Instantiates the sorbet flag proofs."""
    _sorbet_default_test(
        name = name + "_default_test",
        size = "small",
        target_under_test = _subject(name + "_default_test_subject", subject, "shared"),
    )
    _sorbet_set_test(
        name = name + "_set_test",
        size = "small",
        target_under_test = _subject(name + "_set_test_subject", subject, "tool_overrides"),
    )
    return [
        ":" + name + "_default_test",
        ":" + name + "_set_test",
    ]

def _dart_config_deps_impl(ctx):
    """Asserts a dart_config carries the lints package and its recommended.yaml."""
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[DartConfigInfo]
    names = [pkg.package_name for pkg in info.packages.to_list()]
    asserts.true(env, "lints" in names, "want lints in the config packages, got %s" % names)
    paths = [f.path for f in info.resources.to_list()]
    asserts.true(env, [p for p in paths if p.endswith("lints/lib/recommended.yaml")], "want recommended.yaml in the config resources, got %s" % paths)
    return analysistest.end(env)

dart_config_deps_test = analysistest.make(_dart_config_deps_impl)

def tool_override_suite(name):
    """Instantiates every tool override proof and a test_suite named name over them."""
    tests = []
    for macro, test_name, subject in [
        (tool_override_tests, "tool_override", ":tool_override_default_subject"),
        (python_off_tests, "python_off", ":tool_override_default_subject"),
        (qmlformat_flag_tests, "qmlformat_flag", ":qml_subject"),
        (erlfmt_flag_tests, "erlfmt_flag", ":erlang_subject"),
        (elvis_flag_tests, "elvis_flag", ":erlang_lint_subject"),
        (dialyzer_flag_tests, "dialyzer_flag", ":erlang_typecheck_subject"),
        (dialyzer_elixir_flag_tests, "dialyzer_elixir_flag", ":elixir_typecheck_subject"),
        (phpcs_flag_tests, "phpcs_flag", ":php_lint_subject"),
        (luals_flag_tests, "luals_flag", ":lua_typecheck_subject"),
        (sorbet_flag_tests, "sorbet_flag", ":ruby_typecheck_subject"),
        (phpstan_flag_tests, "phpstan_flag", ":php_typecheck_subject"),
        (mix_format_flag_tests, "mix_format_flag", ":elixir_subject"),
        (credo_flag_tests, "credo_flag", ":elixir_lint_subject"),
        (perltidy_flag_tests, "perltidy_flag", ":perl_subject"),
        (perlcritic_flag_tests, "perlcritic_flag", ":perl_lint_subject"),
        (zig_fmt_flag_tests, "zig_fmt_flag", ":zig_subject"),
        (zig_ast_check_flag_tests, "zig_ast_check_flag", ":zig_lint_subject"),
        (dart_format_flag_tests, "dart_format_flag", ":dart_subject"),
        (julia_format_flag_tests, "julia_format_flag", ":julia_subject"),
        (jet_flag_tests, "jet_flag", ":julia_typecheck_subject"),
        (qmllint_flag_tests, "qmllint_flag", ":qml_lint_subject"),
    ]:
        tests += macro(name = test_name, subject = subject)
    dart_config_deps_test(
        name = "dart_config_deps",
        size = "small",
        target_under_test = "//core/quality/tests/testdata:dart_lints_config",
    )
    tests.append(":dart_config_deps")
    native.test_suite(name = name, tests = tests)
