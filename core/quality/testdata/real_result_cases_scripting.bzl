"""Real-result cases for Python, Ruby, Perl, PHP, Lua, Julia, Dart, PowerShell, shell and JavaScript tools."""

load(":real_result_case_kinds.bzl", "EVERY_PLATFORM", "shipped_dirty_case", "split_case", "typecheck_case")

visibility("private")

def _ruff_shipped_case(name, contains, absent):
    return {
        "name": "real_result_ruff_shipped_" + name,
        "target": "//core/quality/testdata/ruff_shipped:" + name,
        "config": "shared",
        "tool": "ruff",
        "capability": "lint",
        "class": "python",
        "contains": contains,
        "absent": absent,
    }

def _eslint_packages_case(name, target, contains):
    return {
        "name": "real_result_eslint_packages_" + name,
        "target": "//core/quality/testdata/eslint_packages" + target,
        "config": "shared",
        "tool": "eslint",
        "capability": "lint",
        "class": "javascript",
        "macos_arm64": True,
        "windows_x86_64": True,
        "contains": contains,
        "absent": ["Fatal error"],
    }

SCRIPTING_CASES = [
    _eslint_packages_case("root", ":app", ["eslint_packages/app.js", "acme/words"]),
    _eslint_packages_case("nested", "/sub:app", ["eslint_packages/sub/app.js", "acme/words", "scoped/short"]),
    _ruff_shipped_case("clean", ["ruff_shipped/clean.py"], ["D413", "D417", "F401", "Failed to"]),
    shipped_dirty_case("julialint", "julia", "julia", ["Dirty.jl", "ambiguous `.` syntax"], ["Fatal error"]),
    _ruff_shipped_case("undocumented_param", ["ruff_shipped/undocumented_param.py", "D417"], []),
    _ruff_shipped_case("unused_argument_test", ["ruff_shipped/unused_argument_test.py", "ARG001"], []),
    typecheck_case("ty", "python", "clean", "//core/quality/testdata/ty_typecheck:clean", ["ty_typecheck/clean.py"], ["Fatal error", "invalid-assignment"]),
    typecheck_case("ty", "jupyter", "notebook_clean", "//core/quality/tests/fixtures/consumer_policy:clean_jupyter", ["clean.ipynb"], ["Fatal error", "invalid-assignment"]),
    typecheck_case("ty", "jupyter", "notebook_dirty", "//core/quality/testdata/file_libraries:jupyter_type_dirty", ["jupyter/typecheck_dirty.ipynb", "invalid-assignment"], ["Fatal error"]),
    typecheck_case("ty", "python", "dirty", "//core/quality/testdata/ty_typecheck:mismatch", ["ty_typecheck/mismatch.py", "invalid-assignment"], ["Fatal error"]),
    {
        "name": "real_result_eslint_typed",
        "target": "//core/quality/testdata/eslint_typed_owned/app:app",
        "config": "shared",
        "tool": "eslint",
        "capability": "lint",
        "class": "typescript",
        "linux_arm64": True,
        "macos_arm64": True,
        "contains": ["eslint_typed_owned/app/app.ts", "no-floating-promises", "no-unnecessary-type-assertion"],
        "absent": ["no-unsafe-", "Parsing error", "was not found by the project service"],
    },
    split_case("eslint", "lint", "typescript", "typed_test_dirty", "//core/quality/testdata/eslint_typed_owned/app:app_test", "core/quality/testdata/eslint_typed_owned/app/app_test.ts", "no-floating-promises"),
    split_case("eslint", "lint", "typescript", "typed_binary_dirty", "//core/quality/testdata/eslint_typed_owned/app:app_main", "core/quality/testdata/eslint_typed_owned/app/app_main.ts", "no-floating-promises"),
    split_case("eslint", "lint", "typescript", "typed_node_test_clean", "//core/quality/testdata/eslint_typed_owned/app:node_test", "core/quality/testdata/eslint_typed_owned/app/node_test.ts", "no-floating-promises"),
    {
        "name": "real_result_sorbet_clean",
        "target": "//core/quality/testdata/ruby_owned:clean",
        "config": "shared",
        "tool": "sorbet",
        "capability": "typecheck",
        "class": "ruby",
        "contains": [],
        "absent": ["UndeclaredName", "Fatal error"],
    },
    {
        "name": "real_result_sorbet_dirty",
        "target": "//core/quality/testdata/ruby_owned:dirty",
        "config": "shared",
        "tool": "sorbet",
        "capability": "typecheck",
        "class": "ruby",
        "contains": ["UndeclaredName"],
        "absent": [],
    },
    split_case("julia_format", "format", "julia", "clean", "//julia/tests/conformance:Greet", "julia/tests/conformance/src/Greet.jl", "file is not formatted"),
    split_case("julia_format", "format", "julia", "unformatted", "//julia/tests/conformance:FormatDirty", "julia/tests/conformance/format_dirty/FormatDirty.jl", "file is not formatted"),
    split_case("julialint", "lint", "julia", "clean", "//julia/tests/conformance:Greet", "julia/tests/conformance/src/Greet.jl", "ambiguous `.` syntax"),
    split_case("perlcritic", "lint", "perl", "clean", "//perl/tests/conformance:conformance", "perl/tests/conformance/lib/Greet.pm", "RequireUseStrict"),
    split_case("julia_format", "format", "julia", "upstream_unformatted", "//julia/tests/conformance:UpstreamFormatDirty", "julia/tests/conformance/format_dirty/FormatDirty.jl", "file is not formatted"),
    split_case("julialint", "lint", "julia", "upstream_dirty", "//julia/tests/conformance:UpstreamLintDirty", "julia/tests/conformance/lint_dirty/LintDirty.jl", "index_from_length"),
    split_case("perlcritic", "lint", "perl", "upstream_dirty", "//perl/tests/conformance:upstream_lint_dirty", "perl/tests/conformance/lib/LintDirty.pm", "RequireUseStrict"),
    split_case("perltidy", "format", "perl", "upstream_unformatted", "//perl/tests/conformance:upstream_format_dirty", "perl/tests/conformance/lib/FormatDirty.pm", "file is not formatted"),
    split_case("perlcritic", "lint", "perl", "dirty", "//perl/tests/conformance:lint_dirty", "perl/tests/conformance/lib/LintDirty.pm", "RequireUseStrict"),
    split_case("phpstan", "typecheck", "php", "clean", "//php/tests/conformance:conformance", "php/tests/conformance/src/Conformance/Greet.php", "should return int"),
    split_case("phpstan", "typecheck", "php", "dirty", "//core/quality/testdata/php_owned:type_dirty", "core/quality/testdata/php_owned/TypeDirty.php", "should return int"),
    split_case("phpcs", "lint", "php", "clean", "//php/tests/conformance:conformance", "php/tests/conformance/src/Conformance/Greet.php", "Generic.PHP.LowerCaseConstant"),
    split_case("phpcs", "lint", "php", "dirty", "//php/tests/conformance:lint_dirty", "php/tests/conformance/src/Conformance/LintDirty.php", "Generic.PHP.LowerCaseConstant"),
    split_case("biome", "format", "javascript", "clean", "//javascript/tests/conformance:conformance", "javascript/tests/conformance/greet.js", "file is not formatted", config = "default"),
    split_case("biome", "format", "javascript", "unformatted", "//javascript/tests/conformance:format_dirty", "javascript/tests/conformance/format_dirty.js", "file is not formatted", config = "default"),
    split_case("perltidy", "format", "perl", "clean", "//perl/tests/conformance:conformance", "perl/tests/conformance/lib/Greet.pm", "file is not formatted"),
    split_case("perltidy", "format", "perl", "unformatted", "//perl/tests/conformance:format_dirty", "perl/tests/conformance/lib/FormatDirty.pm", "file is not formatted"),
    split_case("rubocop", "format", "ruby", "clean", "//ruby/tests/conformance:conformance", "ruby/tests/conformance/greet.rb", "Layout/"),
    split_case("rubocop", "format", "ruby", "unformatted", "//ruby/tests/conformance:format_dirty", "ruby/tests/conformance/lib/format_dirty.rb", "Layout/"),
    typecheck_case("jet", "julia", "clean", "//julia/tests/conformance:Greet", ["Greet.jl"], ["Fatal error"]) | EVERY_PLATFORM,
    typecheck_case("jet", "julia", "dirty", "//core/quality/testdata/jet_dirty:buggy", ["buggy.jl", "UndefVarError"], ["Fatal error"]) | EVERY_PLATFORM,
    typecheck_case("dart", "dart", "clean", "//dart/tests/conformance:conformance", ["greet.dart"], ["Fatal error", "invalid_assignment"]),
    typecheck_case("dart", "dart", "dirty", "//dart/tests/conformance:type_dirty", ["type_dirty.dart", "invalid_assignment"], ["Fatal error"]),
    typecheck_case("luals", "lua", "clean", "//lua/tests/conformance:conformance", ["greet.lua"], ["Fatal error"]) | EVERY_PLATFORM,
    typecheck_case("luals", "lua", "dirty", "//core/quality/testdata/luals_dirty:mismatch", ["mismatch.lua", "type-mismatch"], ["Fatal error"]) | EVERY_PLATFORM,
    typecheck_case("luals", "lua", "undocumented", "//core/quality/testdata/luals_dirty:undocumented", ["undocumented.lua", "incomplete-signature-doc", "missing-global-doc"], ["Fatal error"]) | EVERY_PLATFORM,
    split_case("psscriptanalyzer", "lint", "powershell", "clean", "//powershell/tests/conformance:conformance", "powershell/tests/conformance/Greet.psm1", "PSAvoidUsingWriteHost"),
    split_case("psscriptanalyzer", "lint", "powershell", "dirty", "//powershell/tests/conformance:lint_dirty", "powershell/tests/conformance/lib/LintDirty.psm1", "PSAvoidUsingWriteHost"),
    split_case("psscriptanalyzer", "format", "powershell", "format_clean", "//powershell/tests/conformance:conformance", "powershell/tests/conformance/Greet.psm1", "file is not formatted"),
    split_case("psscriptanalyzer", "format", "powershell", "unformatted", "//powershell/tests/conformance:format_dirty", "powershell/tests/conformance/lib/FormatDirty.psm1", "file is not formatted"),
    split_case("shellcheck", "lint", "shell", "clean", "//tools/coverage/conformance:conformance", "tools/coverage/conformance/clean.sh", "SC2086", config = "default"),
    split_case("shellcheck", "lint", "shell", "dirty", "//tools/coverage/conformance:lint_dirty", "tools/coverage/conformance/lint_dirty.sh", "SC2086", config = "default"),
    split_case("shellcheck", "lint", "shell", "upstream_dirty", "//tools/coverage/conformance:upstream_lint_dirty", "tools/coverage/conformance/lint_dirty.sh", "SC2086", config = "default"),
    split_case("shellcheck", "lint", "shell", "upstream_extensionless_dirty", "//tools/coverage/conformance:upstream_extensionless_dirty", "tools/coverage/conformance/extensionless_dirty", "SC2086", config = "default"),
    split_case("shellcheck", "lint", "shell", "upstream_library_extensionless_dirty", "//tools/coverage/conformance:upstream_library_extensionless_dirty", "tools/coverage/conformance/extensionless_dirty", "SC2086", config = "default"),
    split_case("ruff", "lint", "jupyter", "notebook_clean", "//core/quality/tests/fixtures/consumer_policy:clean_jupyter", "clean.ipynb", "F401"),
    split_case("ruff", "lint", "jupyter", "notebook_dirty", "//core/quality/testdata/file_libraries:jupyter_dirty", "core/quality/testdata/jupyter/lint_dirty.ipynb", "F401"),
    split_case("ruff", "lint", "python", "upstream_dirty", "//python/tests/conformance:upstream_lint_dirty", "python/tests/conformance/lint_dirty.py", "F401", config = "default"),
    split_case("ruff", "format", "python", "upstream_unformatted", "//python/tests/conformance:upstream_format_dirty", "python/tests/conformance/format_dirty.py", "would be reformatted", config = "default"),
    split_case("shellcheck", "lint", "shell", "path_collision_dirty", "//tools/coverage/conformance:lint_dirty", "tools/coverage/conformance/lint_dirty.sh", "SC2086", config = "shellcheck_path_collision"),
    split_case("rubocop", "lint", "ruby", "dirty", "//ruby/tests/conformance:lint_dirty", "ruby/tests/conformance/lib/lint_dirty.rb", "Style/FrozenStringLiteralComment"),
] + [
    split_case("prettier", "format", lang, lang + "_unformatted", "//%s/tests/conformance:format_dirty" % lang, "%s/tests/conformance/%s" % (lang, file), "file is not formatted") | EVERY_PLATFORM
    for lang, file in {"astro": "format_dirty.astro", "vue": "FormatDirty.vue"}.items()
] + [
    split_case("tsc", "typecheck", cls, "typecheck_%s_dirty" % cls, "//%s/tests/fixtures/typecheck:%s" % (lang, target), "%s/tests/fixtures/typecheck/%s" % (lang, file), "TS2345", config = config) | EVERY_PLATFORM | {"typecheck_subject": True}
    for cls, lang, target, file, config in [
        ("astro", "astro", "bad", "bad.astro", "default"),
        ("javascript", "javascript", "ts_dep", "use_typed.js", "opt_in"),
        ("jsx", "javascript", "jsx_dirty", "ParsedJs.jsx", "opt_in"),
        ("mdx", "mdx", "bad", "bad.mdx", "default"),
        ("svelte", "svelte", "bad", "bad.svelte", "default"),
        ("tsx", "javascript", "tsx_dirty", "ParsedTs.tsx", "default"),
        ("vue", "vue", "bad", "bad.vue", "default"),
    ]
]
