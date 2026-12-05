"""Analysis tests pinning the frozen quality settings defaults."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load(":runtime_reset.bzl", "RUNTIME_RESET_CARRIED", "RUNTIME_RESET_SETTINGS")

visibility("private")

_CANONICAL_PREFIX = "@@"  # buildifier: disable=canonical-repository

EXPECTED_OBSERVATIONS = """subject //config:settings_under_test
field python_version=3.12
field workspace={prefix}//.dx:policy
aspect_field aspect_seen=True
aspect_field field_count=2
aspect_field has_subject=True
aspect_field subject_label=//config:settings_under_test
aspect_field transitive_count=0""".format(prefix = _CANONICAL_PREFIX)

def settings_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [":settings_under_test"],
        expected_observations = EXPECTED_OBSERVATIONS,
    )

EXEC_EXPECTED_OBSERVATIONS = """subject //config:exec_settings_under_test
field exec_python_version=3.12
field exec_workspace={prefix}//config:default_workspace_policy
aspect_field aspect_seen=True
aspect_field field_count=2
aspect_field has_subject=True
aspect_field subject_label=//config:exec_settings_under_test
aspect_field transitive_count=0""".format(prefix = _CANONICAL_PREFIX)

def exec_settings_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [":exec_settings_under_test"],
        expected_observations = EXEC_EXPECTED_OBSERVATIONS,
    )

def tool_flag_scope_tests(name):
    """Declares a test that every tool label_flag declared before it in the package keeps its value in the exec."""
    unscoped = sorted([
        rule_name
        for rule_name, rule in native.existing_rules().items()
        if rule["kind"] == "label_flag" and rule_name.startswith("tool_") and rule.get("scope") != "universal"
    ])
    starlark_test(
        name = name,
        mode = "unit",
        checks = [expect_equal("tool_flags_without_universal_scope", unscoped, [])],
    )

EXPECTED_WORKSPACE_POLICY_OBSERVATIONS = """subject //config:workspace_policy_under_test
field config.ansible_lint=core/quality/configs/ansible_lint/config.yaml
field config.bicep=core/quality/configs/bicep/config.bicepconfig.json
field config.biome=biome.json
field config.buf=core/quality/configs/buf/config.yaml
field config.buildifier=.buildifier.json
field config.cfn_lint=core/quality/configs/cfn_lint/config.yaml
field config.checkmake=core/quality/configs/checkmake/config.ini
field config.clang_format=.clang-format
field config.clang_tidy=core/quality/configs/clang_tidy/config.clang-tidy
field config.cmakelint=core/quality/configs/cmakelint/config.cmakelintrc
field config.credo=core/quality/configs/credo/config.exs
field config.dart=core/quality/configs/dart/config.yaml
field config.detekt=core/quality/configs/detekt/config.yml
field config.docstrfmt=core/quality/configs/docstrfmt/config.toml
field config.dscanner=core/quality/configs/dscanner/config.ini
field config.elvis=core/quality/configs/elvis/config.config
field config.errcheck=core/quality/configs/errcheck/config.txt
field config.eslint=core/quality/configs/eslint/config.mjs
field config.fortitude=core/quality/configs/fortitude/config.toml
field config.fsharplint=core/quality/configs/fsharplint/config.json
field config.gersemi=core/quality/configs/gersemi/config.yaml
field config.govet=core/quality/configs/govet/config.json
field config.gplint=core/quality/configs/gplint/config.json
field config.graphql_eslint=core/quality/configs/graphql_eslint/config.json
field config.hadolint=core/quality/configs/hadolint/config.yaml
field config.hlint=core/quality/configs/hlint/config.yaml
field config.julialint=core/quality/configs/julialint/config.toml
field config.luals=core/quality/configs/luals/config.json
field config.lychee=lychee.toml
field config.markdown_check=core/quality/configs/markdown_check/config.txt
field config.mbake=core/quality/configs/mbake/config.toml
field config.mix_format=core/quality/configs/mix_format/config.exs
field config.perlcritic=core/quality/configs/perlcritic/config.perlcriticrc
field config.perltidy=core/quality/configs/perltidy/config.perltidyrc
field config.phpcs=core/quality/configs/phpcs/config.xml
field config.phpstan=core/quality/configs/phpstan/config.neon
field config.pmd=core/quality/configs/pmd/config.xml
field config.psscriptanalyzer=core/quality/configs/psscriptanalyzer/config.psd1
field config.pydoclint=core/quality/configs/pydoclint/config.toml
field config.qmlformat=core/quality/configs/qmlformat/config.qmlformat.ini
field config.qmllint=core/quality/configs/qmllint/config.qmllint.ini
field config.redocly=core/quality/configs/redocly/config.yaml
field config.regal=core/quality/configs/regal/config.yaml
field config.roslyn=core/quality/configs/roslyn/config.globalconfig
field config.rubocop=core/quality/configs/rubocop/config.yml
field config.ruff=ruff.toml
field config.rustfmt=rustfmt.toml
field config.scalafix=core/quality/configs/scalafix/config.conf
field config.scalafmt=.scalafmt.conf
field config.selene=core/quality/configs/selene/config.toml
field config.shellcheck=.shellcheckrc
field config.shfmt=.editorconfig
field config.spotbugs=core/quality/configs/spotbugs/config.xml
field config.sqlfluff=core/quality/configs/sqlfluff/config.cfg
field config.staticcheck=core/quality/configs/staticcheck/config.conf
field config.stylelint=core/quality/configs/stylelint/config.json
field config.stylua=core/quality/configs/stylua/config.toml
field config.swift_format=core/quality/configs/swift_format/config.json
field config.swift_lint=core/quality/configs/swift_lint/config.json
field config.taplo=core/quality/configs/taplo/config.toml
field config.tflint=core/quality/configs/tflint/config.hcl
field config.tombi=core/quality/configs/tombi/config.toml
field config.trivy_config=core/quality/configs/trivy_config/config.txt
field config.ty=core/quality/configs/ty/config.toml
field config.typos=typos.toml
field config.vale=core/quality/configs/vale/config.ini
field config.yamlfmt=core/quality/configs/yamlfmt/config.yaml
field config.yamllint=core/quality/configs/yamllint/config.yaml
field config.zizmor=core/quality/configs/zizmor/config.txt
field disabled.astro.audit=True
field disabled.astro.format=False
field disabled.astro.lint=False
field disabled.astro.typecheck=False
field disabled.bicep.audit=True
field disabled.bicep.format=False
field disabled.bicep.lint=False
field disabled.bicep.typecheck=True
field disabled.cc.audit=True
field disabled.cc.format=False
field disabled.cc.lint=False
field disabled.cc.typecheck=True
field disabled.cloudformation.audit=True
field disabled.cloudformation.format=True
field disabled.cloudformation.lint=False
field disabled.cloudformation.typecheck=True
field disabled.core.audit=True
field disabled.core.format=False
field disabled.core.lint=False
field disabled.core.typecheck=True
field disabled.cuda.audit=True
field disabled.cuda.format=False
field disabled.cuda.lint=False
field disabled.cuda.typecheck=True
field disabled.d.audit=True
field disabled.d.format=True
field disabled.d.lint=False
field disabled.d.typecheck=True
field disabled.dart.audit=True
field disabled.dart.format=False
field disabled.dart.lint=False
field disabled.dart.typecheck=False
field disabled.dockerfile.audit=True
field disabled.dockerfile.format=True
field disabled.dockerfile.lint=False
field disabled.dockerfile.typecheck=True
field disabled.fortran.audit=True
field disabled.fortran.format=True
field disabled.fortran.lint=False
field disabled.fortran.typecheck=True
field disabled.go.audit=True
field disabled.go.format=False
field disabled.go.lint=False
field disabled.go.typecheck=False
field disabled.go_module.audit=True
field disabled.go_module.format=False
field disabled.go_module.lint=False
field disabled.go_module.typecheck=True
field disabled.graphql.audit=True
field disabled.graphql.format=False
field disabled.graphql.lint=False
field disabled.graphql.typecheck=True
field disabled.haskell.audit=True
field disabled.haskell.format=True
field disabled.haskell.lint=False
field disabled.haskell.typecheck=True
field disabled.helm.audit=True
field disabled.helm.format=True
field disabled.helm.lint=False
field disabled.helm.typecheck=True
field disabled.html.audit=True
field disabled.html.format=False
field disabled.html.lint=False
field disabled.html.typecheck=True
field disabled.java.audit=True
field disabled.java.format=False
field disabled.java.lint=False
field disabled.java.typecheck=False
field disabled.javascript.audit=True
field disabled.javascript.format=False
field disabled.javascript.lint=False
field disabled.javascript.typecheck=True
field disabled.json.audit=True
field disabled.json.format=False
field disabled.json.lint=False
field disabled.json.typecheck=True
field disabled.julia.audit=True
field disabled.julia.format=True
field disabled.julia.lint=False
field disabled.julia.typecheck=True
field disabled.kotlin.audit=True
field disabled.kotlin.format=False
field disabled.kotlin.lint=False
field disabled.kotlin.typecheck=False
field disabled.kubernetes.audit=True
field disabled.kubernetes.format=True
field disabled.kubernetes.lint=False
field disabled.kubernetes.typecheck=True
field disabled.markdown.audit=True
field disabled.markdown.format=True
field disabled.markdown.lint=False
field disabled.markdown.typecheck=True
field disabled.mdx.audit=True
field disabled.mdx.format=False
field disabled.mdx.lint=False
field disabled.mdx.typecheck=False
field disabled.nix.audit=True
field disabled.nix.format=True
field disabled.nix.lint=False
field disabled.nix.typecheck=True
field disabled.objc.audit=True
field disabled.objc.format=False
field disabled.objc.lint=False
field disabled.objc.typecheck=False
field disabled.ocaml.audit=True
field disabled.ocaml.format=False
field disabled.ocaml.lint=False
field disabled.ocaml.typecheck=True
field disabled.oci_image.audit=True
field disabled.oci_image.format=True
field disabled.oci_image.lint=False
field disabled.oci_image.typecheck=False
field disabled.powershell.audit=True
field disabled.powershell.format=True
field disabled.powershell.lint=False
field disabled.powershell.typecheck=True
field disabled.python.audit=True
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field disabled.rust.audit=True
field disabled.rust.format=False
field disabled.rust.lint=False
field disabled.rust.typecheck=False
field disabled.scala.audit=True
field disabled.scala.format=False
field disabled.scala.lint=False
field disabled.scala.typecheck=False
field disabled.shell.audit=True
field disabled.shell.format=False
field disabled.shell.lint=False
field disabled.shell.typecheck=True
field disabled.starlark.audit=True
field disabled.starlark.format=False
field disabled.starlark.lint=False
field disabled.starlark.typecheck=True
field disabled.svelte.audit=True
field disabled.svelte.format=False
field disabled.svelte.lint=False
field disabled.svelte.typecheck=False
field disabled.swift.audit=True
field disabled.swift.format=False
field disabled.swift.lint=False
field disabled.swift.typecheck=True
field disabled.text.audit=True
field disabled.text.format=True
field disabled.text.lint=False
field disabled.text.typecheck=True
field disabled.toml.audit=True
field disabled.toml.format=False
field disabled.toml.lint=False
field disabled.toml.typecheck=True
field disabled.typescript.audit=True
field disabled.typescript.format=False
field disabled.typescript.lint=False
field disabled.typescript.typecheck=False
field disabled.vue.audit=True
field disabled.vue.format=False
field disabled.vue.lint=False
field disabled.vue.typecheck=False
field disabled.yaml.audit=True
field disabled.yaml.format=False
field disabled.yaml.lint=False
field disabled.yaml.typecheck=True
field disabled.zig.audit=True
field disabled.zig.format=False
field disabled.zig.lint=False
field disabled.zig.typecheck=True
field family.astro.audit=
field family.astro.format=prettier
field family.astro.lint=typos
field family.astro.typecheck=tsc
field family.bicep.audit=
field family.bicep.format=bicep
field family.bicep.lint=bicep,trivy_config,typos
field family.bicep.typecheck=
field family.cc.audit=
field family.cc.format=clang_format
field family.cc.lint=clang_tidy,typos
field family.cc.typecheck=
field family.cloudformation.audit=
field family.cloudformation.format=
field family.cloudformation.lint=cfn_lint,trivy_config,typos
field family.cloudformation.typecheck=
field family.core.audit=
field family.core.format=yamlfmt
field family.core.lint=actionlint,zizmor
field family.core.typecheck=
field family.cuda.audit=
field family.cuda.format=clang_format
field family.cuda.lint=clang_tidy,typos
field family.cuda.typecheck=
field family.d.audit=
field family.d.format=
field family.d.lint=dscanner,typos
field family.d.typecheck=
field family.dart.audit=
field family.dart.format=dart
field family.dart.lint=dart,typos
field family.dart.typecheck=dart
field family.dockerfile.audit=
field family.dockerfile.format=
field family.dockerfile.lint=hadolint,typos
field family.dockerfile.typecheck=
field family.fortran.audit=
field family.fortran.format=
field family.fortran.lint=fortitude,typos
field family.fortran.typecheck=
field family.go.audit=
field family.go.format=gofumpt
field family.go.lint=errcheck,govet,staticcheck,typos
field family.go.typecheck=gotype
field family.go_module.audit=
field family.go_module.format=modfmt
field family.go_module.lint=typos
field family.go_module.typecheck=
field family.graphql.audit=
field family.graphql.format=prettier
field family.graphql.lint=typos
field family.graphql.typecheck=
field family.haskell.audit=
field family.haskell.format=
field family.haskell.lint=typos
field family.haskell.typecheck=
field family.helm.audit=
field family.helm.format=
field family.helm.lint=helm,trivy_config,typos
field family.helm.typecheck=
field family.html.audit=
field family.html.format=prettier
field family.html.lint=typos
field family.html.typecheck=
field family.java.audit=
field family.java.format=google_java_format
field family.java.lint=pmd,spotbugs,typos
field family.java.typecheck=javac
field family.javascript.audit=
field family.javascript.format=biome
field family.javascript.lint=biome,typos
field family.javascript.typecheck=
field family.json.audit=
field family.json.format=biome
field family.json.lint=biome
field family.json.typecheck=
field family.julia.audit=
field family.julia.format=
field family.julia.lint=julialint,typos
field family.julia.typecheck=
field family.kotlin.audit=
field family.kotlin.format=ktfmt
field family.kotlin.lint=detekt,typos
field family.kotlin.typecheck=kotlinc
field family.kubernetes.audit=
field family.kubernetes.format=
field family.kubernetes.lint=kubeconform,trivy_config,typos
field family.kubernetes.typecheck=
field family.markdown.audit=
field family.markdown.format=
field family.markdown.lint=lychee,markdown_check,typos
field family.markdown.typecheck=
field family.mdx.audit=
field family.mdx.format=remark
field family.mdx.lint=lychee,typos
field family.mdx.typecheck=tsc
field family.nix.audit=
field family.nix.format=
field family.nix.lint=deadnix,typos
field family.nix.typecheck=
field family.objc.audit=
field family.objc.format=clang_format
field family.objc.lint=typos
field family.objc.typecheck=clang_syntax
field family.ocaml.audit=
field family.ocaml.format=topiary
field family.ocaml.lint=typos
field family.ocaml.typecheck=
field family.oci_image.audit=
field family.oci_image.format=
field family.oci_image.lint=trivy_image_config
field family.oci_image.typecheck=container_structure_test
field family.powershell.audit=
field family.powershell.format=
field family.powershell.lint=typos
field family.powershell.typecheck=
field family.python.audit=
field family.python.format=ruff
field family.python.lint=ruff,typos
field family.python.typecheck=ty
field family.rust.audit=
field family.rust.format=rustfmt
field family.rust.lint=clippy,typos
field family.rust.typecheck=rustc
field family.scala.audit=
field family.scala.format=scalafmt
field family.scala.lint=typos
field family.scala.typecheck=scalac
field family.shell.audit=
field family.shell.format=shfmt
field family.shell.lint=shellcheck,typos
field family.shell.typecheck=
field family.starlark.audit=
field family.starlark.format=buildifier
field family.starlark.lint=buildifier,typos
field family.starlark.typecheck=
field family.svelte.audit=
field family.svelte.format=prettier
field family.svelte.lint=typos
field family.svelte.typecheck=tsc
field family.swift.audit=
field family.swift.format=swift_format
field family.swift.lint=swift_lint,typos
field family.swift.typecheck=
field family.text.audit=
field family.text.format=
field family.text.lint=keep_sorted,typos
field family.text.typecheck=
field family.toml.audit=
field family.toml.format=taplo
field family.toml.lint=taplo,typos
field family.toml.typecheck=
field family.typescript.audit=
field family.typescript.format=biome
field family.typescript.lint=biome,typos
field family.typescript.typecheck=tsc
field family.vue.audit=
field family.vue.format=prettier
field family.vue.lint=typos
field family.vue.typecheck=tsc
field family.yaml.audit=
field family.yaml.format=yamlfmt
field family.yaml.lint=yamllint
field family.yaml.typecheck=
field family.zig.audit=
field family.zig.format=zig_fmt
field family.zig.lint=typos,zig_ast_check
field family.zig.typecheck=
aspect_field aspect_seen=True
aspect_field field_count=404
aspect_field has_subject=True
aspect_field subject_label=//config:workspace_policy_under_test
aspect_field transitive_count=0"""

def workspace_policy_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [":workspace_policy_under_test"],
        expected_observations = EXPECTED_WORKSPACE_POLICY_OBSERVATIONS,
    )

def runtime_reset_tests(name):
    """Declares a test that every setting the llvm runtime transitions reset has a carried value other than its default."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "runtime_reset_carried_settings",
                sorted([str(setting) for setting in RUNTIME_RESET_CARRIED]),
                sorted([str(setting) for setting in RUNTIME_RESET_SETTINGS]),
            ),
            expect_equal(
                "runtime_reset_carried_defaults",
                sorted([str(setting) for setting, value in RUNTIME_RESET_CARRIED.items() if RUNTIME_RESET_SETTINGS.get(setting) == value]),
                [],
            ),
        ],
    )
