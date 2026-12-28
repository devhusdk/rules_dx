import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, "../private/quality/bin/stylelint.mjs");

const lint = (config, files = {}) => {
	const cwd = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "stylelint-"));
	const written = {
		"a.css": "a {\n  top: 0px;\n  color: #ggg;\n  position: fixed;\n}\n",
		"config.json": JSON.stringify(config),
		...files,
	};
	for (const [name, text] of Object.entries(written)) {
		fs.mkdirSync(path.dirname(path.join(cwd, name)), { recursive: true });
		fs.writeFileSync(path.join(cwd, name), text);
	}
	return spawnSync(
		process.execPath,
		[tool, "--formatter", "json", "--config", "config.json", "a.css"],
		{ cwd, encoding: "utf8" },
	);
};

const rules = (result) => {
	const [{ warnings }] = JSON.parse(result.stderr);
	return new Set(warnings.map(({ rule }) => rule));
};

const packaged = [
	{
		config: { extends: "stylelint-config-standard" },
		name: "stylelint-config-standard",
		rule: "length-zero-no-unit",
	},
	{
		config: { extends: "stylelint-config-recommended" },
		name: "stylelint-config-recommended",
		rule: "declaration-property-value-no-unknown",
	},
	{
		config: { extends: "stylelint-config-recess-order" },
		name: "stylelint-config-recess-order",
		rule: "order/properties-order",
	},
	{
		config: {
			plugins: ["stylelint-order"],
			rules: { "order/properties-alphabetical-order": true },
		},
		name: "stylelint-order",
		rule: "order/properties-alphabetical-order",
	},
	{
		config: {
			plugins: ["stylelint-scss"],
			rules: { "scss/declaration-property-value-no-unknown": true },
		},
		name: "stylelint-scss",
		rule: "scss/declaration-property-value-no-unknown",
	},
];

for (const { config, name, rule } of packaged) {
	test(`a config that is not beside node_modules can use ${name}`, () => {
		assert.ok(rules(lint(config)).has(rule));
	});
}

test("a package installed beside the config wins", () => {
	const installed = "node_modules/stylelint-config-standard";
	const result = lint(
		{ extends: "stylelint-config-standard" },
		{
			[`${installed}/index.json`]: JSON.stringify({
				rules: { "property-disallowed-list": ["position"] },
			}),
			[`${installed}/package.json`]: JSON.stringify({
				main: "index.json",
				name: "stylelint-config-standard",
				version: "1.0.0",
			}),
		},
	);
	assert.deepEqual([...rules(result)], ["property-disallowed-list"]);
});

for (const missing of [
	"stylelint-config-none",
	"./index.js",
	"./stylelint.mjs",
]) {
	test(`${missing} is reported when it does not exist`, () => {
		const result = lint({ extends: missing });
		assert.notEqual(result.status, 0);
		assert.ok(
			result.stderr.includes(`Could not find "${missing}"`),
			result.stderr,
		);
	});
}

test("a package installed above a fallback directory is not found", async () => {
	const lookup = createRequire(tool).resolve(
		"stylelint/lib/utils/getModulePath.mjs",
	);
	const { default: getModulePath, setFallbackDirs } = await import(
		pathToFileURL(lookup).href
	);
	const root = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "above-"));
	const bundled = path.join(root, "home", "bundled");
	const config = path.join(root, "config");
	fs.mkdirSync(config);
	const install = (dir, name) => {
		const home = path.join(dir, "node_modules", name);
		fs.mkdirSync(home, { recursive: true });
		fs.writeFileSync(
			path.join(home, "package.json"),
			JSON.stringify({ main: "index.json", name, version: "1.0.0" }),
		);
		fs.writeFileSync(path.join(home, "index.json"), "{}");
	};
	for (const name of ["stylelint-config-in", "@scope/in"]) {
		install(bundled, name);
	}
	for (const name of ["stylelint-config-stray", "@scope/stray"]) {
		install(path.dirname(bundled), name);
	}
	setFallbackDirs([bundled]);
	for (const name of ["stylelint-config-in", "@scope/in"]) {
		assert.equal(
			path.basename(path.dirname(getModulePath(config, name, config))),
			path.basename(name),
		);
	}
	for (const name of ["stylelint-config-stray", "@scope/stray"]) {
		assert.throws(() => getModulePath(config, name, config), {
			message: new RegExp(`^Could not find "${name}"`, "u"),
		});
	}
});
