import { createRequire } from "node:module";
import { reportParseErrors } from "./tsc_common.mjs";

const require = createRequire(import.meta.url);
const core = createRequire(
	createRequire(require.resolve("vue-tsc/package.json")).resolve(
		"@vue/language-core",
	),
);
const compiler = core("@vue/compiler-dom");

await reportParseErrors("vue", (_path, source) => {
	const errors = [];
	compiler.parse(source, {
		comments: true,
		isNativeTag: () => true,
		isPreTag: () => true,
		parseMode: "sfc",
		onError: (error) => {
			const { line, column } = error.loc?.start ?? { line: 1, column: 1 };
			errors.push({
				line,
				column,
				rule: compiler.ErrorCodes?.[error.code] ?? `code_${error.code}`,
				message: error.message,
			});
		},
	});
	return errors;
});

require("vue-tsc").run(require.resolve("typescript/lib/tsc"));
