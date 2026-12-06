"""Unit and analysis tests for workspace policy and applicability."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//core/quality/private:generated_policy.bzl", "generated_families_error")
load(":applicability.bzl", "capability_selection", "effective_classes", "selected_adapters")
load(":policy.bzl", "merge_configs", "merge_policy")

visibility("private")

_FIXTURE_ADAPTERS = {
    "fmt-a": ["rust"],
    "lint-a": ["rust", "python"],
    "lint-b": ["rust"],
}

_FIXTURE_SECTION = {
    "format": ["fmt-a"],
    "lint": ["lint-a", "lint-b"],
    "typecheck": [],
}

def policy_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "capability_selection returns the lint selection",
                capability_selection(_FIXTURE_SECTION, "lint"),
                ["lint-a", "lint-b"],
            ),
            expect_equal(
                "capability_selection returns [] for an unselected capability",
                capability_selection(_FIXTURE_SECTION, "audit"),
                [],
            ),
            expect_equal(
                "selected_adapters preserves policy order",
                selected_adapters(["lint-b", "lint-a"], _FIXTURE_ADAPTERS),
                ["lint-b", "lint-a"],
            ),
            expect_equal(
                "selected_adapters deduplicates repeated IDs",
                selected_adapters(["lint-a", "lint-a"], _FIXTURE_ADAPTERS),
                ["lint-a"],
            ),
            expect_equal(
                "effective_classes intersects three sets sorted",
                effective_classes(
                    ["rust", "python", "markdown"],
                    ["rust", "python"],
                    ["python", "markdown"],
                ),
                ["python"],
            ),
            expect_equal(
                "effective_classes is empty without adapter support",
                effective_classes(["rust"], ["python"], ["rust", "python"]),
                [],
            ),
            expect_equal(
                "effective_classes is empty without policy authorization",
                effective_classes(["rust"], ["rust"], ["python"]),
                [],
            ),
            expect_equal(
                "generated_families_error accepts capability and disabled keys",
                generated_families_error("p", {"python": {"disabled": ["audit"], "lint": ["ruff"]}}),
                "",
            ),
            expect_equal(
                "generated_families_error rejects an unknown spec key",
                generated_families_error("p", {"python": {"lints": ["ruff"]}}),
                "dx_generated_policy (p): family 'python' has unknown key 'lints'; use one of lint, typecheck, format, audit, disabled",
            ),
            expect_equal(
                "merge_policy keeps the base without sections",
                merge_policy({"rust": "r", "python": "p"}, [], [], True),
                ({"rust": "r", "python": "p"}, ""),
            ),
            expect_equal(
                "merge_policy lets a section replace a base family",
                merge_policy({"rust": "r", "python": "p"}, [("python", "p2")], [], True),
                ({"rust": "r", "python": "p2"}, ""),
            ),
            expect_equal(
                "merge_policy adds a new family",
                merge_policy({"rust": "r"}, [("go", "g")], [], True),
                ({"rust": "r", "go": "g"}, ""),
            ),
            expect_equal(
                "merge_policy drops a disabled family",
                merge_policy({"rust": "r", "python": "p"}, [], ["rust"], True),
                ({"python": "p"}, ""),
            ),
            expect_equal(
                "merge_policy rejects disabled without extends",
                merge_policy({}, [], ["rust"], False)[1],
                "workspace_policy: 'disabled' needs 'extends'",
            ),
            expect_equal(
                "merge_policy rejects disabling a family the base lacks",
                merge_policy({"rust": "r"}, [], ["go"], True)[1],
                "workspace_policy: cannot disable family 'go', which the base policy does not have",
            ),
            expect_equal(
                "merge_policy rejects a family both disabled and provided",
                merge_policy({"rust": "r"}, [("rust", "r2")], ["rust"], True)[1],
                "workspace_policy: family 'rust' is both disabled and provided",
            ),
            expect_equal(
                "merge_policy rejects a family provided twice",
                merge_policy({}, [("go", "a"), ("go", "b")], [], False)[1],
                "workspace_policy: family 'go' is provided twice",
            ),
            expect_equal(
                "merge_configs keeps the base without entries",
                merge_configs({"ruff": "a"}, []),
                ({"ruff": "a"}, ""),
            ),
            expect_equal(
                "merge_configs lets an entry override the base",
                merge_configs({"ruff": "a"}, [("ruff", "b")]),
                ({"ruff": "b"}, ""),
            ),
            expect_equal(
                "merge_configs adds a tool",
                merge_configs({"ruff": "a"}, [("vale", "v")]),
                ({"ruff": "a", "vale": "v"}, ""),
            ),
            expect_equal(
                "merge_configs rejects a tool listed twice",
                merge_configs({}, [("ruff", "a"), ("ruff", "b")])[1],
                "workspace_policy: configs lists tool 'ruff' twice",
            ),
        ],
    )

EXPECTED_POLICY_OBSERVATIONS = """subject //core/quality:disable_policy_under_test
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-a
field family.python.typecheck=
aspect_field aspect_seen=True
aspect_field field_count=8
aspect_field has_subject=True
aspect_field subject_label=//core/quality:disable_policy_under_test
aspect_field transitive_count=0
subject //core/quality:extends_policy_under_test
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field disabled.rust.audit=False
field disabled.rust.format=False
field disabled.rust.lint=False
field disabled.rust.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-a
field family.python.typecheck=
field family.rust.audit=
field family.rust.format=fmt-a
field family.rust.lint=lint-a,lint-b
field family.rust.typecheck=
aspect_field aspect_seen=True
aspect_field field_count=16
aspect_field has_subject=True
aspect_field subject_label=//core/quality:extends_policy_under_test
aspect_field transitive_count=0
subject //core/quality:override_policy_under_test
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field disabled.rust.audit=False
field disabled.rust.format=False
field disabled.rust.lint=False
field disabled.rust.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-b
field family.python.typecheck=
field family.rust.audit=
field family.rust.format=fmt-a
field family.rust.lint=lint-a,lint-b
field family.rust.typecheck=
aspect_field aspect_seen=True
aspect_field field_count=16
aspect_field has_subject=True
aspect_field subject_label=//core/quality:override_policy_under_test
aspect_field transitive_count=0
subject //core/quality:policy_under_test
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field disabled.rust.audit=False
field disabled.rust.format=False
field disabled.rust.lint=False
field disabled.rust.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-a
field family.python.typecheck=
field family.rust.audit=
field family.rust.format=fmt-a
field family.rust.lint=lint-a,lint-b
field family.rust.typecheck=
aspect_field aspect_seen=True
aspect_field field_count=16
aspect_field has_subject=True
aspect_field subject_label=//core/quality:policy_under_test
aspect_field transitive_count=0"""

def policy_analysis_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [
            ":policy_under_test",
            ":extends_policy_under_test",
            ":override_policy_under_test",
            ":disable_policy_under_test",
        ],
        expected_observations = EXPECTED_POLICY_OBSERVATIONS,
    )

EXPECTED_PROFILE_OBSERVATIONS = """subject //core/quality:generated_policy_under_test
field config.ansible_lint=core/quality/configs/ansible_lint/config.yaml
field config.bicep=core/quality/configs/bicep/config.bicepconfig.json
field config.biome=core/quality/configs/biome/config.json
field config.buf=core/quality/configs/buf/config.yaml
field config.buildifier=core/quality/configs/buildifier/config.json
field config.cfn_lint=core/quality/configs/cfn_lint/config.yaml
field config.checkmake=core/quality/configs/checkmake/config.ini
field config.clang_format=core/quality/configs/clang_format/config.clang-format
field config.clang_tidy=core/quality/configs/clang_tidy/config.clang-tidy
field config.cmakelint=core/quality/configs/cmakelint/config.cmakelintrc
field config.credo=core/quality/configs/credo/config.exs
field config.dart=core/quality/configs/dart/config.yaml
field config.detekt=core/quality/configs/detekt/config.yml
field config.dfmt=core/quality/configs/dfmt/config.editorconfig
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
field config.lychee=core/quality/configs/lychee/config.toml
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
field config.ruff=core/quality/configs/ruff/config.toml
field config.rustfmt=core/quality/configs/rustfmt/config.toml
field config.scalafix=core/quality/configs/scalafix/config.conf
field config.scalafmt=core/quality/configs/scalafmt/config.conf
field config.selene=core/quality/configs/selene/config.toml
field config.shellcheck=core/quality/configs/shellcheck/config.shellcheckrc
field config.shfmt=core/quality/configs/shfmt/config.editorconfig
field config.spotbugs=core/quality/configs/spotbugs/config.xml
field config.sqlfluff=core/quality/configs/sqlfluff/config.cfg
field config.staticcheck=core/quality/configs/staticcheck/config.conf
field config.stylelint=core/quality/configs/stylelint/config.json
field config.stylua=core/quality/configs/stylua/config.toml
field config.swift_format=core/quality/configs/swift_format/config.json
field config.swift_lint=core/quality/configs/swift_lint/config.json
field config.swiftlint=core/quality/configs/swiftlint/config.yml
field config.taplo=core/quality/configs/taplo/config.toml
field config.tflint=core/quality/configs/tflint/config.hcl
field config.tombi=core/quality/configs/tombi/config.toml
field config.trivy_config=core/quality/configs/trivy_config/config.txt
field config.ty=core/quality/configs/ty/config.toml
field config.typos=core/quality/configs/typos/config.toml
field config.vale=core/quality/corpus_vale.ini
field config.yamlfmt=core/quality/configs/yamlfmt/config.yaml
field config.yamllint=core/quality/configs/yamllint/config.yaml
field config.zizmor=core/quality/configs/zizmor/config.txt
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-a
field family.python.typecheck=
aspect_field aspect_seen=True
aspect_field field_count=77
aspect_field has_subject=True
aspect_field subject_label=//core/quality:generated_policy_under_test
aspect_field transitive_count=0
subject //core/quality:merged_generated_policy_under_test
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field disabled.rust.audit=True
field disabled.rust.format=False
field disabled.rust.lint=False
field disabled.rust.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=ruff
field family.python.typecheck=
field family.rust.audit=
field family.rust.format=rustfmt
field family.rust.lint=clippy,typos
field family.rust.typecheck=rustc
aspect_field aspect_seen=True
aspect_field field_count=16
aspect_field has_subject=True
aspect_field subject_label=//core/quality:merged_generated_policy_under_test
aspect_field transitive_count=0"""

def policy_profile_analysis_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [
            ":generated_policy_under_test",
            ":merged_generated_policy_under_test",
        ],
        expected_observations = EXPECTED_PROFILE_OBSERVATIONS,
    )
