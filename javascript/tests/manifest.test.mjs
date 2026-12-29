import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("entry points name the compiled files and nothing else changes", () => {
	const compiled = JSON.parse(
		readFileSync(new URL("./manifest/package.json", import.meta.url), "utf8"),
	);
	assert.deepEqual(compiled, {
		name: "@dx/manifest",
		main: "./index.js",
		module: "./esm.mjs",
		types: "./index.d.ts",
		bin: { tool: "./cli.cjs" },
		exports: {
			".": { types: "./index.d.mts", default: "./src/view.js" },
			"./*": "./src/*.js",
			"./data": "./data.json",
			"./blocked": null,
		},
		files: ["src/**/*.ts"],
		scripts: { start: "tsx index.ts" },
	});
});
