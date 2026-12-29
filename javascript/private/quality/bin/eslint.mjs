import "./eslint_hooks.mjs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const require = createRequire(import.meta.url);
const eslintRoot = dirname(require.resolve("eslint/package.json"));
if (process.argv[2] === "--dx-serve") {
	const { serve } = await import("./eslint_serve.mjs");
	await serve(eslintRoot);
} else {
	await import(pathToFileURL(join(eslintRoot, "bin", "eslint.js")).href);
}
