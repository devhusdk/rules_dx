import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, "../private/quality/bin/eslint.mjs");

const cases = [
	{ config: "eslint.config.mjs", name: "eslint-plugin-none" },
	{ config: "sub/eslint.config.mjs", name: "@none/eslint-plugin" },
];

for (const { config, name } of cases) {
	test(`${config} imports ${name}, which is not in package.json`, () => {
		const cwd = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "eslint-"));
		const file = path.join(cwd, config);
		fs.mkdirSync(path.dirname(file), { recursive: true });
		fs.writeFileSync(file, `import "${name}/rules";\nexport default [];\n`);
		fs.writeFileSync(path.join(cwd, "a.js"), "");
		const result = spawnSync(process.execPath, [tool, "-c", file, "a.js"], {
			cwd,
			encoding: "utf8",
		});
		assert.equal(result.status, 2, result.stderr);
		assert.ok(
			result.stderr.includes(`${config} imports ${name}, which dx cannot find`),
			result.stderr,
		);
		assert.ok(
			result.stderr.includes(`Add ${name} to package.json`),
			result.stderr,
		);
	});
}
