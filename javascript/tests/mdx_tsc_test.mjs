import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, "../private/quality/bin/mdx_tsc.mjs");

const sources = {
	"bad.mdx":
		'import { missing } from "./lib";\n\nexport const bad = double("x");\n\n# Bad\n\n<div title={double("y")}>text</div>\n',
	"clean.mdx":
		'---\ntitle: Clean\n---\n\nimport { double } from "./lib";\n\nexport const four = double(2);\n\n# Clean\n\nA table:\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\nValue is {double(four)}.\n\n<div title={String(double(1))}>text</div>\n',
	"lib.ts": "export function double(n: number): number {\n  return n * 2;\n}\n",
};

function check(name) {
	const dir = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "mdx-tsc-"));
	for (const file of [`${name}.mdx`, "lib.ts"]) {
		fs.writeFileSync(path.join(dir, file), sources[file]);
	}
	fs.writeFileSync(
		path.join(dir, "tsconfig.json"),
		JSON.stringify({
			compilerOptions: {
				jsx: "preserve",
				module: "ESNext",
				moduleResolution: "Bundler",
				noEmit: true,
				skipLibCheck: true,
				strict: false,
				target: "ES2022",
			},
			files: [`${name}.mdx`],
		}),
	);
	return spawnSync(
		process.execPath,
		[tool, "--project", "tsconfig.json", "--pretty", "false"],
		{
			cwd: dir,
			encoding: "utf8",
		},
	);
}

test("bad.mdx reports MDX positions", () => {
	const result = check("bad");
	assert.notEqual(result.status, 0);
	const lines = result.stdout
		.split("\n")
		.filter((line) => line.startsWith("bad.mdx("));
	assert.deepEqual(
		lines.map((line) => /^bad\.mdx\((\d+),\d+\): error TS\d+:/.exec(line)?.[1]),
		["1", "3", "7"],
		result.stdout,
	);
});

test("clean.mdx passes", () => {
	const result = check("clean");
	assert.equal(result.stdout, "");
	assert.equal(result.status, 0);
});
