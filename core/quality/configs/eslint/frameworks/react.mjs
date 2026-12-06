import react from "@eslint-react/eslint-plugin";
import jsxA11y from "eslint-plugin-jsx-a11y-x";
import reactHooks from "eslint-plugin-react-hooks";

const files = ["**/*.jsx", "**/*.tsx"];
const typed = process.env.DX_ESLINT_TYPED === "1";

export default [
	{ ...react.configs[typed ? "strict-type-checked" : "strict-typescript"], files },
	{ ...reactHooks.configs.flat["recommended-latest"], files },
	{ ...jsxA11y.configs.strict, files },
];

export const strict = [
	{
		files: files,
		rules: {
			"@eslint-react/no-class-component": "error",
			"@eslint-react/no-misused-capture-owner-stack": "error",
			"@eslint-react/no-unstable-context-value": "error",
			"@eslint-react/no-unstable-default-props": "error",
			"@eslint-react/jsx-no-useless-fragment": "error",
			"@eslint-react/dom-no-missing-button-type": "error",
			"@eslint-react/dom-no-missing-iframe-sandbox": "error",
			"@eslint-react/dom-no-unsafe-target-blank": "error",
			"jsx-a11y-x/anchor-ambiguous-text": "error",
			"jsx-a11y-x/lang": "error",
			"jsx-a11y-x/no-aria-hidden-on-focusable": "error",
			"jsx-a11y-x/prefer-tag-over-role": "error",
			"react-hooks/exhaustive-deps": "error",
			"react-hooks/incompatible-library": "error",
			"react-hooks/unsupported-syntax": "error",
		},
	},
];
