# Standard tiers

This page shows the config each lint and format tool runs with when you opt down to the standard tier.

## Pick the tier

1. Open `dx.toml` at the root of your workspace, the folder that holds `MODULE.bazel`. Create it if it is missing.
2. Set `tier`:

   ```toml
   schema_version = 1
   tier = "standard"
   ```

3. Run `tools/dx config <tool>`, such as `tools/dx config ruff`, to see the files that tool now reads.

Without `dx.toml`, every tool runs at the strict tier. Set `tier = "standard"` to opt down. To give one family, such as `rust`, its own tier, set `tier` under `[families.rust]`. The [config reference](cli/commands/config.md#dxtoml) lists every key.

To change a single setting, edit the tool's own config file at the root of your repo. The [quality page](cli/commands/quality.md) lists the file each tool reads.

## Tools

Each section below shows the full standard config of one tool. Each section names the tool, where its tier config comes from, and the native config file you edit to change it. This page is generated. To refresh it, run `bazel run //docs:update_tiers`.

### biome

Source: dx. Native file: `biome.json`.

```json
{
	"linter": {
		"rules": {
			"preset": "none",
			"a11y": {
				"noAccessKey": "error",
				"noAmbiguousAnchorText": "error",
				"noAriaHiddenOnFocusable": "error",
				"noAriaUnsupportedElements": "error",
				"noAutofocus": "error",
				"noDistractingElements": "error",
				"noHeaderScope": "error",
				"noInteractiveElementToNoninteractiveRole": "error",
				"noLabelWithoutControl": "error",
				"noNoninteractiveElementToInteractiveRole": "error",
				"noNoninteractiveTabindex": "error",
				"noPositiveTabindex": "error",
				"noRedundantAlt": "error",
				"noRedundantRoles": "error",
				"noStaticElementInteractions": "error",
				"noSvgWithoutTitle": "error",
				"useAltText": "error",
				"useAnchorContent": "error",
				"useAriaActivedescendantWithTabindex": "error",
				"useAriaPropsForRole": "error",
				"useAriaPropsSupportedByRole": "error",
				"useButtonType": "error",
				"useFocusableInteractive": "error",
				"useGenericFontNames": "error",
				"useHeadingContent": "error",
				"useHtmlLang": "error",
				"useIframeTitle": "error",
				"useKeyWithClickEvents": "error",
				"useKeyWithMouseEvents": "error",
				"useMediaCaption": "error",
				"useSemanticElements": "error",
				"useValidAnchor": "error",
				"useValidAriaProps": "error",
				"useValidAriaRole": "error",
				"useValidAriaValues": "error",
				"useValidAutocomplete": "error",
				"useValidLang": "error"
			},
			"complexity": {
				"noAdjacentSpacesInRegex": "error",
				"noArguments": "error",
				"noBannedTypes": "error",
				"noCommaOperator": "error",
				"noEmptyTypeParameters": "error",
				"noExtraBooleanCast": "error",
				"noFlatMapIdentity": "error",
				"noImportantStyles": "error",
				"noStaticOnlyClass": "error",
				"noThisInStatic": "error",
				"noUselessCatch": "error",
				"noUselessConstructor": "error",
				"noUselessContinue": "error",
				"noUselessEmptyExport": "error",
				"noUselessEscapeInRegex": "error",
				"noUselessFragments": "error",
				"noUselessLabel": "error",
				"noUselessLoneBlockStatements": "error",
				"noUselessRename": "error",
				"noUselessStringRaw": "error",
				"noUselessSwitchCase": "error",
				"noUselessTernary": "error",
				"noUselessThisAlias": "error",
				"noUselessTypeConstraint": "error",
				"noUselessUndefinedInitialization": "error",
				"useDateNow": "error",
				"useFlatMap": "error",
				"useIndexOf": "error",
				"useOptionalChain": "error",
				"useRegexLiterals": "error",
				"useSimpleNumberKeys": "error"
			},
			"correctness": {
				"noConstAssign": "error",
				"noConstantCondition": "error",
				"noConstantMathMinMaxClamp": "error",
				"noConstructorReturn": "error",
				"noDuplicateArgumentNames": "error",
				"noDuplicateAttributes": "error",
				"noDuplicateEnumValueNames": "error",
				"noDuplicateInputFieldNames": "error",
				"noDuplicateVariableNames": "error",
				"noEmptyCharacterClassInRegex": "error",
				"noEmptyPattern": "error",
				"noGlobalDirnameFilename": "error",
				"noGlobalObjectCalls": "error",
				"noInnerDeclarations": "error",
				"noInvalidBuiltinInstantiation": "error",
				"noInvalidConstructorSuper": "error",
				"noInvalidDirectionInLinearGradient": "error",
				"noInvalidGridAreas": "error",
				"noInvalidPositionAtImportRule": "error",
				"noInvalidUseBeforeDeclaration": "error",
				"noMissingVarFunction": "error",
				"noNonoctalDecimalEscape": "error",
				"noPrecisionLoss": "error",
				"noRenderReturnValue": "error",
				"noSelfAssign": "error",
				"noSetterReturn": "error",
				"noStringCaseMismatch": "error",
				"noSwitchDeclarations": "error",
				"noUnknownFunction": "error",
				"noUnknownMediaFeatureName": "error",
				"noUnknownProperty": "error",
				"noUnknownPseudoClass": "error",
				"noUnknownPseudoElement": "error",
				"noUnknownTypeSelector": "error",
				"noUnknownUnit": "error",
				"noUnmatchableAnbSelector": "error",
				"noUnreachable": "error",
				"noUnreachableSuper": "error",
				"noUnsafeFinally": "error",
				"noUnsafeOptionalChaining": "error",
				"noUnusedFunctionParameters": "error",
				"noUnusedImports": "error",
				"noUnusedInstantiation": "error",
				"noUnusedLabels": "error",
				"noUnusedPrivateClassMembers": "error",
				"noUnusedVariables": "error",
				"noVoidElementsWithChildren": "error",
				"noVoidTypeReturn": "error",
				"useExhaustiveDependencies": "error",
				"useGraphqlNamedOperations": "error",
				"useHookAtTopLevel": "error",
				"useIsNan": "error",
				"useJsxKeyInIterable": "error",
				"useLoneAnonymousOperation": "error",
				"useParseIntRadix": "error",
				"useValidForDirection": "error",
				"useValidTypeof": "error",
				"useYield": "error"
			},
			"performance": {
				"noAccumulatingSpread": "error",
				"noDynamicNamespaceImportAccess": "error"
			},
			"security": {
				"noBlankTarget": "error",
				"noGlobalEval": "error",
				"noScriptUrl": "error"
			},
			"suspicious": {
				"noApproximativeNumericConstant": "error",
				"noAssignInExpressions": "error",
				"noAsyncPromiseExecutor": "error",
				"noBiomeFirstException": "error",
				"noCatchAssign": "error",
				"noClassAssign": "error",
				"noCommentText": "error",
				"noCompareNegZero": "error",
				"noConfusingLabels": "error",
				"noConfusingVoidType": "error",
				"noConstEnum": "error",
				"noConstantBinaryExpressions": "error",
				"noControlCharactersInRegex": "error",
				"noDebugger": "error",
				"noDeprecatedMediaType": "error",
				"noDocumentCookie": "error",
				"noDoubleEquals": "error",
				"noDuplicateAtImportRules": "error",
				"noDuplicateCase": "error",
				"noDuplicateClassMembers": "error",
				"noDuplicateCustomProperties": "error",
				"noDuplicateElseIf": "error",
				"noDuplicateEnumValues": "error",
				"noDuplicateFields": "error",
				"noDuplicateFontNames": "error",
				"noDuplicateJsxProps": "error",
				"noDuplicateObjectKeys": "error",
				"noDuplicateParameters": "error",
				"noDuplicateProperties": "error",
				"noDuplicateSelectorsKeyframeBlock": "error",
				"noDuplicateTestHooks": "error",
				"noDuplicatedSpreadProps": "error",
				"noEmptyBlock": "error",
				"noEmptyInterface": "error",
				"noEqualsToNull": "error",
				"noEvolvingTypes": "error",
				"noExplicitAny": "error",
				"noExtraNonNullAssertion": "error",
				"noFallthroughSwitchClause": "error",
				"noFocusedTests": "error",
				"noFunctionAssign": "error",
				"noGlobalAssign": "error",
				"noGlobalIsFinite": "error",
				"noGlobalIsNan": "error",
				"noImplicitAnyLet": "error",
				"noImportAssign": "error",
				"noImportantInKeyframe": "error",
				"noIrregularWhitespace": "error",
				"noLabelVar": "error",
				"noLeakedRender": "error",
				"noMisleadingCharacterClass": "error",
				"noMisleadingInstantiator": "error",
				"noMisplacedAssertion": "error",
				"noMisrefactoredShorthandAssign": "error",
				"noNonNullAssertedOptionalChain": "error",
				"noOctalEscape": "error",
				"noParametersOnlyUsedInRecursion": "error",
				"noProto": "error",
				"noPrototypeBuiltins": "error",
				"noQuickfixBiome": "error",
				"noRedeclare": "error",
				"noRedundantUseStrict": "error",
				"noReturnAssign": "error",
				"noSelfCompare": "error",
				"noShadowRestrictedNames": "error",
				"noShorthandPropertyOverrides": "error",
				"noSparseArray": "error",
				"noSuspiciousSemicolonInJsx": "error",
				"noTemplateCurlyInString": "error",
				"noThenProperty": "error",
				"noTsIgnore": "error",
				"noUnassignedVariables": "error",
				"noUnknownAtRules": "error",
				"noUnnecessaryConditions": "error",
				"noUnsafeDeclarationMerging": "error",
				"noUnsafeNegation": "error",
				"noUnusedExpressions": "error",
				"noUselessEscapeInString": "error",
				"noUselessRegexBackrefs": "error",
				"noWith": "error",
				"useAdjacentOverloadSignatures": "error",
				"useArraySortCompare": "error",
				"useBiomeIgnoreFolder": "error",
				"useDefaultSwitchClauseLast": "error",
				"useErrorMessage": "error",
				"useGetterReturn": "error",
				"useGoogleFontDisplay": "error",
				"useIsArray": "error",
				"useIterableCallbackReturn": "error",
				"useNamespaceKeyword": "error"
			},
			"nursery": {
				"noFloatingPromises": "error",
				"noImpliedEval": "error",
				"noMisusedPromises": "error",
				"noSelfImport": "error",
				"useAwaitThenable": "error"
			}
		}
	}
}
```

### buf

Source: dx. Native file: `buf.yaml`.

```yaml
version: v2
lint:
  use:
    - STANDARD
breaking:
  use:
    - WIRE_JSON
```

### buildifier

Source: dx. Native file: `.buildifier.json`.

```json
{
	"warnings": "default"
}
```

### checkmake

Source: dx. Native file: `checkmake.ini`.

```ini
[maxbodylength]
disabled=true

[minphony]
disabled=false

[phonydeclared]
disabled=false

[timestampexpanded]
disabled=false

[uniquetargets]
disabled=false
```

### cmakelint

Source: dx. Native file: `.cmakelintrc`.

```cmakelintrc
# gersemi owns layout, so the whitespace and line length checks are off.
filter=-linelength,-whitespace/eol,-whitespace/extra,-whitespace/indent,-whitespace/mismatch,-whitespace/newline,-whitespace/tabs,-convention/filename
```

### dart

Source: dx. Native file: `analysis_options.yaml`.

```yaml
linter:
  rules:
    - avoid_dynamic_calls
    - avoid_empty_else
    - avoid_relative_lib_imports
    - avoid_returning_null_for_void
    - avoid_shadowing_type_parameters
    - avoid_slow_async_io
    - avoid_type_to_string
    - avoid_types_as_parameter_names
    - avoid_void_async
    - avoid_catching_errors
    - await_only_futures
    - cancel_subscriptions
    - cast_nullable_to_non_nullable
    - close_sinks
    - collection_methods_unrelated_type
    - control_flow_in_finally
    - depend_on_referenced_packages
    - discarded_futures
    - empty_catches
    - empty_statements
    - exhaustive_cases
    - hash_and_equals
    - implementation_imports
    - implicit_call_tearoffs
    - invalid_case_patterns
    - invalid_runtime_check_with_js_interop_types
    - literal_only_boolean_expressions
    - no_adjacent_strings_in_list
    - no_duplicate_case_values
    - no_logic_in_create_state
    - noop_primitive_operations
    - null_check_on_nullable_type_parameter
    - null_closures
    - only_throw_errors
    - overridden_fields
    - prefer_typing_uninitialized_variables
    - recursive_getters
    - secure_pubspec_urls
    - test_types_in_equals
    - throw_in_finally
    - type_literal_in_constant_pattern
    - unawaited_futures
    - unnecessary_null_in_if_null_operators
    - unnecessary_statements
    - unrelated_type_equality_checks
    - avoid_web_libraries_in_flutter
    - use_build_context_synchronously
    - use_rethrow_when_possible
    - valid_regexps
    - void_checks
    - prefer_void_to_null
```

### docstrfmt

Source: dx. Native file: `docstrfmt.toml`.

```toml
[tool.docstrfmt]
bullet-list-marker = "-"
format-python-code-blocks = true
indent-width = 3
line-length = 88
```

### eslint

Source: dx. Native file: `eslint.config.mjs, eslint.config.js, eslint.config.cjs, eslint.config.ts, .eslintrc*`.

```mjs
import { defineConfig } from "eslint/config";
import globals from "globals";
import tseslint from "typescript-eslint";
import frameworks from "./frameworks.mjs";

const typed = process.env.DX_ESLINT_TYPED === "1";
const typescriptFiles = ["**/*.ts", "**/*.tsx", "**/*.mts", "**/*.cts"];

// Focused and skipped tests that a runner would silently narrow.
const testOnly = [
	{
		selector:
			"CallExpression[callee.object.name=/^(describe|it|test|suite)$/][callee.property.name=/^(only|skip)$/]",
		message: "Remove .only and .skip before committing; every test runs.",
	},
	{
		selector:
			"CallExpression[callee.name=/^(fdescribe|fit|xdescribe|xit|xtest)$/]", // spellchecker:disable-line
		message:
			"Remove focused and disabled test calls before committing; every test runs.",
	},
];

const core = {
	"constructor-super": "error",
	eqeqeq: ["error", "always"],
	"no-eval": "error",
	"no-implied-eval": "error",
	"no-new-func": "error",
	"no-restricted-syntax": ["error", ...testOnly],
	"no-throw-literal": "error",
	"prefer-promise-reject-errors": "error",
	"for-direction": "error",
	"getter-return": "error",
	"no-async-promise-executor": "error",
	"no-case-declarations": "error",
	"no-class-assign": "error",
	"no-compare-neg-zero": "error",
	"no-cond-assign": "error",
	"no-const-assign": "error",
	"no-constant-binary-expression": "error",
	"no-constant-condition": "error",
	"no-control-regex": "error",
	"no-debugger": "error",
	"no-delete-var": "error",
	"no-dupe-args": "error",
	"no-dupe-class-members": "error",
	"no-dupe-else-if": "error",
	"no-dupe-keys": "error",
	"no-duplicate-case": "error",
	"no-empty": "error",
	"no-empty-character-class": "error",
	"no-empty-pattern": "error",
	"no-empty-static-block": "error",
	"no-ex-assign": "error",
	"no-extra-boolean-cast": "error",
	"no-fallthrough": "error",
	"no-func-assign": "error",
	"no-global-assign": "error",
	"no-import-assign": "error",
	"no-invalid-regexp": "error",
	"no-irregular-whitespace": "error",
	"no-loss-of-precision": "error",
	"no-misleading-character-class": "error",
	"no-new-native-nonconstructor": "error",
	"no-nonoctal-decimal-escape": "error",
	"no-obj-calls": "error",
	"no-octal": "error",
	"no-prototype-builtins": "error",
	"no-redeclare": "error",
	"no-regex-spaces": "error",
	"no-self-assign": "error",
	"no-setter-return": "error",
	"no-shadow-restricted-names": "error",
	"no-sparse-arrays": "error",
	"no-this-before-super": "error",
	"no-unassigned-vars": "error",
	"no-undef": "error",
	"no-unexpected-multiline": "error",
	"no-unreachable": "error",
	"no-unsafe-finally": "error",
	"no-unsafe-negation": "error",
	"no-unsafe-optional-chaining": "error",
	"no-unused-labels": "error",
	"no-unused-private-class-members": "error",
	"no-unused-vars": "error",
	"no-useless-assignment": "error",
	"no-useless-backreference": "error",
	"no-useless-catch": "error",
	"no-useless-escape": "error",
	"no-with": "error",
	"preserve-caught-error": "error",
	"require-yield": "error",
	"use-isnan": "error",
	"valid-typeof": "error",
};

const typescript = {
	"constructor-super": "off",
	"getter-return": "off",
	"no-class-assign": "off",
	"no-const-assign": "off",
	"no-dupe-args": "off",
	"no-dupe-class-members": "off",
	"no-dupe-keys": "off",
	"no-func-assign": "off",
	"no-import-assign": "off",
	"no-new-native-nonconstructor": "off",
	"no-new-symbol": "off",
	"no-obj-calls": "off",
	"no-redeclare": "off",
	"no-setter-return": "off",
	"no-this-before-super": "off",
	"no-undef": "off",
	"no-unreachable": "off",
	"no-unsafe-negation": "off",
	"no-with": "off",
	"prefer-rest-params": "error",
	"prefer-spread": "error",
	"@typescript-eslint/await-thenable": "error",
	"@typescript-eslint/switch-exhaustiveness-check": "error",
	"@typescript-eslint/ban-ts-comment": "error",
	"no-array-constructor": "off",
	"@typescript-eslint/no-array-constructor": "error",
	"@typescript-eslint/no-array-delete": "error",
	"@typescript-eslint/no-base-to-string": "error",
	"@typescript-eslint/no-deprecated": "error",
	"@typescript-eslint/no-duplicate-enum-values": "error",
	"@typescript-eslint/no-duplicate-type-constituents": "error",
	"@typescript-eslint/no-empty-object-type": "error",
	"@typescript-eslint/no-explicit-any": "error",
	"@typescript-eslint/no-extra-non-null-assertion": "error",
	"@typescript-eslint/no-floating-promises": "error",
	"@typescript-eslint/no-for-in-array": "error",
	"no-implied-eval": "off",
	"@typescript-eslint/no-implied-eval": "error",
	"@typescript-eslint/no-misused-new": "error",
	"@typescript-eslint/no-misused-promises": "error",
	"@typescript-eslint/no-misused-spread": "error",
	"@typescript-eslint/no-mixed-enums": "error",
	"@typescript-eslint/no-namespace": "error",
	"@typescript-eslint/no-non-null-asserted-nullish-coalescing": "error",
	"@typescript-eslint/no-non-null-asserted-optional-chain": "error",
	"@typescript-eslint/no-redundant-type-constituents": "error",
	"@typescript-eslint/no-require-imports": "error",
	"@typescript-eslint/no-this-alias": "error",
	"@typescript-eslint/no-unnecessary-type-assertion": "error",
	"@typescript-eslint/no-unnecessary-type-constraint": "error",
	"@typescript-eslint/no-unsafe-argument": "error",
	"@typescript-eslint/no-unsafe-assignment": "error",
	"@typescript-eslint/no-unsafe-call": "error",
	"@typescript-eslint/no-unsafe-declaration-merging": "error",
	"@typescript-eslint/no-unsafe-enum-assignment": "error",
	"@typescript-eslint/no-unsafe-enum-comparison": "error",
	"@typescript-eslint/no-unsafe-function-type": "error",
	"@typescript-eslint/no-unsafe-member-access": "error",
	"@typescript-eslint/no-unsafe-return": "error",
	"@typescript-eslint/no-unsafe-unary-minus": "error",
	"no-unused-expressions": "off",
	"@typescript-eslint/no-unused-expressions": "error",
	"no-unused-vars": "off",
	"@typescript-eslint/no-unused-vars": "error",
	"@typescript-eslint/no-useless-default-assignment": "error",
	"@typescript-eslint/no-wrapper-object-types": "error",
	"no-throw-literal": "off",
	"@typescript-eslint/only-throw-error": "error",
	"@typescript-eslint/prefer-as-const": "error",
	"@typescript-eslint/prefer-namespace-keyword": "error",
	"prefer-promise-reject-errors": "off",
	"@typescript-eslint/prefer-promise-reject-errors": "error",
	"@typescript-eslint/related-getter-setter-pairs": "error",
	"require-await": "off",
	"@typescript-eslint/require-await": "error",
	"@typescript-eslint/restrict-plus-operands": "error",
	"@typescript-eslint/restrict-template-expressions": "error",
	"no-return-await": "off",
	"@typescript-eslint/return-await": [
		"error",
		"error-handling-correctness-only",
	],
	"@typescript-eslint/triple-slash-reference": "error",
	"@typescript-eslint/unbound-method": "error",
	"@typescript-eslint/use-unknown-in-catch-callback-variable": "error",
};

export default defineConfig(
	{ languageOptions: { globals: { ...globals.browser, ...globals.node } } },
	{
		files: ["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs", ...typescriptFiles],
		rules: core,
	},
	{
		files: typescriptFiles,
		extends: [
			tseslint.configs.base,
			{ rules: typescript },
			...(typed ? [] : [tseslint.configs.disableTypeChecked]),
		],
		languageOptions: typed
			? {
					parserOptions: {
						projectService: true,
						tsconfigRootDir: process.cwd(),
					},
				}
			: {},
	},
	frameworks,
	{ linterOptions: { reportUnusedDisableDirectives: "error" } },
);
```

### gersemi

Source: dx. Native file: `.gersemirc`.

```yaml
indent: 4
line_length: 80
list_expansion: favour-inlining
sort_order: case-sensitive
unsafe: true
warn_about_unknown_commands: false
```

### hlint

Source: dx. Native file: `.hlint.yaml`.

```yaml
- ignore: {}
- functions:
    - {name: head, within: []}
    - {name: tail, within: []}
    - {name: init, within: []}
    - {name: last, within: []}
    - {name: fromJust, within: []}
    - {name: "!!", within: []}
    - {name: read, within: []}
    - {name: undefined, within: []}
    - {name: unsafePerformIO, within: []}
    - {name: unsafeCoerce, within: []}
    - {name: foldl1, within: []}
    - {name: foldr1, within: []}
    - {name: maximum, within: []}
    - {name: minimum, within: []}
    - {name: genericIndex, within: []}
    - {name: trace, within: []}
    - {name: traceShow, within: []}
    - {name: traceM, within: []}
- modules:
    - {name: Debug.Trace, within: []}
    - {name: System.IO.Unsafe, within: []}
    - {name: Unsafe.Coerce, within: []}
- error: {name: Avoid restricted function}
- error: {name: Avoid restricted module}
- error: {name: Missing NOINLINE pragma}
- error: {name: Take on a non-positive}
- error: {name: Drop on a non-positive}
- error: {name: Length always non-negative}
- error: {name: Use nestedAtomically}
- error: {name: Use nonTermination}
- error: {name: "Using <$> on tuple"}
- error: {name: "Using <&> on tuple"}
- error: {name: Using all on tuple}
- error: {name: Using and on tuple}
- error: {name: Using any on tuple}
- error: {name: Using concat on tuple}
- error: {name: Using concatMap on tuple}
- error: {name: Using elem on tuple}
- error: {name: Using fmap on tuple}
- error: {name: Using fold on tuple}
- error: {name: Using foldMap on tuple}
- error: {name: Using foldl on tuple}
- error: {name: "Using foldl' on tuple"}
- error: {name: Using foldl1 on tuple}
- error: {name: Using foldr on tuple}
- error: {name: "Using foldr' on tuple"}
- error: {name: Using foldr1 on tuple}
- error: {name: Using length on tuple}
- error: {name: Using maximum on tuple}
- error: {name: Using minimum on tuple}
- error: {name: Using notElem on tuple}
- error: {name: Using null on tuple}
- error: {name: Using or on tuple}
- error: {name: Using product on tuple}
- error: {name: Using sum on tuple}
- error: {name: Using toList on tuple}
```

### lychee

Source: dx. Native file: `lychee.toml`.

```toml
# Link checks use lychee's defaults, written down so no other config is read.
timeout = 20
max_retries = 3
max_redirects = 10
```

### mbake

Source: dx. Native file: `.bake.toml`.

```toml
[formatter]
align_variable_assignments = false
auto_insert_phony_declarations = false
ensure_final_newline = true
fix_missing_recipe_tabs = true
group_phony_declarations = false
indent_nested_conditionals = false
max_consecutive_empty_lines = 2
max_line_length = 120
normalize_empty_lines = true
normalize_line_continuations = true
phony_at_top = false
remove_trailing_whitespace = true
space_after_colon = true
space_around_assignment = true
space_before_colon = false
tab_width = 2
```

### mix_format

Source: dx. Native file: `.formatter.exs`.

```exs
# mix format defaults, written down so no other .formatter.exs is read.
[
  line_length: 98
]
```

### perltidy

Source: dx. Native file: `.perltidyrc`.

```perltidyrc
# perltidy defaults, written down so no other profile is read.
--indent-columns=4
--maximum-line-length=80
```

### psscriptanalyzer

Source: dx. Native file: `PSScriptAnalyzerSettings.psd1`.

```psd1
@{
    IncludeDefaultRules = $true
    Rules               = @{
        PSUseConsistentIndentation = @{ Enable = $true }
    }
}
```

### pydoclint

Source: dx. Native file: `*.toml`.

```toml
# Numpy-style docstrings. Short docstrings are not checked.
[tool.pydoclint]
style = "numpy"
skip-checking-short-docstrings = true
check-arg-order = true
```

### ruff

Source: dx. Native file: `ruff.toml, .ruff.toml`.

```toml
[lint]
select = [
  "S",
  "PLE",
  "PLW0120",
  "PLW0127",
  "PLW0128",
  "PLW0129",
  "PLW0131",
  "PLW0133",
  "PLW0177",
  "PLW0245",
  "PLW0406",
  "PLW0602",
  "PLW0642",
  "PLW0711",
  "PLW1501",
  "PLW1507",
  "PLW1508",
  "PLW1509",
  "PLW1510",
  "PLW1641",
  "PLW2101",
  "PT010",
  "PT011",
  "PT015",
  "PT017",
  "PT025",
  "PT026",
  "PT030",
  # syntax errors
  "E902",
  # pyflakes
  "F401",
  "F402",
  "F403",
  "F404",
  "F405",
  "F406",
  "F407",
  "F501",
  "F502",
  "F503",
  "F504",
  "F505",
  "F506",
  "F507",
  "F508",
  "F509",
  "F521",
  "F522",
  "F523",
  "F524",
  "F525",
  "F601",
  "F602",
  "F621",
  "F622",
  "F631",
  "F632",
  "F633",
  "F634",
  "F701",
  "F702",
  "F704",
  "F706",
  "F707",
  "F722",
  "F811",
  "F821",
  "F822",
  "F823",
  "F841",
  "F842",
  "F901",
  # bugbear
  "B002",
  "B003",
  "B004",
  "B005",
  "B006",
  "B008",
  "B012",
  "B014",
  "B015",
  "B016",
  "B017",
  "B018",
  "B019",
  "B020",
  "B021",
  "B022",
  "B023",
  "B025",
  "B026",
  "B029",
  "B030",
  "B031",
  "B032",
  "B033",
  "B034",
  "B035",
  "B039",
  # deprecated APIs
  "UP005",
]
ignore = ["S101", "S603"]
preview = false
```

### shfmt

Source: dx. Native file: `.editorconfig`.

```editorconfig
# shfmt defaults, written down so no other .editorconfig is read.
[*]
indent_style = tab
```

### sqlfluff

Source: dx. Native file: `.sqlfluff`.

```cfg
# The dialect comes from sql_library, not from this file.
[sqlfluff]
rules = layout, ambiguous, references, structure
```

### stylelint

Source: dx. Native file: `.stylelintrc.json, .stylelintrc*, stylelint.config.*`.

```json
{
	"rules": {
		"annotation-no-unknown": true,
		"at-rule-descriptor-no-unknown": true,
		"at-rule-descriptor-value-no-unknown": true,
		"at-rule-no-deprecated": true,
		"at-rule-no-unknown": true,
		"at-rule-prelude-no-invalid": [true, { "ignoreAtRules": ["media"] }],
		"block-no-empty": true,
		"color-no-invalid-hex": true,
		"comment-no-empty": true,
		"custom-property-no-missing-var-function": true,
		"declaration-block-no-duplicate-custom-properties": true,
		"declaration-block-no-duplicate-properties": [
			true,
			{ "ignore": ["consecutive-duplicates-with-different-syntaxes"] }
		],
		"declaration-block-no-shorthand-property-overrides": true,
		"declaration-property-value-keyword-no-deprecated": true,
		"declaration-property-value-no-unknown": true,
		"font-family-no-duplicate-names": true,
		"font-family-no-missing-generic-family-keyword": true,
		"function-calc-no-unspaced-operator": true,
		"keyframe-block-no-duplicate-selectors": true,
		"keyframe-declaration-no-important": true,
		"media-feature-name-no-unknown": true,
		"media-feature-name-value-no-unknown": true,
		"media-query-no-invalid": true,
		"media-type-no-deprecated": true,
		"named-grid-areas-no-invalid": true,
		"nesting-selector-no-missing-scoping-root": true,
		"no-descending-specificity": true,
		"no-duplicate-at-import-rules": true,
		"no-duplicate-selectors": true,
		"no-empty-source": true,
		"no-invalid-double-slash-comments": true,
		"no-invalid-position-at-import-rule": true,
		"no-invalid-position-declaration": true,
		"no-irregular-whitespace": true,
		"property-no-deprecated": true,
		"property-no-unknown": [
			true,
			{
				"ignoreProperties": ["composes", "compose-with"],
				"ignoreSelectors": [":export", "/^:import/"]
			}
		],
		"selector-anb-no-unmatchable": true,
		"selector-pseudo-class-no-unknown": [
			true,
			{
				"ignorePseudoClasses": [
					"export",
					"import",
					"global",
					"local",
					"external"
				]
			}
		],
		"selector-pseudo-element-no-unknown": true,
		"selector-type-no-unknown": [true, { "ignore": ["custom-elements"] }],
		"string-no-newline": [
			true,
			{ "ignore": ["at-rule-preludes", "declaration-values"] }
		],
		"syntax-string-no-invalid": true,
		"unit-no-unknown": true,
		"value-no-invalid": true
	},
	"overrides": [
		{ "files": ["*.scss"], "customSyntax": "postcss-scss" },
		{ "files": ["*.less"], "customSyntax": "postcss-less" }
	]
}
```

### taplo

Source: dx. Native file: `.taplo.toml`.

```toml
[formatting]
column_width = 80
indent_string = "  "
reorder_keys = false
```

### tombi

Source: dx. Native file: `tombi.toml`.

```toml
[extensions."tombi-toml/cargo"]
enabled = false

[extensions."tombi-toml/pyproject"]
enabled = false

[format.rules]
indent-width = 2
line-width = 80

[schema]
enabled = false
```

### tsc

Source: dx. Native file: `tsconfig.json`.

```json
{
	"compilerOptions": {
		"strict": true,
		"noUncheckedIndexedAccess": true,
		"exactOptionalPropertyTypes": true,
		"noFallthroughCasesInSwitch": true,
		"noImplicitReturns": true
	}
}
```

### typos

Source: dx. Native file: `typos.toml`.

```toml
[default]
locale = "en"

[files]
extend-exclude = ["*.lock", "*.min.js", "*.svg"]
```

### yamlfmt

Source: dx. Native file: `.yamlfmt`.

```yaml
line_ending: lf
formatter:
  type: basic
  indent: 2
  retain_line_breaks: false
```

### yamllint

Source: dx. Native file: `.yamllint`.

```yaml
rules:
  anchors: enable
  key-duplicates: enable
  truthy:
    allowed-values: ['true', 'false']
    check-keys: false
```
