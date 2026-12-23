import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import {
	errorLine,
	fail,
	projectArg,
	reportAndExit,
	shownPath,
} from "./tsc_common.mjs";

const require = createRequire(import.meta.url);

const project = projectArg("astro_tsc");

const ERROR = 1;
const { AstroCheck } = require("@astrojs/language-server");

let result;
try {
	const check = new AstroCheck(
		process.cwd(),
		require.resolve("typescript"),
		project,
	);
	result = await check.lint({});
} catch (error) {
	fail("astro_tsc", error instanceof Error ? error.message : String(error));
}
if (result.status !== "completed") {
	fail("astro_tsc", `astro check did not complete (status ${result.status})`);
}

const lines = [];
for (const file of result.fileResult) {
	const path = shownPath(fileURLToPath(file.fileUrl));
	const errors = [...file.errors].sort(
		(a, b) =>
			a.range.start.line - b.range.start.line ||
			a.range.start.character - b.range.start.character,
	);
	for (const diagnostic of errors) {
		if (diagnostic.severity === ERROR) {
			lines.push(errorLine("astro", path, diagnostic.range.start, diagnostic));
		}
	}
}

reportAndExit(lines);
