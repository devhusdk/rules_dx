import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, "../private/quality/bin/svelte_tsc.mjs");

const MARKUP = `export default {
	preprocess: { markup: () => ({ code: "<div>" }) },
};
`;

function check(files, args) {
	const dir = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "svelte-tsc-"));
	const sources = {
		"app/Page.svelte": "<p>page</p>\n",
<<<<<<< Updated upstream
		"node_modules/vite/index.js":
			'export const resolveConfig = () => Promise.reject(new Error("read"));\n',
		"node_modules/vite/package.json":
			'{ "name": "vite", "type": "module", "exports": { ".": "./index.js" } }\n',
		"package.json": '{ "type": "module" }\n',
		"tsconfig.json":
			'{ "compilerOptions": { "skipLibCheck": true }, "files": ["app/Page.svelte"] }\n',
=======
		"package.json": '{ "type": "module" }\n',
		"tsconfig.json": '{ "files": ["app/Page.svelte"] }\n',
>>>>>>> Stashed changes
		...files,
	};
	for (const [file, content] of Object.entries(sources)) {
		fs.mkdirSync(path.join(dir, path.dirname(file)), { recursive: true });
		fs.writeFileSync(path.join(dir, file), content);
	}
	return spawnSync(
		process.execPath,
		[tool, "--project", "tsconfig.json", "--pretty", "false", ...args],
		{ cwd: dir, encoding: "utf8" },
	);
}

for (const [name, config, content] of [
<<<<<<< Updated upstream
	["vite", "vite.config.mjs", "export default {};\n"],
=======
	["vite", "vite.config.mjs", 'import "not-an-input";\n'],
>>>>>>> Stashed changes
	["svelte", "app/svelte.config.js", 'import "not-an-input";\n'],
	["loadable svelte", "svelte.config.js", MARKUP],
]) {
	test(`a ${name} config that is not declared is not read`, () => {
		const result = check({ [config]: content }, []);
		assert.equal(result.stdout, "", result.stderr);
		assert.equal(result.status, 0, result.stderr);
	});
}

test("a declared config is used", () => {
	const result = check({ "svelte.config.js": MARKUP }, [
		"--svelte-config=svelte.config.js",
	]);
	assert.match(result.stdout, /^app\/Page\.svelte\(.*element_unclosed/);
	assert.equal(result.status, 2);
});
