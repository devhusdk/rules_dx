import * as mdx from "eslint-plugin-mdx";

const files = ["**/*.mdx"];

export default [
	{
		...mdx.flat,
		files,
		languageOptions: {
			...mdx.flat.languageOptions,
			parserOptions: {
				...mdx.flat.languageOptions.parserOptions,
				ignoreRemarkConfig: true,
			},
		},
		rules: { ...mdx.flat.rules, "mdx/remark": "off" },
	},
];

export const strict = [
	{
		files,
		rules: { "no-unused-vars": "error" },
	},
];
