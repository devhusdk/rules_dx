import astro from "eslint-plugin-astro";
import jsxA11y from "eslint-plugin-jsx-a11y-x";
import tseslint from "typescript-eslint";

export default [
	...astro.configs.recommended,
	{
		files: ["**/*.astro"],
		plugins: { "jsx-a11y-x": jsxA11y },
		rules: jsxA11y.configs.strict.rules,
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

export const strict = [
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
			"jsx-a11y-x/anchor-ambiguous-text": "error",
			"jsx-a11y-x/lang": "error",
			"jsx-a11y-x/no-aria-hidden-on-focusable": "error",
			"jsx-a11y-x/prefer-tag-over-role": "error",
		},
	},
];
