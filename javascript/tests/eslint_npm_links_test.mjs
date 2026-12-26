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

const floatingPromiseLines = (scratch, execRoot) => {
	const result = spawnSync(
		process.execPath,
		[tool, "-c", config, "-f", "json", "app.ts"],
		{
			cwd: scratch,
			encoding: "utf8",
			env: {
				...process.env,
				DX_ESLINT_TSCONFIG: "tsconfig.json",
				JS_BINARY__FS_PATCH_ROOTS: execRoot,
			},
		},
	);
	if (result.stdout === "") {
		throw new Error(`eslint: ${result.stderr}`);
	}
	return JSON.parse(result.stdout)[0]
		.messages.filter(
			({ ruleId }) => ruleId === "@typescript-eslint/no-floating-promises",
		)
		.map(({ line }) => line);
};

test("a linked package finds its declared dependency and no package an earlier build left", () => {
	const root = fs.realpathSync(
		fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "links-")),
	);
	const [real, sandbox, scratch] = ["real", "sandbox", "scratch"].map((name) =>
		path.join(root, name),
	);
	const declared = {
		[`${STORE}/foo/index.d.ts`]: [
			'import type { Value as Declared } from "declared";',
			'import type { Value as Undeclared } from "undeclared";',
			"export declare function declared(): Declared;",
			"export declare function undeclared(): Undeclared;",
			"",
		].join("\n"),
		[`${STORE}/declared/index.d.ts`]: PROMISE,
	};
	for (const [file, text] of Object.entries(declared)) {
		write(path.join(real, file), text);
		link(path.join(real, file), path.join(sandbox, file));
	}
	write(path.join(real, "bin/node_modules/undeclared/index.d.ts"), PROMISE);
	const linked = path.join(sandbox, "bin/node_modules/foo");
	link(".aspect_rules_js/foo@1.0.0/node_modules/foo", linked);
	link(linked, path.join(scratch, "node_modules/foo"));
	write(
		path.join(scratch, "tsconfig.json"),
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
		path.join(scratch, "app.ts"),
		'import { declared, undeclared } from "foo";\ndeclared();\nundeclared();\n',
	);

	assert.deepEqual(floatingPromiseLines(scratch, sandbox), [2]);
});
