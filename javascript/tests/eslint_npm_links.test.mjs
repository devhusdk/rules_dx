import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, "../private/quality/bin/eslint.mjs");
const config = path.join(here, "shipped_eslint/config.mjs");

const STORE = "bin/node_modules/.aspect_rules_js/foo@1.0.0/node_modules";
const PROMISE = "export type Value = Promise<void>;\n";

const write = (file, text) => {
	fs.mkdirSync(path.dirname(file), { recursive: true });
	fs.writeFileSync(file, text);
};

const link = (target, file) => {
	fs.mkdirSync(path.dirname(file), { recursive: true });
	fs.symlinkSync(target, file);
};

const layout = (declared, undeclared) => {
	const root = fs.realpathSync(
		fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "links-")),
	);
	const [real, execRoot, scratch] = ["real", "sandbox", "scratch"].map((name) =>
		path.join(root, name),
	);
	for (const [file, text] of Object.entries(declared)) {
		const stored = path.join(STORE, file);
		write(path.join(real, stored), text);
		link(path.join(real, stored), path.join(execRoot, stored));
	}
	for (const [file, text] of Object.entries(undeclared)) {
		write(path.join(real, "bin/node_modules/undeclared", file), text);
	}
	const linked = path.join(execRoot, "bin/node_modules/foo");
	link(".aspect_rules_js/foo@1.0.0/node_modules/foo", linked);
	link(linked, path.join(scratch, "node_modules/foo"));
	return { execRoot, scratch };
};

const runEslint = ({ execRoot, scratch }, args, env = {}) =>
	spawnSync(process.execPath, [tool, ...args], {
		cwd: scratch,
		encoding: "utf8",
		env: { ...process.env, JS_BINARY__FS_PATCH_ROOTS: execRoot, ...env },
	});

const floatingPromiseLines = (folders) => {
	const result = runEslint(folders, ["-c", config, "-f", "json", "app.ts"], {
		DX_ESLINT_TSCONFIG: "tsconfig.json",
	});
	if (result.stdout === "") {
		throw new Error(`eslint: ${result.stderr}`);
	}
	return JSON.parse(result.stdout)[0]
		.messages.filter(
			({ ruleId }) => ruleId === "@typescript-eslint/no-floating-promises",
		)
		.map(({ line }) => line);
};

const MANIFEST = JSON.stringify({ exports: "./index.js", type: "module" });

const importingConfig = (imported) => {
	const folders = layout(
		{
			"foo/package.json": MANIFEST,
			"foo/index.js": `export { default } from "${imported}";\n`,
			"declared/package.json": MANIFEST,
			"declared/index.js": 'export default { "no-var": "error" };\n',
		},
		{
			"package.json": MANIFEST,
			"index.js": 'export default { "no-var": "error" };\n',
		},
	);
	write(
		path.join(folders.scratch, "eslint.config.mjs"),
		'import rules from "foo";\nexport default [{ rules }];\n',
	);
	write(path.join(folders.scratch, "app.js"), "var a = 1;\n");
	return folders;
};

test("a linked package finds its declared dependency and no package an earlier build left", () => {
	const folders = layout(
		{
			"foo/index.d.ts": [
				'import type { Value as Declared } from "declared";',
				'import type { Value as Undeclared } from "undeclared";',
				"export declare function declared(): Declared;",
				"export declare function undeclared(): Undeclared;",
				"",
			].join("\n"),
			"declared/index.d.ts": PROMISE,
		},
		{ "index.d.ts": PROMISE },
	);
	write(
		path.join(folders.scratch, "tsconfig.json"),
		JSON.stringify({
			compilerOptions: {
				module: "ESNext",
				moduleResolution: "Bundler",
				strict: true,
				types: [],
			},
			files: ["app.ts"],
		}),
	);
	write(
		path.join(folders.scratch, "app.ts"),
		'import { declared, undeclared } from "foo";\ndeclared();\nundeclared();\n',
	);

	assert.deepEqual(floatingPromiseLines(folders), [2]);
});

// Why: a config finds its package through the scratch, or through the folder the runner names for the packages of the config.
for (const [name, configEnv] of [
	["in the scratch", () => ({})],
	[
		"of the config",
		({ execRoot }) => ({
			DX_CONFIG_PACKAGE: path.join(execRoot, "bin/node_modules/foo"),
			DX_CONFIG_PACKAGE_PATH: "node_modules/foo",
		}),
	],
]) {
	test(`an imported package ${name} finds its declared dependency`, () => {
		const folders = importingConfig("declared");
		const result = runEslint(folders, ["app.js"], configEnv(folders));
		assert.match(result.stdout, /no-var/, result.stderr);
	});

	test(`an imported package ${name} finds no package an earlier build left`, () => {
		const folders = importingConfig("undeclared");
		const result = runEslint(folders, ["app.js"], configEnv(folders));
		assert.equal(result.status, 2, result.stdout);
		assert.match(result.stderr, /Cannot find package 'undeclared'/);
	});
}

test("a plugin that requires a parser from the working directory finds the one dx ships", () => {
	const folders = layout({}, {});
	write(
		path.join(folders.scratch, "eslint.config.mjs"),
		[
			'import { createRequire } from "node:module";',
			'import path from "node:path";',
			'const require = createRequire(path.join(process.cwd(), "x.js"));',
			'const { meta } = require("@typescript-eslint/parser");',
			'export default [{ rules: meta ? { "no-var": "error" } : {} }];',
			"",
		].join("\n"),
	);
	write(path.join(folders.scratch, "app.js"), "var a = 1;\n");

	const result = runEslint(folders, ["app.js"]);
	assert.match(result.stdout, /no-var/, result.stderr);
});
