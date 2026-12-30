import { createRequire } from "node:module";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import astro from "eslint-plugin-astro";
import svelte from "eslint-plugin-svelte";
import vue from "eslint-plugin-vue";
import { defineConfig } from "eslint/config";
import globals from "globals";
import tseslint from "typescript-eslint";

const require = createRequire(import.meta.url);
const loadOnFirstUse = (name) =>
	require(fileURLToPath(import.meta.resolve(name)));

const mdxPreset = () => loadOnFirstUse("eslint-plugin-mdx").flat;

const tsconfig = process.env.DX_ESLINT_TSCONFIG;
const typescriptFiles = ["**/*.ts", "**/*.tsx", "**/*.mts", "**/*.cts"];

const hasStrictNullChecks = () => {
	const ts = createRequire(import.meta.resolve("typescript-eslint"))(
		"typescript",
	);
	// Why: typescript remembers the first working directory of the process, and one process lints many folders.
	const options = ts.getParsedCommandLineOfConfigFile(
		resolve(tsconfig),
		{},
		{ ...ts.sys, onUnRecoverableConfigFileDiagnostic: () => undefined },
	)?.options;
	return options?.strictNullChecks ?? options?.strict ?? true;
};

// Why: without strictNullChecks these rules report the tsconfig in every file and check nothing.
const looseNullRules = {
	"@typescript-eslint/no-unnecessary-boolean-literal-compare": "off",
	"@typescript-eslint/no-unnecessary-condition": "off",
	"@typescript-eslint/no-useless-default-assignment": "off",
	"@typescript-eslint/prefer-nullish-coalescing": "off",
};

// Focused and skipped tests that a runner would silently narrow.
const testOnly = [
	{
		selector:
			"CallExpression[callee.object.name=/^(describe|it|test|suite)$/][callee.property.name=/^(only|skip)$/]",
		message: "Remove .only and .skip before committing; every test runs.",
	},
	{
		selector:
			"CallExpression[callee.name=/^(fdescribe|fit|xdescribe|xit|xtest)$/]",
		message:
			"Remove focused and disabled test calls before committing; every test runs.",
	},
];

const core = {
	"no-eval": "error",
	"no-implied-eval": "error",
	"no-new-func": "error",
	"no-restricted-syntax": ["error", ...testOnly],
	"prefer-promise-reject-errors": "error",
	"require-atomic-updates": "error",
	"require-await": "error",
	"no-labels": "error",
	"no-script-url": "error",
	"no-extend-native": "error",
	"no-extra-bind": "error",
	"no-iterator": "error",
	"no-caller": "error",
	"no-use-before-define": [
		"error",
		{ classes: false, functions: false, variables: false },
	],
	"no-delete-var": "error",
	"no-invalid-regexp": "error",
	"no-irregular-whitespace": "error",
	"no-octal": "error",
	"no-this-before-super": "error",
	"no-unexpected-multiline": "error",
	"no-useless-assignment": "error",
	"preserve-caught-error": "error",
};

const typescript = {
	"@typescript-eslint/await-thenable": "error",
	"no-use-before-define": "off",
	"@typescript-eslint/no-use-before-define": [
		"error",
		{ classes: false, functions: false, typedefs: false, variables: false },
	],
	"@typescript-eslint/prefer-nullish-coalescing": "error",
	"@typescript-eslint/class-literal-property-style": "error",
	"@typescript-eslint/consistent-generic-constructors": "error",
	"@typescript-eslint/consistent-indexed-object-style": "error",
	"@typescript-eslint/consistent-type-assertions": "error",
	"@typescript-eslint/no-inferrable-types": "error",
	"@typescript-eslint/prefer-find": "error",
	"@typescript-eslint/prefer-function-type": "error",
	"@typescript-eslint/prefer-includes": "error",
	"@typescript-eslint/prefer-regexp-exec": "error",
	"@typescript-eslint/prefer-string-starts-ends-with": "error",
	"@typescript-eslint/require-array-sort-compare": "error",
	"@typescript-eslint/no-unnecessary-qualifier": "error",
	"@typescript-eslint/no-unnecessary-parameter-property-assignment": "error",
	"@typescript-eslint/no-confusing-non-null-assertion": "error",
	"@typescript-eslint/adjacent-overload-signatures": "error",
	"@typescript-eslint/no-import-type-side-effects": "error",
	"@typescript-eslint/switch-exhaustiveness-check": [
		"error",
		{ requireDefaultForNonUnion: true },
	],
	"@typescript-eslint/ban-ts-comment": [
		"error",
		{
			minimumDescriptionLength: 10,
		},
	],
	"@typescript-eslint/no-array-delete": "error",
	"@typescript-eslint/no-base-to-string": "error",
	"@typescript-eslint/no-confusing-void-expression": [
		"error",
		{ ignoreArrowShorthand: true, ignoreVoidReturningFunctions: true },
	],
	"@typescript-eslint/no-deprecated": "error",
	"@typescript-eslint/no-duplicate-type-constituents": "error",
	"@typescript-eslint/no-dynamic-delete": "error",
	"@typescript-eslint/no-empty-object-type": "error",
	"@typescript-eslint/no-extraneous-class": "error",
	"@typescript-eslint/no-floating-promises": [
		"error",
		{
			allowForKnownSafeCalls: [
				{
					from: "package",
					name: ["describe", "it", "suite", "test"],
					package: "node:test",
				},
			],
		},
	],
	"@typescript-eslint/no-generated-empty-object-type": "error",
	"no-implied-eval": "off",
	"@typescript-eslint/no-implied-eval": "error",
	"@typescript-eslint/no-meaningless-void-operator": "error",
	"@typescript-eslint/no-misused-promises": "error",
	"@typescript-eslint/no-misused-spread": "error",
	"@typescript-eslint/no-mixed-enums": "error",
	"@typescript-eslint/no-non-null-asserted-nullish-coalescing": "error",
	"@typescript-eslint/no-redundant-type-constituents": "error",
	"@typescript-eslint/no-this-alias": "error",
	"@typescript-eslint/no-unnecessary-boolean-literal-compare": "error",
	"@typescript-eslint/no-unnecessary-condition": "error",
	"@typescript-eslint/no-unnecessary-template-expression": "error",
	"@typescript-eslint/no-unnecessary-type-arguments": "error",
	"@typescript-eslint/no-unnecessary-type-assertion": "error",
	"@typescript-eslint/no-unnecessary-type-conversion": "error",
	"@typescript-eslint/no-unnecessary-type-parameters": "error",
	"@typescript-eslint/no-unsafe-argument": "error",
	"@typescript-eslint/no-unsafe-assignment": "error",
	"@typescript-eslint/no-unsafe-call": "error",
	"@typescript-eslint/no-unsafe-enum-assignment": "error",
	"@typescript-eslint/no-unsafe-enum-comparison": "error",
	"@typescript-eslint/no-unsafe-member-access": "error",
	"@typescript-eslint/no-unsafe-return": "error",
	"@typescript-eslint/no-unsafe-unary-minus": "error",
	"@typescript-eslint/no-unused-expressions": "error",
	"@typescript-eslint/no-useless-default-assignment": "error",
	"@typescript-eslint/only-throw-error": "error",
	"@typescript-eslint/prefer-literal-enum-member": "error",
	"prefer-promise-reject-errors": "off",
	"@typescript-eslint/prefer-promise-reject-errors": "error",
	"@typescript-eslint/prefer-return-this-type": "error",
	"@typescript-eslint/related-getter-setter-pairs": "error",
	"require-await": "off",
	"@typescript-eslint/require-await": "error",
	"@typescript-eslint/restrict-plus-operands": [
		"error",
		{
			allowAny: false,
			allowBoolean: false,
			allowNullish: false,
			allowNumberAndString: false,
			allowRegExp: false,
		},
	],
	"@typescript-eslint/restrict-template-expressions": [
		"error",
		{
			allowAny: false,
			allowBoolean: false,
			allowNever: false,
			allowNullish: false,
			allowNumber: true,
			allowRegExp: false,
		},
	],
	"@typescript-eslint/return-await": [
		"error",
		"error-handling-correctness-only",
	],
	"@typescript-eslint/triple-slash-reference": "error",
	"@typescript-eslint/unbound-method": "error",
	"@typescript-eslint/unified-signatures": "error",
	"@typescript-eslint/use-unknown-in-catch-callback-variable": "error",
};

// Why: Biome reports these in script files but reads no Astro, MDX, Svelte or Vue file.
const biomeCore = {
	"constructor-super": "error",
	curly: "error",
	eqeqeq: ["error", "always"],
	"no-alert": "error",
	"no-await-in-loop": "error",
	"no-console": "error",
	"no-var": "error",
	"prefer-const": "error",
	"no-else-return": "error",
	"no-lonely-if": "error",
	"no-nested-ternary": "error",
	"no-negated-condition": "error",
	"prefer-template": "error",
	"object-shorthand": "error",
	"prefer-arrow-callback": "error",
	"prefer-object-spread": "error",
	"no-useless-return": "error",
	"no-useless-computed-key": "error",
	"no-useless-concat": "error",
	"no-useless-rename": "error",
	"no-multi-assign": "error",
	"no-unneeded-ternary": "error",
	"no-lone-blocks": "error",
	"no-new-wrappers": "error",
	"no-new": "error",
	"no-proto": "error",
	"no-return-assign": "error",
	"no-sequences": "error",
	"no-bitwise": "error",
	"no-plusplus": "error",
	radix: "error",
	yoda: "error",
	"prefer-exponentiation-operator": "error",
	"no-multi-str": "error",
	"no-octal-escape": "error",
	"no-label-var": "error",
	"no-undef-init": "error",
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
	"no-dupe-args": "error",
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
	"no-loss-of-precision": "error",
	"no-misleading-character-class": "error",
	"no-new-native-nonconstructor": "error",
	"no-nonoctal-decimal-escape": "error",
	"no-obj-calls": "error",
	"no-prototype-builtins": "error",
	"no-regex-spaces": "error",
	"no-self-assign": "error",
	"no-setter-return": "error",
	"no-shadow-restricted-names": "error",
	"no-sparse-arrays": "error",
	"no-unassigned-vars": "error",
	"no-unreachable": "error",
	"no-unsafe-finally": "error",
	"no-unsafe-negation": "error",
	"no-unsafe-optional-chaining": "error",
	"no-unused-labels": "error",
	"no-unused-private-class-members": "error",
	"no-useless-backreference": "error",
	"no-useless-catch": "error",
	"no-useless-escape": "error",
	"no-with": "error",
	"require-yield": "error",
	"use-isnan": "error",
	"valid-typeof": "error",
};

const biomeJavascript = {
	"no-throw-literal": "error",
	"no-shadow": "error",
	"no-loop-func": "error",
	"default-param-last": "error",
	"dot-notation": "error",
	"class-methods-use-this": "error",
	"max-params": "error",
	"no-empty-function": "error",
	"prefer-destructuring": "error",
	"no-magic-numbers": "error",
	"no-dupe-class-members": "error",
	"no-redeclare": "error",
	"no-undef": "error",
	"no-unused-vars": "error",
};

const biomeTypescript = {
	"@typescript-eslint/no-dupe-class-members": "error",
	"prefer-rest-params": "error",
	"prefer-spread": "error",
	"@typescript-eslint/no-shadow": "error",
	"@typescript-eslint/no-loop-func": "error",
	"@typescript-eslint/default-param-last": "error",
	"@typescript-eslint/dot-notation": "error",
	"@typescript-eslint/class-methods-use-this": "error",
	"@typescript-eslint/max-params": "error",
	"@typescript-eslint/no-empty-function": "error",
	"@typescript-eslint/prefer-destructuring": "error",
	"@typescript-eslint/no-magic-numbers": "error",
	"@typescript-eslint/naming-convention": [
		"error",
		{
			selector: "default",
			format: ["camelCase"],
			leadingUnderscore: "allow",
			trailingUnderscore: "allow",
		},
		{
			selector: ["import", "parameter"],
			format: ["camelCase", "PascalCase"],
			leadingUnderscore: "allow",
			trailingUnderscore: "allow",
		},
		{
			selector: ["variable", "function"],
			format: ["camelCase", "PascalCase", "UPPER_CASE"],
			leadingUnderscore: "allow",
			trailingUnderscore: "allow",
		},
		{ selector: ["typeLike", "enumMember"], format: ["PascalCase"] },
		{ selector: ["objectLiteralProperty", "typeProperty"], format: null },
	],
	"@typescript-eslint/prefer-readonly": "error",
	"@typescript-eslint/array-type": "error",
	"@typescript-eslint/consistent-type-definitions": "error",
	"@typescript-eslint/consistent-type-exports": "error",
	"@typescript-eslint/explicit-member-accessibility": "error",
	"@typescript-eslint/method-signature-style": "error",
	"@typescript-eslint/no-useless-empty-export": "error",
	"@typescript-eslint/parameter-properties": "error",
	"@typescript-eslint/prefer-enum-initializers": "error",
	"@typescript-eslint/prefer-for-of": "error",
	"@typescript-eslint/prefer-optional-chain": "error",
	"@typescript-eslint/consistent-type-imports": "error",
	"@typescript-eslint/no-array-constructor": "error",
	"@typescript-eslint/no-duplicate-enum-values": "error",
	"@typescript-eslint/no-explicit-any": "error",
	"@typescript-eslint/no-extra-non-null-assertion": "error",
	"@typescript-eslint/no-for-in-array": "error",
	"@typescript-eslint/no-misused-new": "error",
	"@typescript-eslint/no-namespace": "error",
	"@typescript-eslint/no-non-null-asserted-optional-chain": "error",
	"@typescript-eslint/no-non-null-assertion": "error",
	"@typescript-eslint/no-require-imports": "error",
	"@typescript-eslint/no-unnecessary-type-constraint": "error",
	"@typescript-eslint/no-unsafe-declaration-merging": "error",
	"@typescript-eslint/no-unsafe-function-type": "error",
	"@typescript-eslint/no-unused-vars": "error",
	"@typescript-eslint/no-useless-constructor": "error",
	"@typescript-eslint/no-wrapper-object-types": "error",
	"@typescript-eslint/prefer-as-const": "error",
	"@typescript-eslint/prefer-namespace-keyword": "error",
	"@typescript-eslint/prefer-reduce-type-parameter": "error",
};

const biomeReact = {
	"@eslint-react/dom-no-dangerously-set-innerhtml": "error",
	"@eslint-react/dom-no-dangerously-set-innerhtml-with-children": "error",
	"@eslint-react/dom-no-render-return-value": "error",
	"@eslint-react/dom-no-script-url": "error",
	"@eslint-react/dom-no-void-elements-with-children": "error",
	"@eslint-react/jsx-no-children-prop": "error",
	"@eslint-react/jsx-no-children-prop-with-children": "error",
	"@eslint-react/jsx-no-comment-textnodes": "error",
	"@eslint-react/jsx-no-leaked-dollar": "error",
	"@eslint-react/jsx-no-namespace": "error",
	"@eslint-react/no-array-index-key": "error",
	"@eslint-react/no-forward-ref": "error",
	"@eslint-react/no-missing-key": "error",
	"@eslint-react/no-nested-component-definitions": "error",
	"@eslint-react/rsc-function-definition": "error",
	"react-hooks/exhaustive-deps": "error",
	"react-hooks/rules-of-hooks": "error",
	"@eslint-react/no-class-component": "error",
	"@eslint-react/dom-no-missing-button-type": "error",
	"@eslint-react/dom-no-missing-iframe-sandbox": "error",
	"@eslint-react/dom-no-unsafe-target-blank": "error",
};

const biomeFramework = {
	"svelte/no-inner-declarations": "error",
	"vue/no-ref-as-operand": "error",
};

const blocks = (extensions) => [`**/*.{astro,mdx}/*.{${extensions}}`];

const blockRules = [
	{
		files: [
			"**/*.{astro,mdx,svelte,vue}",
			...blocks("js,jsx,mjs,cjs,ts,tsx,mts,cts"),
		],
		rules: biomeFramework,
	},
	{ files: ["**/*.{astro,mdx,svelte,vue}"], rules: biomeCore },
	{
		files: ["**/*.svelte"],
		rules: { "prefer-const": "off", "svelte/prefer-const": "error" },
	},
	{ files: blocks("js,jsx,mjs,cjs,ts,tsx,mts,cts"), rules: biomeCore },
	{ files: blocks("js,jsx,mjs,cjs"), rules: biomeJavascript },
	{ files: blocks("ts,tsx,mts,cts"), rules: biomeTypescript },
	{ files: blocks("jsx,tsx"), rules: biomeReact },
];

const astroRules = [
	...astro.configs.base,
	{
		rules: {
			"astro/missing-client-only-directive-value": "error",
			"astro/no-conflict-set-directives": "error",
			"astro/no-deprecated-astro-canonicalurl": "error",
			"astro/no-deprecated-astro-fetchcontent": "error",
			"astro/no-deprecated-astro-resolve": "error",
			"astro/no-deprecated-getentrybyslug": "error",
			"astro/no-exports-from-components": "error",
			"astro/no-prerender-export-outside-pages": "error",
			"astro/no-unused-define-vars-in-style": "error",
		},
	},
	{
		files: ["**/*.astro"],
		languageOptions: { parserOptions: { parser: "@typescript-eslint/parser" } },
	},
	{
		files: ["**/*.astro"],
		plugins: { "@typescript-eslint": tseslint.plugin },
		rules: {
			"no-unused-vars": "off",
			"@typescript-eslint/no-unused-vars": "error",
		},
	},
];

const astroStrict = [
	{
		files: ["**/*.astro"],
		rules: {
			"astro/no-set-html-directive": "error",
			"astro/no-set-text-directive": "error",
			"astro/no-unsafe-inline-scripts": "error",
			"astro/no-unused-css-selector": "error",
			"astro/prefer-class-list-directive": "error",
			"astro/prefer-object-class-list": "error",
			"astro/prefer-split-class-list": "error",
			"astro/sort-attributes": "error",
		},
	},
];

const mdxFiles = ["**/*.mdx"];

const mdxRules = [
	{
		files: mdxFiles,
		get plugins() {
			return mdxPreset().plugins;
		},
		get processor() {
			return mdxPreset().processor;
		},
		get languageOptions() {
			const { languageOptions } = mdxPreset();
			return {
				...languageOptions,
				parserOptions: {
					...languageOptions.parserOptions,
					ignoreRemarkConfig: true,
				},
			};
		},
		rules: { "no-unused-expressions": "error" },
	},
];

const mdxStrict = [
	{
		files: mdxFiles,
		rules: { "no-unused-vars": "error" },
	},
];

const reactFiles = ["**/*.jsx", "**/*.tsx"];

const reactRules = [
	{
		files: reactFiles,
		get plugins() {
			const { default: react } = loadOnFirstUse("@eslint-react/eslint-plugin");
			return { "@eslint-react": react };
		},
		languageOptions: { parserOptions: { ecmaFeatures: { jsx: true } } },
		rules: {
			"@eslint-react/dom-no-find-dom-node": "error",
			"@eslint-react/dom-no-flush-sync": "error",
			"@eslint-react/dom-no-hydrate": "error",
			"@eslint-react/dom-no-render": "error",
			"@eslint-react/dom-no-unsafe-iframe-sandbox": "error",
			"@eslint-react/dom-no-use-form-state": "error",
			"@eslint-react/jsx-no-key-after-spread": "error",
			"@eslint-react/jsx-no-leaked-semicolon": "error",
			"@eslint-react/no-access-state-in-setstate": "error",
			"@eslint-react/no-children-count": "error",
			"@eslint-react/no-children-for-each": "error",
			"@eslint-react/no-children-map": "error",
			"@eslint-react/no-children-only": "error",
			"@eslint-react/no-children-to-array": "error",
			"@eslint-react/no-clone-element": "error",
			"@eslint-react/no-component-will-mount": "error",
			"@eslint-react/no-component-will-receive-props": "error",
			"@eslint-react/no-component-will-update": "error",
			"@eslint-react/no-context-provider": "error",
			"@eslint-react/no-create-ref": "error",
			"@eslint-react/no-direct-mutation-state": "error",
			"@eslint-react/no-nested-lazy-component-declarations": "error",
			"@eslint-react/no-set-state-in-component-did-mount": "error",
			"@eslint-react/no-set-state-in-component-did-update": "error",
			"@eslint-react/no-set-state-in-component-will-update": "error",
			"@eslint-react/no-unnecessary-use-prefix": "error",
			"@eslint-react/no-unsafe-component-will-mount": "error",
			"@eslint-react/no-unsafe-component-will-receive-props": "error",
			"@eslint-react/no-unsafe-component-will-update": "error",
			"@eslint-react/no-unused-class-component-members": "error",
			"@eslint-react/no-use-context": "error",
			"@eslint-react/web-api-no-leaked-event-listener": "error",
			"@eslint-react/web-api-no-leaked-fetch": "error",
			"@eslint-react/web-api-no-leaked-intersection-observer": "error",
			"@eslint-react/web-api-no-leaked-interval": "error",
			"@eslint-react/web-api-no-leaked-resize-observer": "error",
			"@eslint-react/web-api-no-leaked-timeout": "error",
		},
	},
	{
		files: reactFiles,
		get plugins() {
			return { "react-hooks": loadOnFirstUse("eslint-plugin-react-hooks") };
		},
		rules: {
			"react-hooks/config": "error",
			"react-hooks/error-boundaries": "error",
			"react-hooks/gating": "error",
			"react-hooks/globals": "error",
			"react-hooks/immutability": "error",
			"react-hooks/incompatible-library": "error",
			"react-hooks/preserve-manual-memoization": "error",
			"react-hooks/purity": "error",
			"react-hooks/refs": "error",
			"react-hooks/set-state-in-effect": "error",
			"react-hooks/set-state-in-render": "error",
			"react-hooks/static-components": "error",
			"react-hooks/unsupported-syntax": "error",
			"react-hooks/use-memo": "error",
		},
	},
];

const reactStrict = [
	{
		files: reactFiles,
		rules: {
			"@eslint-react/no-misused-capture-owner-stack": "error",
			"@eslint-react/no-unstable-context-value": "error",
			"@eslint-react/no-unstable-default-props": "error",
		},
	},
];

const svelteRules = [
	...svelte.configs.base,
	{
		rules: {
			"svelte/infinite-reactive-loop": "error",
			"svelte/no-at-debug-tags": "error",
			"svelte/no-at-html-tags": "error",
			"svelte/no-dom-manipulating": "error",
			"svelte/no-dupe-else-if-blocks": "error",
			"svelte/no-dupe-on-directives": "error",
			"svelte/no-dupe-style-properties": "error",
			"svelte/no-dupe-use-directives": "error",
			"svelte/no-export-load-in-svelte-module-in-kit-pages": "error",
			"svelte/no-immutable-reactive-statements": "error",
			"svelte/no-inspect": "error",
			"svelte/no-navigation-without-resolve": "error",
			"svelte/no-not-function-handler": "error",
			"svelte/no-object-in-text-mustaches": "error",
			"svelte/no-raw-special-elements": "error",
			"svelte/no-reactive-functions": "error",
			"svelte/no-reactive-literals": "error",
			"svelte/no-reactive-reassign": "error",
			"svelte/no-shorthand-style-property-overrides": "error",
			"svelte/no-store-async": "error",
			"svelte/no-svelte-internal": "error",
			"svelte/no-unknown-style-directive-property": "error",
			"svelte/no-unnecessary-state-wrap": "error",
			"svelte/no-unused-props": "error",
			"svelte/no-unused-svelte-ignore": "error",
			"svelte/no-useless-children-snippet": "error",
			"svelte/prefer-svelte-reactivity": "error",
			"svelte/prefer-writable-derived": "error",
			"svelte/require-each-key": "error",
			"svelte/require-event-dispatcher-types": "error",
			"svelte/require-store-reactive-access": "error",
			"svelte/valid-each-key": "error",
			"svelte/valid-prop-names-in-kit-pages": "error",
		},
	},
	{
		files: ["**/*.svelte"],
		languageOptions: { parserOptions: { parser: "@typescript-eslint/parser" } },
	},
	{
		files: ["**/*.svelte"],
		plugins: { "@typescript-eslint": tseslint.plugin },
		rules: {
			"no-unused-vars": "off",
			"@typescript-eslint/no-unused-vars": "error",
		},
	},
];

const svelteStrict = [
	{
		files: ["**/*.svelte"],
		rules: {
			"svelte/button-has-type": "error",
			"svelte/derived-has-same-inputs-outputs": "error",
			"svelte/no-add-event-listener": "error",
			"svelte/no-at-const-tags": "error",
			"svelte/no-bind-value-on-checkable-inputs": "error",
			"svelte/no-conflicting-module-names": "error",
			"svelte/no-extra-reactive-curlies": "error",
			"svelte/no-ignored-unsubscribe": "error",
			"svelte/no-nested-style-tag": "error",
			"svelte/no-target-blank": "error",
			"svelte/no-top-level-browser-globals": "error",
			"svelte/prefer-attribute-interpolation": "error",
			"svelte/prefer-class-directive": "error",
			"svelte/prefer-const": "error",
			"svelte/prefer-derived-over-derived-by": "error",
			"svelte/prefer-destructured-store-props": "error",
			"svelte/prefer-style-directive": "error",
			"svelte/require-event-prefix": "error",
			"svelte/require-optimized-style-attribute": "error",
			"svelte/require-store-callbacks-use-set-param": "error",
			"svelte/require-stores-init": "error",
			"svelte/valid-compile": "error",
			"svelte/valid-style-parse": "error",
		},
	},
];

const vueRules = [
	...vue.configs["flat/base"],
	{
		rules: {
			"vue/multi-word-component-names": "error",
			"vue/no-arrow-functions-in-watch": "error",
			"vue/no-async-in-computed-properties": "error",
			"vue/no-child-content": "error",
			"vue/no-computed-properties-in-data": "error",
			"vue/no-deprecated-data-object-declaration": "error",
			"vue/no-deprecated-delete-set": "error",
			"vue/no-deprecated-destroyed-lifecycle": "error",
			"vue/no-deprecated-dollar-listeners-api": "error",
			"vue/no-deprecated-dollar-scopedslots-api": "error",
			"vue/no-deprecated-events-api": "error",
			"vue/no-deprecated-filter": "error",
			"vue/no-deprecated-functional-template": "error",
			"vue/no-deprecated-html-element-is": "error",
			"vue/no-deprecated-inline-template": "error",
			"vue/no-deprecated-model-definition": "error",
			"vue/no-deprecated-props-default-this": "error",
			"vue/no-deprecated-router-link-tag-prop": "error",
			"vue/no-deprecated-scope-attribute": "error",
			"vue/no-deprecated-slot-attribute": "error",
			"vue/no-deprecated-slot-scope-attribute": "error",
			"vue/no-deprecated-v-bind-sync": "error",
			"vue/no-deprecated-v-is": "error",
			"vue/no-deprecated-v-on-native-modifier": "error",
			"vue/no-deprecated-v-on-number-modifiers": "error",
			"vue/no-deprecated-vue-config-keycodes": "error",
			"vue/no-dupe-keys": "error",
			"vue/no-dupe-v-else-if": "error",
			"vue/no-duplicate-attributes": "error",
			"vue/no-export-in-script-setup": "error",
			"vue/no-expose-after-await": "error",
			"vue/no-lifecycle-after-await": "error",
			"vue/no-lone-template": "error",
			"vue/no-multiple-slot-args": "error",
			"vue/no-mutating-props": "error",
			"vue/no-parsing-error": "error",
			"vue/no-required-prop-with-default": "error",
			"vue/no-reserved-component-names": "error",
			"vue/no-reserved-keys": "error",
			"vue/no-reserved-props": "error",
			"vue/no-shared-component-data": "error",
			"vue/no-side-effects-in-computed-properties": "error",
			"vue/no-template-key": "error",
			"vue/no-template-shadow": "error",
			"vue/no-textarea-mustache": "error",
			"vue/no-unused-components": "error",
			"vue/no-unused-vars": "error",
			"vue/no-use-computed-property-like-method": "error",
			"vue/no-use-v-if-with-v-for": "error",
			"vue/no-useless-template-attributes": "error",
			"vue/no-v-for-template-key-on-child": "error",
			"vue/no-v-html": "error",
			"vue/no-v-text-v-html-on-component": "error",
			"vue/no-watch-after-await": "error",
			"vue/one-component-per-file": "error",
			"vue/prefer-import-from-vue": "error",
			"vue/require-component-is": "error",
			"vue/require-default-prop": "error",
			"vue/require-explicit-emits": "error",
			"vue/require-prop-type-constructor": "error",
			"vue/require-prop-types": "error",
			"vue/require-render-return": "error",
			"vue/require-slots-as-functions": "error",
			"vue/require-toggle-inside-transition": "error",
			"vue/require-v-for-key": "error",
			"vue/require-valid-default-prop": "error",
			"vue/return-in-computed-property": "error",
			"vue/return-in-emits-validator": "error",
			"vue/use-v-on-exact": "error",
			"vue/valid-attribute-name": "error",
			"vue/valid-define-emits": "error",
			"vue/valid-define-options": "error",
			"vue/valid-define-props": "error",
			"vue/valid-next-tick": "error",
			"vue/valid-template-root": "error",
			"vue/valid-v-bind": "error",
			"vue/valid-v-cloak": "error",
			"vue/valid-v-else": "error",
			"vue/valid-v-else-if": "error",
			"vue/valid-v-for": "error",
			"vue/valid-v-html": "error",
			"vue/valid-v-if": "error",
			"vue/valid-v-is": "error",
			"vue/valid-v-memo": "error",
			"vue/valid-v-model": "error",
			"vue/valid-v-on": "error",
			"vue/valid-v-once": "error",
			"vue/valid-v-pre": "error",
			"vue/valid-v-show": "error",
			"vue/valid-v-slot": "error",
			"vue/valid-v-text": "error",
		},
	},
	{
		files: ["**/*.vue"],
		languageOptions: { parserOptions: { parser: "@typescript-eslint/parser" } },
	},
	{
		files: ["**/*.vue"],
		plugins: { "@typescript-eslint": tseslint.plugin },
		rules: {
			"no-unused-vars": "off",
			"@typescript-eslint/no-unused-vars": "error",
		},
	},
];

// Why: these name a route or a layout, never a tag, so they cannot collide with an HTML element.
const vueRouteFiles = [
	"**/pages/**/*.vue",
	"**/layouts/**/*.vue",
	"**/error.vue",
];

const vueRouteRules = [
	{
		files: vueRouteFiles,
		rules: { "vue/multi-word-component-names": "off" },
	},
];

const vueStrict = [
	{
		files: ["**/*.vue"],
		rules: {
			"vue/block-lang": ["error", { script: { lang: "ts" } }],
			"vue/match-component-import-name": "error",
			"vue/max-props": "error",
			"vue/max-template-depth": "error",
			"vue/no-constant-condition": "error",
			"vue/no-content-outside-block": "error",
			"vue/no-define-model-default": "error",
			"vue/no-empty-pattern": "error",
			"vue/no-import-compiler-macros": "error",
			"vue/no-irregular-whitespace": "error",
			"vue/no-loss-of-precision": "error",
			"vue/no-props-shadow": "error",
			"vue/no-ref-object-reactivity-loss": "error",
			"vue/no-shadow-native-events": "error",
			"vue/no-sparse-arrays": "error",
			"vue/no-template-target-blank": "error",
			"vue/no-this-in-before-route-enter": "error",
			"vue/prefer-prop-type-boolean-first": "error",
			"vue/require-default-export": "error",
			"vue/require-explicit-slots": "error",
			"vue/v-if-else-key": "error",
		},
	},
];

export default defineConfig(
	{ ignores: [".cache/dx/"] },
	{ languageOptions: { globals: { ...globals.browser, ...globals.node } } },
	{
		files: ["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs", ...typescriptFiles],
		rules: core,
	},
	blockRules,
	{
		files: typescriptFiles,
		extends: [
			tseslint.configs.base,
			{ rules: typescript },
			...(tsconfig ? [] : [tseslint.configs.disableTypeChecked]),
			...(tsconfig && !hasStrictNullChecks()
				? [{ rules: looseNullRules }]
				: []),
		],
		languageOptions: tsconfig
			? {
					parserOptions: {
						project: tsconfig,
						tsconfigRootDir: process.cwd(),
					},
				}
			: {},
	},
	astroRules,
	mdxRules,
	reactRules,
	svelteRules,
	vueRules,
	vueRouteRules,
	astroStrict,
	mdxStrict,
	reactStrict,
	svelteStrict,
	vueStrict,
	{ linterOptions: { reportUnusedDisableDirectives: "error" } },
);
