import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const eslintRules = path.join(here, "../private/quality/bin/eslint_rules.mjs");
const biome = path.resolve(process.env.BIOME);
const shipped = path.join(here, "shipped_eslint");
const config = path.join(shipped, "config.mjs");
const biomeConfig = path.join(here, "shipped_biome/config.json");

const RECORDED = /^(?<rule>\S+): (?<reason>\S.*)$/;

// Why: `biome migrate` knows no counterpart for these, but Biome reports the same code.
const UNMAPPED = {
	"@eslint-react/jsx-no-children-prop-with-children": "noChildrenProp",
	"@eslint-react/jsx-no-comment-textnodes": "noCommentText",
	"@eslint-react/no-class-component": "useReactFunctionComponents",
	"@typescript-eslint/class-methods-use-this": "useThisInClassMethods",
	"@typescript-eslint/prefer-destructuring": "useDestructuring",
};

const scratch = () =>
	fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "overlap-"));

const run = (command, args, cwd) => {
	const result = spawnSync(command, args, {
		cwd,
		encoding: "utf8",
		env: { ...process.env, DX_ESLINT_TSCONFIG: "tsconfig.json" },
	});
	if (result.status !== 0) {
		throw new Error(`${command} failed: ${result.error ?? result.stderr}`);
	}
	return result.stdout;
};

const SCRIPTS = ["a.js", "a.jsx", "a.ts", "a.tsx"];
const BLOCKS = ["a.mdx/1.js", "a.mdx/1.jsx", "a.mdx/1.ts", "a.mdx/1.tsx"];
const UNREAD = ["a.astro", "a.mdx", "a.svelte", "a.vue"];
const effective = JSON.parse(
	run(
		process.execPath,
		[eslintRules, config, ...SCRIPTS, ...BLOCKS, ...UNREAD],
		scratch(),
	),
);

const rulesOn = (files) =>
	new Set(
		files.flatMap((file) => {
			const rules = effective[file];
			return Object.keys(rules).filter((rule) => rules[rule][0] !== 0);
		}),
	);

const namesOn = (groups) =>
	Object.values(groups ?? {})
		.filter((group) => typeof group === "object")
		.flatMap((group) =>
			Object.keys(group).filter(
				(rule) => (group[rule].level ?? group[rule]) !== "off",
			),
		);

const counterparts = (rules) => {
	const cwd = scratch();
	fs.writeFileSync(path.join(cwd, "biome.json"), "{}");
	fs.writeFileSync(
		path.join(cwd, ".eslintrc.json"),
		JSON.stringify({
			root: true,
			overrides: [...rules].map((rule) => ({
				files: [rule],
				rules: { [rule]: "error" },
			})),
		}),
	);
	run(biome, ["migrate", "eslint", "--write", "--include-inspired"], cwd);
	const { overrides } = JSON.parse(
		fs.readFileSync(path.join(cwd, "biome.json"), "utf8"),
	);
	return new Map(
		overrides.map(({ includes, linter }) => [
			includes[0],
			namesOn(linter?.rules),
		]),
	);
};

const scripts = rulesOn(SCRIPTS);
const blocks = rulesOn(BLOCKS);
const mapped = counterparts(new Set([...scripts, ...blocks]));
const biomeOn = new Set(
	namesOn(JSON.parse(fs.readFileSync(biomeConfig, "utf8")).linter.rules),
);
// Why: Biome applies its Vue rules only to .vue files, which `scripts` leaves out.
const reportedByBiome = (rule) =>
	!rule.startsWith("vue/") &&
	[...(mapped.get(rule) ?? []), UNMAPPED[rule]].some((name) =>
		biomeOn.has(name),
	);

test("ESLint reports what Biome reports only where overlap.txt says why", () => {
	const recorded = fs
		.readFileSync(path.join(shipped, "overlap.txt"), "utf8")
		.trimEnd()
		.split("\n");
	assert.deepEqual(
		recorded.filter((line) => !RECORDED.test(line)),
		[],
	);
	assert.deepEqual(
		new Set([...scripts].filter(reportedByBiome)),
		new Set(recorded.map((line) => RECORDED.exec(line).groups.rule)),
	);
});

test("a rule that ESLint leaves to Biome is on in Biome", () => {
	const left = [...blocks].filter(
		(rule) => !scripts.has(rule) && !rule.startsWith("vue/"),
	);
	assert.notEqual(left.length, 0);
	assert.deepEqual(
		left.filter((rule) => !reportedByBiome(rule)),
		[],
	);
});

test("ESLint runs the rules it leaves to Biome on a file that Biome does not read", () => {
	const left = [...blocks].filter(
		(rule) =>
			!scripts.has(rule) &&
			!rule.includes("/") &&
			BLOCKS.every((block) => rulesOn([block]).has(rule)),
	);
	assert.notEqual(left.length, 0);
	const excluded = fs.readFileSync(path.join(shipped, "excluded.txt"), "utf8");
	for (const file of UNREAD) {
		const on = rulesOn([file]);
		assert.deepEqual(
			left.filter(
				(rule) =>
					!on.has(rule) &&
					!excluded.includes(`*${path.extname(file)} ${rule}: `),
			),
			[],
			file,
		);
	}
});
