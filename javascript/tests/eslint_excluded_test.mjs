import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, "../private/quality/bin/eslint_rules.mjs");
const shipped = path.join(here, "shipped_eslint");
const config = path.join(shipped, "config.mjs");
const excluded = fs
	.readFileSync(path.join(shipped, "excluded.txt"), "utf8")
	.trimEnd()
	.split("\n");

const REASON =
	/^\*(?<extension>\.\w+) (?<rule>\S+): (?:preview|deprecated|formatter conflict|contradicting pair|project input), \S/;

const isOn = (setting) => setting !== undefined && setting[0] !== 0;

const unreplaced = (rules) =>
	new Set(
		Object.keys(rules)
			.filter((rule) => !isOn(rules[rule]))
			.filter((rule) => !isOn(rules[`@typescript-eslint/${rule}`])),
	);

const EXTENSIONS = [
	".js",
	".jsx",
	".mjs",
	".cjs",
	".ts",
	".tsx",
	".mts",
	".cts",
	".astro",
	".mdx",
	".svelte",
	".vue",
];

const effectiveRules = () => {
	const result = spawnSync(
		process.execPath,
		[tool, config, ...EXTENSIONS.map((extension) => `a${extension}`)],
		{
			cwd: process.env.TEST_TMPDIR,
			encoding: "utf8",
			env: { ...process.env, DX_ESLINT_TSCONFIG: "tsconfig.json" },
		},
	);
	if (result.status !== 0) {
		throw new Error(`eslint_rules.mjs: ${result.error ?? result.stderr}`);
	}
	return JSON.parse(result.stdout);
};

const effective = effectiveRules();

test("every excluded rule names its file type and reason class", () => {
	assert.deepEqual(
		excluded.filter((line) => !REASON.test(line)),
		[],
	);
});

test("a rule that is off counts unless its TypeScript version is on", () => {
	assert.deepEqual(
		unreplaced({
			"no-shadow": [0],
			"@typescript-eslint/no-shadow": [2],
			"no-undef": [0],
			"no-var": [2],
		}),
		new Set(["no-undef"]),
	);
});

for (const extension of EXTENSIONS) {
	const listed = [".tsx", ".mts", ".cts"].includes(extension)
		? ".ts"
		: extension;
	test(`every rule that is off for ${extension} files is excluded`, () => {
		const reasons = new Set(
			excluded
				.map((line) => REASON.exec(line)?.groups)
				.filter((groups) => groups?.extension === listed)
				.map((groups) => groups.rule),
		);
		assert.deepEqual(unreplaced(effective[`a${extension}`]), reasons);
	});
}
