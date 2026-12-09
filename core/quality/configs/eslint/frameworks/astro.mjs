import astro from "eslint-plugin-astro";
import tseslint from "typescript-eslint";

export default [
	...astro.configs.base,
	{
		files: ["**/*.astro"],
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
		},
	},
];
