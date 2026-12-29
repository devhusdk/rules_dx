"""Ruby toolchain pin, host, line-ending and contract tests."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@dx_pins_data//:pins_data.bzl", "DATA")
load("@rules_ruby//ruby:defs.bzl", "rb_bundle_install", "rb_gem_install")
load("@rules_ruby//ruby/private:download.bzl", "install_via_rubyinstaller", "is_reproducible")
load("@rules_ruby//ruby/private:providers.bzl", "BundlerInfo")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core:platform_analysistest.bzl", "platform_actions_test", "platform_analysistest")
load("//core:platform_key.bzl", "on_windows")
load("//core/testing:defs.bzl", "expect_equal", "load_tests", "starlark_test", "target_test")
load("//ruby:defs.bzl", "ruby_binary", "ruby_test")
load("//tools/testing:analysis_actions.bzl", "single_action")

visibility("private")

_TOOLCHAIN_TYPE = "@rules_ruby//ruby:toolchain_type"

ProbeInfo = provider(doc = "Toolchain env fields.", fields = ["env", "bundle_build_env"])

def _probe_impl(ctx):
    tc = ctx.toolchains[_TOOLCHAIN_TYPE]
    return [ProbeInfo(
        env = getattr(tc, "env", {}),
        bundle_build_env = getattr(tc, "bundle_build_env", None),
    )]

_probe = rule(
    implementation = _probe_impl,
    toolchains = [_TOOLCHAIN_TYPE],
)

def _absolute(value):
    return value.startswith("/") or (len(value) > 1 and value[1] == ":") or "=/" in value

def _impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[ProbeInfo]
    asserts.true(env, info.bundle_build_env != None, "rules_ruby toolchain has no bundle_build_env")
    bundle_env = info.bundle_build_env or {}
    for src in [info.env, bundle_env]:
        for k, v in src.items():
            asserts.false(env, _absolute(v), "absolute path in " + k + ": " + v)
    for k in info.env:
        asserts.false(env, k.startswith("BUNDLE_BUILD__"), "env carries " + k)
    if not ctx.attr.windows:
        asserts.true(env, bundle_env != {}, "bundle_build_env is empty off Windows")
        for k, v in bundle_env.items():
            want = {"BUNDLE_BUILD__PSYCH": "--with-libyaml-dir=dist", "BUNDLE_BUILD__OPENSSL": "--with-openssl-dir=dist"}.get(k)
            asserts.equals(env, want, v)
    return analysistest.end(env)

_test = analysistest.make(_impl, attrs = {"windows": attr.bool()})

def ruby_toolchain_contract_tests(name, size):
    """Asserts the Ruby toolchain stays reproducible and keeps its bundle build options."""
    _probe(name = name + "_probe", tags = ["manual"])
    _test(
        name = name,
        target_under_test = ":" + name + "_probe",
        windows = on_windows(True, False),
        size = size,
    )

def _ri_docs_impl(ctx):
    env = analysistest.begin(ctx)
    ri = analysistest.target_under_test(env)[DefaultInfo].default_runfiles.files.to_list()
    asserts.true(env, any([f.short_path.endswith("/dist/share/ri") for f in ri]), "ri runs without its documentation")
    shared = [f.short_path for f in ctx.files.toolchain_files if "/dist/share/" in f.short_path]
    asserts.equals(env, [], shared[:1])
    return analysistest.end(env)

_ri_docs_test = analysistest.make(_ri_docs_impl, attrs = {"toolchain_files": attr.label(default = "@ruby//:files")})

def ruby_ri_docs_tests(name, size):
    """Asserts ri carries the share/ documentation and the toolchain tree, which every Ruby action takes, does not."""
    _ri_docs_test(
        name = name,
        target_under_test = "@ruby//:ri",
        size = size,
    )

def _frozen_impl(env, target):
    bundle_env = target[BundlerInfo].env
    asserts.equals(env, "true", bundle_env.get("BUNDLE_FROZEN"))

_frozen_test = target_test(_frozen_impl)

def ruby_gems_frozen_tests(name, size):
    """Asserts the gem hub bundle runs with BUNDLE_FROZEN."""
    _frozen_test(
        name = name,
        target_under_test = "@gems//:gems",
        size = size,
    )

def _generated_path_env_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, "BundleInstall")
    if action:
        asserts.equals(env, [], [arg for arg in action.argv if "bazel-out/cfg/" in arg], "BundleInstall is path mapped although its env names a generated file by its configuration path")
    return analysistest.end(env)

_generated_path_env_test = analysistest.make(
    _generated_path_env_impl,
    config_settings = {"//command_line_option:experimental_output_paths": "strip"},
)

def _unbuilt_bundle_install(name, **kwargs):
    for file in ["Gemfile", "Gemfile.lock"]:
        write_file(
            name = "%s_%s" % (name, file),
            out = "%s/%s" % (name, file),
            tags = ["manual"],
        )
    rb_bundle_install(
        name = name,
        testonly = True,
        gemfile = name + "_Gemfile",
        gemfile_lock = name + "_Gemfile.lock",
        gems = [],
        tags = ["manual"],
        **kwargs,
    )

def ruby_generated_path_env_tests(name, size):
    """Asserts a bundle install whose env names a generated file keeps the real output paths."""
    write_file(
        name = name + "_file",
        out = name + ".txt",
        tags = ["manual"],
    )
    _unbuilt_bundle_install(
        name = name + "_install",
        data = [name + "_file"],
        env = {"GENERATED": "$(execpath %s_file)" % name},
    )
    _generated_path_env_test(
        name = name,
        target_under_test = name + "_install",
        size = size,
    )

def _macos_minimum_impl(env, actions):
    installs = {action.mnemonic: action.env.get("MACOSX_DEPLOYMENT_TARGET") for action in actions if action.mnemonic.endswith("Install")}
    asserts.equals(env, {env.ctx.attr.mnemonic: "13.5"}, installs)

_macos_minimum_test = platform_actions_test(
    _macos_minimum_impl,
    attrs = {"mnemonic": attr.string(mandatory = True)},
    config_settings = {
        "//command_line_option:macos_minimum_os": "13.5",
        "//command_line_option:platforms": str(Label("//tools/platforms:macos_arm64")),
    },
)

def ruby_macos_minimum_tests(name, size):
    """Asserts the installs for macOS build native gems for the minimum macOS version of the build."""
    _unbuilt_bundle_install(
        name = name + "_bundle",
    )
    write_file(
        name = name + "_gem_file",
        out = name + "-1.0.0.gem",
        tags = ["manual"],
    )
    rb_gem_install(
        name = name + "_gem",
        testonly = True,
        gem = name + "_gem_file",
        tags = ["manual"],
    )
    for kind, mnemonic in [("bundle", "BundleInstall"), ("gem", "GemInstall")]:
        # Why: a Ruby on a Windows host cannot install gems for another system, so the install fails to analyze.
        _macos_minimum_test(
            target_compatible_with = on_windows(["@platforms//:incompatible"], []),
            name = "%s_%s_test" % (name, kind),
            size = size,
            mnemonic = mnemonic,
            target_under_test = "%s_%s" % (name, kind),
        )

def _fake_ruby_impl(ctx):
    return [platform_common.ToolchainInfo(
        bundle = ctx.file.program,
        bundle_build_env = {},
        env = {},
        files = [ctx.file.program],
        java_runtime = struct(files = depset(), java_home = ""),
        ruby = ctx.file.program,
        version = ctx.attr.version,
    )]

_fake_ruby = rule(
    implementation = _fake_ruby_impl,
    attrs = {
        "program": attr.label(allow_single_file = True, mandatory = True),
        "version": attr.string(mandatory = True),
    },
)

_NO_CC_TOOLCHAIN = {
    "//command_line_option:extra_execution_platforms": [str(Label("//ruby/tests:linux_without_cc_toolchain"))],
    "//command_line_option:extra_toolchains": [str(Label("//ruby/tests:any_host_ruby"))],
    "//command_line_option:platforms": [str(Label("//ruby/tests:linux_without_cc_toolchain"))],
}

_missing_cc_toolchain_test = failure_test_rule(_NO_CC_TOOLCHAIN)

def _jruby_install_impl(ctx):
    env = analysistest.begin(ctx)
    single_action(env, "BundleInstall")
    return analysistest.end(env)

_jruby_without_cc_toolchain_test = platform_analysistest(_jruby_install_impl, config_settings = _NO_CC_TOOLCHAIN)

def ruby_missing_cc_toolchain_tests(name, size):
    """Asserts an install on Linux asks for a C++ toolchain where none is registered, and JRuby does not."""
    native.platform(
        name = "linux_without_cc_toolchain",
        constraint_values = [
            "@platforms//cpu:mips64",
            "@platforms//os:linux",
        ],
    )
    for ruby, version in [("ruby", "3.4.12"), ("jruby", "jruby-10.0.2.0")]:
        _fake_ruby(
            name = "%s_%s" % (name, ruby),
            program = "//ruby/private/deps:Gemfile",
            version = version,
            tags = ["manual"],
        )
        _unbuilt_bundle_install(
            name = "%s_%s_install" % (name, ruby),
            ruby = "%s_%s" % (name, ruby),
        )
    native.toolchain(
        name = "any_host_ruby",
        toolchain = name + "_ruby",
        toolchain_type = _TOOLCHAIN_TYPE,
    )
    _missing_cc_toolchain_test(
        name = name + "_ruby_test",
        expected_failure_substring = "compiles its native gems with a C++ toolchain, and none is registered",
        target_under_test = name + "_ruby_install",
        size = size,
    )
    _unbuilt_bundle_install(
        name = name + "_pure_install",
        native_extensions = False,
        ruby = name + "_ruby",
    )
    _no_gem_compiler_test(
        name = name + "_pure_test",
        target_under_test = name + "_pure_install",
        size = size,
    )
    _jruby_without_cc_toolchain_test(
        name = name + "_jruby_test",
        target_under_test = name + "_jruby_install",
        size = size,
    )

def _gem_compiler_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, "BundleInstall")
    if action:
        settings = [file.path for file in action.inputs.to_list() if file.basename == "cc_install.txt"]
        asserts.equals(env, 1, len(settings))
        asserts.equals(env, [], [path for path in settings if path.startswith(analysistest.target_bin_dir_path(env) + "/")], "the gems compile for the target platform, not for the platform of the Ruby that loads them")
    script = single_action(env, "TemplateExpand")
    if script:
        command = script.substitutions["{binstubs_cmd}"]
        asserts.true(env, "/check_platform.rb \"$bundle_dir\" " in command and " \"riscv64 Linux\" && " in command, "the install for riscv64 does not check for extensions of another platform: " + command)
    return analysistest.end(env)

def _no_gem_compiler_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, "BundleInstall")
    if action:
        asserts.equals(env, [], [file.path for file in action.inputs.to_list() if file.basename == "cc_install.txt"], "an install without native extensions uses the C++ toolchain")
    return analysistest.end(env)

def _for_platform(platform):
    return {"//command_line_option:platforms": [str(platform)]}

_gem_compiler_test = platform_analysistest(_gem_compiler_impl, config_settings = _for_platform(Label("//tools/platforms:linux_riscv64")))

_no_gem_compiler_test = platform_analysistest(_no_gem_compiler_impl, config_settings = _NO_CC_TOOLCHAIN | {
    "//command_line_option:platforms": [str(Label("//ruby/tests:linux_ppc64le"))],
})

def _no_platform_check_impl(ctx):
    env = analysistest.begin(ctx)
    script = single_action(env, "TemplateExpand")
    if script:
        command = script.substitutions["{binstubs_cmd}"]
        asserts.false(env, "check_platform.rb" in command, "the install checks for extensions of another platform: " + command)
    return analysistest.end(env)

# Why: rb_bundle_install declares bin/private in its package, so two installs in one configuration conflict.
_jruby_no_platform_check_test = platform_analysistest(_no_platform_check_impl, config_settings = _for_platform(Label("//ruby/tests:linux_ppc64le")))
_rbconfig_no_platform_check_test = platform_analysistest(_no_platform_check_impl, config_settings = _for_platform(Label("//ruby/tests:linux_s390x")))

def _gem_install_check_impl(ctx):
    env = analysistest.begin(ctx)
    script = single_action(env, "TemplateExpand")
    if script:
        command = script.substitutions["{check}"]
        asserts.true(env, "/check_platform.rb" in command and command.endswith("\"riscv64 Linux\""), "the gem install for riscv64 does not check for extensions of another platform: " + command)
    return analysistest.end(env)

_gem_install_check_test = platform_analysistest(_gem_install_check_impl, config_settings = _for_platform(Label("//tools/platforms:linux_riscv64")))

_windows_gem_install_test = failure_test_rule(config_settings = _for_platform(Label("//tools/platforms:windows_x86_64")))

def ruby_gem_platform_tests(name, size):
    """Asserts gem installs check the extensions of another CPU, and fail between Windows and another system."""
    write_file(
        name = name + "_gem_file",
        out = name + "-1.0.0.gem",
        tags = ["manual"],
    )
    rb_gem_install(
        name = name + "_gem",
        testonly = True,
        gem = name + "_gem_file",
        tags = ["manual"],
    )
    _unbuilt_bundle_install(
        name = name + "_bundle",
    )

    # Why: a Ruby on a Windows host cannot install gems for another system, so the install fails to analyze.
    _gem_install_check_test(
        name = name + "_check_test",
        target_compatible_with = on_windows(["@platforms//:incompatible"], []),
        size = size,
        target_under_test = name + "_gem",
    )
    for kind in ["gem", "bundle"]:
        # Why: on a Windows host this Windows build is not a cross build, so nothing is refused.
        _windows_gem_install_test(
            name = "%s_windows_%s_test" % (name, kind),
            size = size,
            expected_failure_substring = "but the build is for x86_64 Windows. Gems do not install between Windows and another system.",
            target_compatible_with = on_windows(["@platforms//:incompatible"], []),
            target_under_test = "%s_%s" % (name, kind),
        )

def ruby_gem_compiler_tests(name, size, **kwargs):
    """Asserts a build for another CPU compiles native gems for the Ruby that installs them, and then looks for them, except with JRuby and --target-rbconfig."""
    _fake_ruby(
        name = name + "_fake_jruby",
        program = "//ruby/private/deps:Gemfile",
        version = "jruby-10.0.2.0",
        tags = ["manual"],
    )
    for install, attrs in {
        "install": {},
        "jruby_install": {"ruby": name + "_fake_jruby"},
        "rbconfig_install": {"extra_args": ["--target-rbconfig=rbconfig.rb"]},
    }.items():
        _unbuilt_bundle_install(
            name = "%s_%s" % (name, install),
            **attrs,
        )

    # Why: a Ruby on a Windows host cannot install gems for another system, so the install fails to analyze.
    _gem_compiler_test(
        name = name,
        target_compatible_with = on_windows(["@platforms//:incompatible"], []),
        target_under_test = name + "_install",
        size = size,
        **kwargs,
    )
    for exempt, cpu, no_platform_check_test in [
        ("jruby", "ppc64le", _jruby_no_platform_check_test),
        ("rbconfig", "s390x", _rbconfig_no_platform_check_test),
    ]:
        native.platform(
            name = "linux_" + cpu,
            constraint_values = [
                "@platforms//cpu:" + cpu,
                "@platforms//os:linux",
            ],
        )

        # Why: a Ruby on a Windows host cannot install gems for another system, so the install fails to analyze.
        no_platform_check_test(
            name = "%s_%s" % (name, exempt),
            target_under_test = "%s_%s_install" % (name, exempt),
            target_compatible_with = [] if exempt == "jruby" else on_windows(["@platforms//:incompatible"], []),
            size = size,
            **kwargs,
        )

_SEVEN_ZIP = Label("@dx_seven_zip_host//:7z.exe")

def _install_steps(platform):
    steps = []

    def download(**_options):
        steps.append("download")
        return struct(wait = lambda: steps.append("wait"))

    def execute(_command, **_options):
        steps.append("execute")
        return struct(return_code = 0, stdout = "", stderr = "")

    def path(name):
        if name == _SEVEN_ZIP:
            steps.append("fetch_7z")
        return struct(readdir = lambda: [], get_child = lambda _child: struct(exists = True))

    fake = struct(
        name = "fake",
        attr = struct(seven_zip = _SEVEN_ZIP),
        os = struct(name = "linux", arch = "amd64"),
        read = lambda _label: json.encode({"cells": {"windows_x86_64": {"sha256": "abc", "strip_prefix": "msys64", "urls": ["https://a.test/msys2-base.tar.zst"]}}}),
        report_progress = lambda _message: None,
        download = download,
        extract = lambda **_options: steps.append("extract"),
        execute = execute,
        path = path,
        delete = lambda _path: None,
        rename = lambda _child, _to: None,
        file = lambda *_args, **_options: None,
    )
    portable = DATA["dx_ruby"]["portable_ruby"]
    install_via_rubyinstaller(fake, portable["version"], platform, portable["sha256"])
    return steps

def _checks():
    return [
        expect_equal("x64 RubyInstaller downloads every archive before it unpacks one", _install_steps("x86_64_windows"), ["download"] * 4 + ["wait"] * 4 + ["extract"] * 4),
        expect_equal("arm RubyInstaller downloads every archive before it unpacks one", _install_steps("arm64_windows"), ["download"] * 4 + ["wait"] * 4 + ["fetch_7z"] + ["extract"] * 3 + ["execute"]),
        expect_equal("reproducible pinned linux portable", _reproducible("3.4.12", platform = "x86_64_linux"), True),
        expect_equal("reproducible pinned windows portable", _reproducible("3.4.12", platform = "x86_64_windows", is_windows_target = True), True),
        expect_equal("reproducible host platform", _reproducible("3.4.12", platform = ""), False),
        expect_equal("reproducible unpinned", _reproducible("3.4.12", platform = "x86_64_linux", sha256 = None), False),
        expect_equal("reproducible system", _reproducible("system", platform = "x86_64_linux"), False),
        expect_equal("reproducible truffleruby", _reproducible("truffleruby-25.0.0", platform = "x86_64_linux"), False),
        expect_equal("reproducible pinned jruby", _reproducible("jruby-10.0.2.0", platform = "", portable_ruby = False), True),
    ]

def _reproducible(version, platform, is_windows_target = False, portable_ruby = True, sha256 = "0" * 64):
    return is_reproducible(
        version = version,
        portable_ruby = portable_ruby,
        is_windows_target = is_windows_target,
        platform = platform,
        sha256 = sha256,
    )

ruby_metadata_tests = load_tests(_checks)

def ruby_crlf_tests(name, size):
    """Declares the test that the patched rules_ruby batch template keeps CRLF endings."""
    starlark_test(
        name = name,
        size = size,
        mode = "execution",
        file_line_endings = {"@rules_ruby//ruby/private/binary:binary.cmd.tpl": "crlf"},
    )

def _target_interpreter_impl(ctx):
    env = analysistest.begin(ctx)
    files = analysistest.target_under_test(env)[DefaultInfo].default_runfiles.files.to_list()
    interpreters = [file.path for file in files if file.path.endswith("/dist/bin/ruby")]
    asserts.equals(env, 1, len(interpreters), "the runfiles hold these interpreters: %s" % interpreters)
    for path in interpreters:
        asserts.true(env, "arm64_linux/" in path, "not the interpreter of the target platform: " + path)
    return analysistest.end(env)

_target_interpreter_test = platform_analysistest(_target_interpreter_impl, config_settings = _for_platform(Label("//tools/platforms:linux_arm64")))

def ruby_target_interpreter_tests(name, size):
    """Asserts a program built for another platform carries the Ruby of that platform."""
    write_file(
        name = name + "_main",
        out = name + "_main.rb",
        content = ["# frozen_string_literal: true", ""],
        tags = ["manual"],
    )
    for kind, rule in [("binary", ruby_binary), ("test", ruby_test)]:
        rule(
            name = "%s_%s_subject" % (name, kind),
            srcs = [name + "_main.rb"],
            main = name + "_main.rb",
            tags = ["manual"],
        )
        _target_interpreter_test(
            name = "%s_%s_test" % (name, kind),
            target_under_test = "%s_%s_subject" % (name, kind),
            size = size,
        )
