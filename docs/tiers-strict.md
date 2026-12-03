# Strict tiers

This page shows what each lint and format tool checks on top of the standard tier. Strict is the default tier.

## Pick the tier

1. Open `dx.toml` at the root of your workspace, the folder that holds `MODULE.bazel`. Create it if it is missing.
2. Set `tier`:

   ```toml
   schema_version = 1
   tier = "strict"
   ```

3. Run `tools/dx config <tool>`, such as `tools/dx config ruff`, to see the files that tool now reads.

Without `dx.toml`, every tool runs at the strict tier. Set `tier = "standard"` to opt down. To give one family, such as `rust`, its own tier, set `tier` under `[families.rust]`. The [config reference](cli/commands/config.md#dxtoml) lists every key.

To change a single setting, edit the tool's own config file at the root of your repo. The [quality page](cli/commands/quality.md) lists the file each tool reads.

## Tools

Each section below is a diff from the standard config of one tool to its strict config. Each tier file is complete on its own, so the diff is the whole difference. Each section names the tool, where its tier config comes from, and the native config file you edit to change it. This page is generated. To refresh it, run `bazel run //docs:update_tiers`.

### buf

Source: dx. Native file: `buf.yaml`.

```diff
--- a/core/quality/tiers/buf/strict.yaml
+++ b/core/quality/tiers/buf/strict.yaml
@@ -2,6 +2,8 @@
 lint:
   use:
     - STANDARD
+    - COMMENTS
+    - UNARY_RPC
 breaking:
   use:
-    - WIRE_JSON
+    - FILE
```

### buildifier

Source: dx. Native file: `.buildifier.json`.

```diff
--- a/core/quality/tiers/buildifier/strict.json
+++ b/core/quality/tiers/buildifier/strict.json
@@ -1,3 +1,3 @@
 {
-	"warnings": "default"
+	"warnings": "all"
 }
```

### checkmake

Source: dx. Native file: `checkmake.ini`.

```diff
--- a/core/quality/tiers/checkmake/strict.ini
+++ b/core/quality/tiers/checkmake/strict.ini
@@ -1,5 +1,6 @@
 [maxbodylength]
-disabled=true
+disabled=false
+maxBodyLength=5
 
 [minphony]
 disabled=false
```

### cmakelint

Source: dx. Native file: `.cmakelintrc`.

```diff
--- a/core/quality/tiers/cmakelint/strict.cmakelintrc
+++ b/core/quality/tiers/cmakelint/strict.cmakelintrc
@@ -1,2 +1,2 @@
 # gersemi owns layout, so the whitespace and line length checks are off.
-filter=-linelength,-whitespace/eol,-whitespace/extra,-whitespace/indent,-whitespace/mismatch,-whitespace/newline,-whitespace/tabs,-convention/filename
+filter=-linelength,-whitespace/eol,-whitespace/extra,-whitespace/indent,-whitespace/mismatch,-whitespace/newline,-whitespace/tabs
```

### dart

Source: dx. Native file: `analysis_options.yaml`.

```diff
--- a/core/quality/tiers/dart/strict.yaml
+++ b/core/quality/tiers/dart/strict.yaml
@@ -93,3 +93,29 @@
     - use_super_parameters
     - valid_regexps
     - void_checks
+    - avoid_dynamic_calls
+    - avoid_returning_null_for_future
+    - avoid_type_to_string
+    - avoid_void_async
+    - cancel_subscriptions
+    - cast_nullable_to_non_nullable
+    - close_sinks
+    - discarded_futures
+    - invalid_case_patterns
+    - literal_only_boolean_expressions
+    - no_adjacent_strings_in_list
+    - no_runtimeType_toString
+    - noop_primitive_operations
+    - only_throw_errors
+    - prefer_void_to_null
+    - test_types_in_equals
+    - throw_in_finally
+    - unawaited_futures
+    - unnecessary_await_in_return
+    - unnecessary_breaks
+    - unnecessary_statements
+analyzer:
+  language:
+    strict-casts: true
+    strict-inference: true
+    strict-raw-types: true
```

### docstrfmt

Source: dx. Native file: `docstrfmt.toml`.

```diff
--- a/core/quality/tiers/docstrfmt/strict.toml
+++ b/core/quality/tiers/docstrfmt/strict.toml
@@ -2,4 +2,5 @@
 bullet-list-marker = "-"
 format-python-code-blocks = true
 indent-width = 3
-line-length = 88
+line-length = 80
+ordered-marker = "1"
```

### eslint

Source: dx. Native file: `eslint.config.mjs, eslint.config.js, eslint.config.cjs, eslint.config.ts, .eslintrc*`.

```diff
--- a/core/quality/tiers/eslint/strict.mjs
+++ b/core/quality/tiers/eslint/strict.mjs
@@ -1,13 +1,44 @@
 import { defineConfig } from "eslint/config";
 import globals from "globals";
 import tseslint from "typescript-eslint";
-import frameworks from "./frameworks.mjs";
+import frameworks, { strict as frameworkRules } from "./frameworks.mjs";
 
 const typed = process.env.DX_ESLINT_TYPED === "1";
 const typescriptFiles = ["**/*.ts", "**/*.tsx", "**/*.mts", "**/*.cts"];
 
+// Focused and skipped tests that a runner would silently narrow.
+const testOnly = [
+	{
+		selector:
+			"CallExpression[callee.object.name=/^(describe|it|test|suite)$/][callee.property.name=/^(only|skip)$/]",
+		message: "Remove .only and .skip before committing; every test runs.",
+	},
+	{
+		selector:
+			"CallExpression[callee.name=/^(fdescribe|fit|xdescribe|xit|xtest)$/]", // spellchecker:disable-line
+		message:
+			"Remove focused and disabled test calls before committing; every test runs.",
+	},
+];
+
 const core = {
 	"constructor-super": "error",
+	curly: "error",
+	eqeqeq: ["error", "always"],
+	"no-alert": "error",
+	"no-await-in-loop": "error",
+	"no-console": "error",
+	"no-eval": "error",
+	"no-implied-eval": "error",
+	"no-new-func": "error",
+	"no-param-reassign": ["error", { props: true }],
+	"no-restricted-syntax": ["error", ...testOnly],
+	"no-throw-literal": "error",
+	"no-var": "error",
+	"prefer-const": "error",
+	"prefer-promise-reject-errors": "error",
+	"require-atomic-updates": "error",
+	"require-await": "error",
 	"for-direction": "error",
 	"getter-return": "error",
 	"no-async-promise-executor": "error",
@@ -92,39 +123,66 @@
 	"no-undef": "off",
 	"no-unreachable": "off",
 	"no-unsafe-negation": "off",
-	"no-var": "error",
 	"no-with": "off",
-	"prefer-const": "error",
 	"prefer-rest-params": "error",
 	"prefer-spread": "error",
 	"@typescript-eslint/await-thenable": "error",
-	"@typescript-eslint/ban-ts-comment": "error",
+	"@typescript-eslint/consistent-type-imports": "error",
+	"@typescript-eslint/no-import-type-side-effects": "error",
+	"@typescript-eslint/switch-exhaustiveness-check": [
+		"error",
+		{ requireDefaultForNonUnion: true },
+	],
+	"@typescript-eslint/ban-ts-comment": [
+		"error",
+		{
+			minimumDescriptionLength: 10,
+		},
+	],
 	"no-array-constructor": "off",
 	"@typescript-eslint/no-array-constructor": "error",
 	"@typescript-eslint/no-array-delete": "error",
 	"@typescript-eslint/no-base-to-string": "error",
+	"@typescript-eslint/no-confusing-void-expression": "error",
+	"@typescript-eslint/no-deprecated": "error",
 	"@typescript-eslint/no-duplicate-enum-values": "error",
 	"@typescript-eslint/no-duplicate-type-constituents": "error",
+	"@typescript-eslint/no-dynamic-delete": "error",
 	"@typescript-eslint/no-empty-object-type": "error",
 	"@typescript-eslint/no-explicit-any": "error",
 	"@typescript-eslint/no-extra-non-null-assertion": "error",
+	"@typescript-eslint/no-extraneous-class": "error",
 	"@typescript-eslint/no-floating-promises": "error",
 	"@typescript-eslint/no-for-in-array": "error",
+	"@typescript-eslint/no-generated-empty-object-type": "error",
 	"no-implied-eval": "off",
 	"@typescript-eslint/no-implied-eval": "error",
+	"@typescript-eslint/no-invalid-void-type": "error",
+	"@typescript-eslint/no-meaningless-void-operator": "error",
 	"@typescript-eslint/no-misused-new": "error",
 	"@typescript-eslint/no-misused-promises": "error",
+	"@typescript-eslint/no-misused-spread": "error",
+	"@typescript-eslint/no-mixed-enums": "error",
 	"@typescript-eslint/no-namespace": "error",
+	"@typescript-eslint/no-non-null-asserted-nullish-coalescing": "error",
 	"@typescript-eslint/no-non-null-asserted-optional-chain": "error",
+	"@typescript-eslint/no-non-null-assertion": "error",
 	"@typescript-eslint/no-redundant-type-constituents": "error",
 	"@typescript-eslint/no-require-imports": "error",
 	"@typescript-eslint/no-this-alias": "error",
+	"@typescript-eslint/no-unnecessary-boolean-literal-compare": "error",
+	"@typescript-eslint/no-unnecessary-condition": "error",
+	"@typescript-eslint/no-unnecessary-template-expression": "error",
+	"@typescript-eslint/no-unnecessary-type-arguments": "error",
 	"@typescript-eslint/no-unnecessary-type-assertion": "error",
 	"@typescript-eslint/no-unnecessary-type-constraint": "error",
+	"@typescript-eslint/no-unnecessary-type-conversion": "error",
+	"@typescript-eslint/no-unnecessary-type-parameters": "error",
 	"@typescript-eslint/no-unsafe-argument": "error",
 	"@typescript-eslint/no-unsafe-assignment": "error",
 	"@typescript-eslint/no-unsafe-call": "error",
 	"@typescript-eslint/no-unsafe-declaration-merging": "error",
+	"@typescript-eslint/no-unsafe-enum-assignment": "error",
 	"@typescript-eslint/no-unsafe-enum-comparison": "error",
 	"@typescript-eslint/no-unsafe-function-type": "error",
 	"@typescript-eslint/no-unsafe-member-access": "error",
@@ -134,19 +192,52 @@
 	"@typescript-eslint/no-unused-expressions": "error",
 	"no-unused-vars": "off",
 	"@typescript-eslint/no-unused-vars": "error",
+	"no-useless-constructor": "off",
+	"@typescript-eslint/no-useless-constructor": "error",
+	"@typescript-eslint/no-useless-default-assignment": "error",
 	"@typescript-eslint/no-wrapper-object-types": "error",
 	"no-throw-literal": "off",
 	"@typescript-eslint/only-throw-error": "error",
 	"@typescript-eslint/prefer-as-const": "error",
+	"@typescript-eslint/prefer-literal-enum-member": "error",
 	"@typescript-eslint/prefer-namespace-keyword": "error",
 	"prefer-promise-reject-errors": "off",
 	"@typescript-eslint/prefer-promise-reject-errors": "error",
+	"@typescript-eslint/prefer-reduce-type-parameter": "error",
+	"@typescript-eslint/prefer-return-this-type": "error",
+	"@typescript-eslint/related-getter-setter-pairs": "error",
 	"require-await": "off",
 	"@typescript-eslint/require-await": "error",
-	"@typescript-eslint/restrict-plus-operands": "error",
-	"@typescript-eslint/restrict-template-expressions": "error",
+	"@typescript-eslint/restrict-plus-operands": [
+		"error",
+		{
+			allowAny: false,
+			allowBoolean: false,
+			allowNullish: false,
+			allowNumberAndString: false,
+			allowRegExp: false,
+		},
+	],
+	"@typescript-eslint/restrict-template-expressions": [
+		"error",
+		{
+			allowAny: false,
+			allowBoolean: false,
+			allowNever: false,
+			allowNullish: false,
+			allowNumber: false,
+			allowRegExp: false,
+		},
+	],
+	"no-return-await": "off",
+	"@typescript-eslint/return-await": [
+		"error",
+		"error-handling-correctness-only",
+	],
 	"@typescript-eslint/triple-slash-reference": "error",
 	"@typescript-eslint/unbound-method": "error",
+	"@typescript-eslint/unified-signatures": "error",
+	"@typescript-eslint/use-unknown-in-catch-callback-variable": "error",
 };
 
 export default defineConfig(
@@ -172,4 +263,6 @@
 			: {},
 	},
 	frameworks,
+	frameworkRules,
+	{ linterOptions: { reportUnusedDisableDirectives: "error" } },
 );
```

### gersemi

Source: dx. Native file: `.gersemirc`.

```diff
--- a/core/quality/tiers/gersemi/strict.yaml
+++ b/core/quality/tiers/gersemi/strict.yaml
@@ -2,5 +2,5 @@
 line_length: 80
 list_expansion: favour-inlining
 sort_order: case-sensitive
-unsafe: true
-warn_about_unknown_commands: false
+unsafe: false
+warn_about_unknown_commands: true
```

### hlint

Source: dx. Native file: `.hlint.yaml`.

```diff
--- a/core/quality/tiers/hlint/strict.yaml
+++ b/core/quality/tiers/hlint/strict.yaml
@@ -1,6 +1,41 @@
-- ignore: {name: Use camelCase}
-- ignore: {name: Use section}
-- ignore: {name: Use lambda-case}
-- ignore: {name: Use tuple-section}
-- ignore: {name: Redundant bracket}
-- ignore: {name: Move brackets to avoid $}
+- group: {name: extra, enabled: true}
+- group: {name: generalise, enabled: true}
+- group: {name: future, enabled: true}
+- functions:
+    - {name: head, within: []}
+    - {name: tail, within: []}
+    - {name: init, within: []}
+    - {name: last, within: []}
+    - {name: fromJust, within: []}
+    - {name: "!!", within: []}
+    - {name: read, within: []}
+    - {name: error, within: []}
+    - {name: undefined, within: []}
+    - {name: unsafePerformIO, within: []}
+    - {name: unsafeCoerce, within: []}
+    - {name: trace, within: []}
+    - {name: traceShow, within: []}
+    - {name: traceM, within: []}
+    - {name: foldl1, within: []}
+    - {name: foldr1, within: []}
+    - {name: maximum, within: []}
+    - {name: minimum, within: []}
+    - {name: genericIndex, within: []}
+- modules:
+    - {name: Debug.Trace, within: []}
+    - {name: System.IO.Unsafe, within: []}
+    - {name: Unsafe.Coerce, within: []}
+- flags:
+    - default: false
+- error: {name: Use fromMaybe}
+- error: {name: Avoid restricted function}
+- error: {name: Avoid restricted module}
+- error: {name: Avoid restricted extensions}
+- error: {name: Avoid restricted flags}
+- error: {name: Unused LANGUAGE pragma}
+- error: {name: Redundant bracket}
+- error: {name: Redundant $}
+- error: {name: Redundant id}
+- error: {name: Use null}
+- error: {name: Use isNothing}
+- error: {name: Use isJust}
```

### lychee

Source: dx. Native file: `lychee.toml`.

```diff
--- a/core/quality/tiers/lychee/strict.toml
+++ b/core/quality/tiers/lychee/strict.toml
@@ -1,4 +1,4 @@
-# Link checks use lychee's defaults, written down so no other config is read.
-timeout = 20
-max_retries = 3
-max_redirects = 10
+# Fail sooner on slow or redirecting links.
+timeout = 10
+max_retries = 1
+max_redirects = 5
```

### mbake

Source: dx. Native file: `.bake.toml`.

```diff
--- a/core/quality/tiers/mbake/strict.toml
+++ b/core/quality/tiers/mbake/strict.toml
@@ -1,15 +1,15 @@
 [formatter]
 align_variable_assignments = false
-auto_insert_phony_declarations = false
+auto_insert_phony_declarations = true
 ensure_final_newline = true
 fix_missing_recipe_tabs = true
-group_phony_declarations = false
-indent_nested_conditionals = false
+group_phony_declarations = true
+indent_nested_conditionals = true
 max_consecutive_empty_lines = 2
 max_line_length = 120
 normalize_empty_lines = true
 normalize_line_continuations = true
-phony_at_top = false
+phony_at_top = true
 remove_trailing_whitespace = true
 space_after_colon = true
 space_around_assignment = true
```

### mix_format

Source: dx. Native file: `.formatter.exs`.

```diff
--- a/core/quality/tiers/mix_format/strict.exs
+++ b/core/quality/tiers/mix_format/strict.exs
@@ -1,4 +1,4 @@
-# mix format defaults, written down so no other .formatter.exs is read.
+# Shorter lines.
 [
-  line_length: 98
+  line_length: 80
 ]
```

### perltidy

Source: dx. Native file: `.perltidyrc`.

```diff
--- a/core/quality/tiers/perltidy/strict.perltidyrc
+++ b/core/quality/tiers/perltidy/strict.perltidyrc
@@ -1,3 +1,2 @@
-# perltidy defaults, written down so no other profile is read.
---indent-columns=4
---maximum-line-length=80
+# Perl Best Practices layout.
+--perl-best-practices
```

### psscriptanalyzer

Source: dx. Native file: `PSScriptAnalyzerSettings.psd1`.

```diff
--- a/core/quality/tiers/psscriptanalyzer/strict.psd1
+++ b/core/quality/tiers/psscriptanalyzer/strict.psd1
@@ -1,6 +1,8 @@
 @{
     IncludeDefaultRules = $true
     Rules               = @{
+        PSAvoidExclaimOperator     = @{ Enable = $true }
+        PSAvoidUsingWriteHost      = @{ Enable = $true }
         PSUseConsistentIndentation = @{ Enable = $true }
     }
 }
```

### pydoclint

Source: dx. Native file: `*.toml`.

```diff
--- a/core/quality/tiers/pydoclint/strict.toml
+++ b/core/quality/tiers/pydoclint/strict.toml
@@ -1,5 +1,11 @@
-# Numpy-style docstrings. Short docstrings are not checked.
+# Numpy-style docstrings. Every docstring is checked, including class attributes and yields.
 [tool.pydoclint]
 style = "numpy"
-skip-checking-short-docstrings = true
+skip-checking-short-docstrings = false
 check-arg-order = true
+check-class-attributes = true
+check-yield-types = true
+check-style-mismatch = true
+check-arg-defaults = true
+require-return-section-when-returning-nothing = true
+require-yield-section-when-yielding-nothing = true
```

### ruff

Source: dx. Native file: `ruff.toml, .ruff.toml`.

```diff
--- a/core/quality/tiers/ruff/strict.toml
+++ b/core/quality/tiers/ruff/strict.toml
@@ -1,119 +1,27 @@
 [lint]
-select = [
-  "S",
-  "PLE",
-  "PLW",
-  "PT010",
-  "PT011",
-  "PT015",
-  "PT017",
-  "PT025",
-  "PT026",
-  "PT030",
-  "TRY",
-  # syntax errors
-  "E902",
-  # pyflakes
-  "F401",
-  "F402",
-  "F403",
-  "F404",
-  "F405",
-  "F406",
-  "F407",
-  "F501",
-  "F502",
-  "F503",
-  "F504",
-  "F505",
-  "F506",
-  "F507",
-  "F508",
-  "F509",
-  "F521",
-  "F522",
-  "F523",
-  "F524",
-  "F525",
-  "F541",
-  "F601",
-  "F602",
-  "F621",
-  "F622",
-  "F631",
-  "F632",
-  "F633",
-  "F634",
-  "F701",
-  "F702",
-  "F704",
-  "F706",
-  "F707",
-  "F722",
-  "F811",
-  "F821",
-  "F822",
-  "F823",
-  "F841",
-  "F842",
-  "F901",
-  # bugbear
-  "B002",
-  "B003",
-  "B004",
-  "B005",
-  "B006",
-  "B007",
-  "B008",
-  "B009",
-  "B010",
-  "B011",
-  "B012",
-  "B013",
-  "B014",
-  "B015",
-  "B016",
-  "B017",
-  "B018",
-  "B019",
-  "B020",
-  "B021",
-  "B022",
-  "B023",
-  "B024",
-  "B025",
-  "B026",
-  "B027",
-  "B028",
-  "B029",
-  "B030",
-  "B031",
-  "B032",
-  "B033",
-  "B034",
-  "B035",
-  "B039",
-  "B904",
-  "B905",
-  "B911",
-  "B912",
-  # deprecated APIs
-  "UP005",
-  "UP019",
-  "UP026",
-  "UP035",
-  "UP036",
-  # unused
-  "ARG001",
-  "ARG002",
-  "ARG003",
-  "ARG004",
-  "ARG005",
-  "RUF059",
+select = ["ALL"]
+ignore = [
+  "COM812",
+  "COM819",
+  "D203",
+  "D213",
+  "D206",
+  "D300",
+  "INP001",
+  "Q000",
+  "Q001",
+  "Q002",
+  "Q003",
+  "Q004",
+  "S603",
+  "W191",
 ]
-ignore = ["S101", "S603", "TRY003", "TRY300", "TRY301", "TRY400"]
 preview = false
 
 [lint.per-file-ignores]
-"*_test.py" = ["ARG"]
-"test_*.py" = ["ARG"]
+"*_test.py" = ["S101", "ARG"]
+"test_*.py" = ["S101", "ARG"]
+"*.ipynb" = ["T201"]
+
+[lint.flake8-copyright]
+notice-rgx = "Copyright \\d{4} devhusdk"
```

### shfmt

Source: dx. Native file: `.editorconfig`.

```diff
--- a/core/quality/tiers/shfmt/strict.editorconfig
+++ b/core/quality/tiers/shfmt/strict.editorconfig
@@ -1,3 +1,4 @@
-# shfmt defaults, written down so no other .editorconfig is read.
+# Two-space indentation.
 [*]
-indent_style = tab
+indent_style = space
+indent_size = 2
```

### sqlfluff

Source: dx. Native file: `.sqlfluff`.

```diff
--- a/core/quality/tiers/sqlfluff/strict.cfg
+++ b/core/quality/tiers/sqlfluff/strict.cfg
@@ -1,3 +1,3 @@
 # The dialect comes from sql_library, not from this file.
 [sqlfluff]
-rules = layout, ambiguous, references, structure
+rules = all
```

### stylelint

Source: dx. Native file: `.stylelintrc.json, .stylelintrc*, stylelint.config.*`.

```diff
--- a/core/quality/tiers/stylelint/strict.json
+++ b/core/quality/tiers/stylelint/strict.json
@@ -5,8 +5,10 @@
 		"at-rule-descriptor-value-no-unknown": true,
 		"at-rule-no-deprecated": true,
 		"at-rule-no-unknown": true,
+		"at-rule-no-vendor-prefix": true,
 		"at-rule-prelude-no-invalid": [true, { "ignoreAtRules": ["media"] }],
 		"block-no-empty": true,
+		"block-no-redundant-nested-style-rules": true,
 		"color-no-invalid-hex": true,
 		"comment-no-empty": true,
 		"custom-property-no-missing-var-function": true,
@@ -15,15 +17,23 @@
 			true,
 			{ "ignore": ["consecutive-duplicates-with-different-syntaxes"] }
 		],
+		"declaration-block-no-redundant-longhand-properties": true,
 		"declaration-block-no-shorthand-property-overrides": true,
+		"declaration-no-important": true,
 		"declaration-property-value-keyword-no-deprecated": true,
 		"declaration-property-value-no-unknown": true,
 		"font-family-no-duplicate-names": true,
 		"font-family-no-missing-generic-family-keyword": true,
 		"function-calc-no-unspaced-operator": true,
+		"function-linear-gradient-no-nonstandard-direction": true,
+		"function-no-unknown": true,
+		"function-url-no-scheme-relative": true,
 		"keyframe-block-no-duplicate-selectors": true,
 		"keyframe-declaration-no-important": true,
+		"length-zero-no-unit": true,
+		"max-nesting-depth": 2,
 		"media-feature-name-no-unknown": true,
+		"media-feature-name-no-vendor-prefix": true,
 		"media-feature-name-value-no-unknown": true,
 		"media-query-no-invalid": true,
 		"media-type-no-deprecated": true,
@@ -37,6 +47,9 @@
 		"no-invalid-position-at-import-rule": true,
 		"no-invalid-position-declaration": true,
 		"no-irregular-whitespace": true,
+		"no-unknown-animations": true,
+		"no-unknown-custom-media": true,
+		"no-unknown-custom-properties": true,
 		"property-no-deprecated": true,
 		"property-no-unknown": [
 			true,
@@ -45,7 +58,12 @@
 				"ignoreSelectors": [":export", "/^:import/"]
 			}
 		],
+		"property-no-vendor-prefix": true,
 		"selector-anb-no-unmatchable": true,
+		"selector-no-deprecated": true,
+		"selector-no-invalid": true,
+		"selector-no-qualifying-type": true,
+		"selector-no-vendor-prefix": true,
 		"selector-pseudo-class-no-unknown": [
 			true,
 			{
@@ -60,13 +78,15 @@
 		],
 		"selector-pseudo-element-no-unknown": true,
 		"selector-type-no-unknown": [true, { "ignore": ["custom-elements"] }],
+		"shorthand-property-no-redundant-values": true,
 		"string-no-newline": [
 			true,
 			{ "ignore": ["at-rule-preludes", "declaration-values"] }
 		],
 		"syntax-string-no-invalid": true,
 		"unit-no-unknown": true,
-		"value-no-invalid": true
+		"value-no-invalid": true,
+		"value-no-vendor-prefix": true
 	},
 	"overrides": [
 		{ "files": ["*.scss"], "customSyntax": "postcss-scss" },
```

### taplo

Source: dx. Native file: `.taplo.toml`.

Same as the standard tier.

### tombi

Source: dx. Native file: `tombi.toml`.

```diff
--- a/core/quality/tiers/tombi/strict.toml
+++ b/core/quality/tiers/tombi/strict.toml
@@ -8,5 +8,10 @@
 indent-width = 2
 line-width = 80
 
+[lint.rules]
+dotted-keys-out-of-order = "error"
+key-empty = "error"
+tables-out-of-order = "error"
+
 [schema]
 enabled = false
```

### tsc

Source: dx. Native file: `tsconfig.json`.

```diff
--- a/core/quality/tiers/tsconfig/strict.json
+++ b/core/quality/tiers/tsconfig/strict.json
@@ -1,1 +1,11 @@
-{ "compilerOptions": { "strict": true } }
+{
+	"compilerOptions": {
+		"strict": true,
+		"noUncheckedIndexedAccess": true,
+		"exactOptionalPropertyTypes": true,
+		"noFallthroughCasesInSwitch": true,
+		"noImplicitOverride": true,
+		"noUnusedLocals": true,
+		"noUnusedParameters": true
+	}
+}
```

### typos

Source: dx. Native file: `typos.toml`.

```diff
--- a/core/quality/tiers/typos/strict.toml
+++ b/core/quality/tiers/typos/strict.toml
@@ -1,5 +1,21 @@
 [default]
-locale = "en"
+locale = "en-us"
+check-filename = true
+check-file = true
 
 [files]
-extend-exclude = ["*.lock", "*.min.js", "*.svg"]
+ignore-hidden = false
+extend-exclude = [
+  ".git/",
+  "*.lock",
+  "*.min.css",
+  "*.min.js",
+  "*.map",
+  "*.pb.go",
+  "*.svg",
+  "*_pb2.py",
+  "go.sum",
+  "package-lock.json",
+  "pnpm-lock.yaml",
+  "yarn.lock",
+]
```

### yamlfmt

Source: dx. Native file: `.yamlfmt`.

Same as the standard tier.

### yamllint

Source: dx. Native file: `.yamllint`.

```diff
--- a/core/quality/tiers/yamllint/strict.yaml
+++ b/core/quality/tiers/yamllint/strict.yaml
@@ -1,6 +1,28 @@
 rules:
-  anchors: enable
-  key-duplicates: enable
+  anchors:
+    forbid-duplicated-anchors: true
+    forbid-undeclared-aliases: true
+    forbid-unused-anchors: true
+  comments:
+    require-starting-space: true
+  comments-indentation: enable
+  document-start: enable
+  empty-values: enable
+  float-values:
+    forbid-inf: true
+    forbid-nan: true
+    forbid-scientific-notation: true
+    require-numeral-before-decimal: true
+  key-duplicates:
+    forbid-duplicated-merge-keys: true
+  key-ordering: enable
+  new-line-at-end-of-file: enable
+  octal-values:
+    forbid-explicit-octal: true
+    forbid-implicit-octal: true
+  quoted-strings:
+    required: only-when-needed
+  trailing-spaces: enable
   truthy:
     allowed-values: ['true', 'false']
-    check-keys: false
+    check-keys: true
```
