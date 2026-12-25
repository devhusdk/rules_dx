import acme from "eslint-plugin-acme";
import globals from "globals";

export default [
	{
		languageOptions: { globals: globals.node },
		plugins: { acme },
		rules: { "acme/words": "error" },
	},
];
