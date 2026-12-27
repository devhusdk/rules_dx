import { createRequire } from "node:module";
import { compile } from "@mdx-js/mdx";
import { createMdxLanguagePlugin } from "@mdx-js/language-service";
import remarkFrontmatter from "remark-frontmatter";
import remarkGfm from "remark-gfm";
import { reportParseErrors } from "./tsc_common.mjs";

const require = createRequire(import.meta.url);
const { runTsc } = require("@volar/typescript/lib/quickstart/runTsc");
const ts = require("typescript");

await reportParseErrors("mdx", async (path, value) => {
	try {
		await compile(
			{ path, value },
			{ remarkPlugins: [remarkFrontmatter, remarkGfm] },
		);
		return [];
	} catch (error) {
		return [
			{
				line: error.line ?? 1,
				column: error.column ?? 1,
				rule: error.ruleId ?? error.source ?? "compile",
				message: String(error.reason ?? error.message),
			},
		];
	}
});

const COMPONENT = "declare const component: any;\nexport default component;\n";
const componentExtensions = ["astro", "svelte", "vue"];
const componentSnapshot = {
	getText: (start, end) => COMPONENT.slice(start, end),
	getLength: () => COMPONENT.length,
	getChangeRange: () => undefined,
};
const components = {
	getLanguageId: (name) =>
		componentExtensions.find((extension) =>
			String(name).endsWith(`.${extension}`),
		),
	createVirtualCode: (_name, languageId) =>
		componentExtensions.includes(languageId)
			? {
					id: "root",
					languageId: "typescript",
					snapshot: componentSnapshot,
					mappings: [],
				}
			: undefined,
	typescript: {
		extraFileExtensions: componentExtensions.map((extension) => ({
			extension,
			isMixedContent: true,
			scriptKind: ts.ScriptKind.Deferred,
		})),
		getServiceScript: (code) => ({
			code,
			extension: ".ts",
			scriptKind: ts.ScriptKind.TS,
		}),
	},
};

runTsc(
	require.resolve("typescript/lib/tsc"),
	[".mdx", ...componentExtensions.map((extension) => `.${extension}`)],
	() => [
		createMdxLanguagePlugin([remarkFrontmatter, remarkGfm], [], true),
		components,
	],
);
