import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";

const tool = path.join(
	process.env.JS_BINARY__RUNFILES,
	process.env.DX_TSC_OR_SOURCE,
);

const JSX_TYPES = `
declare namespace JSX {
	interface Element { kind: "element" }
	interface IntrinsicElements { p: { title: string } }
}
declare const React: { createElement(...args: unknown[]): JSX.Element };
`;
const HIDDEN =
	"interface Settings { title: string }\nexport function define(settings: Settings): Settings { return settings; }\n";
const SETTINGS =
	'import { define } from "./hidden";\nexport default define({ title: "x" });\n';

function project({ files, compilerOptions = {}, base = {} }) {
	const dir = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "tsc-"));
	const write = (name, text) => fs.writeFileSync(path.join(dir, name), text);
	for (const [name, text] of Object.entries(files)) {
		write(name, text);
	}
	write("base.json", JSON.stringify({ compilerOptions: base }));
	write(
		"tsconfig.json",
		JSON.stringify({
			extends: "./base.json",
			compilerOptions: {
				declaration: true,
				module: "ESNext",
				moduleResolution: "Bundler",
				strict: true,
				lib: ["ES2022"],
				target: "ES2022",
				types: [],
				outDir: "out",
				...compilerOptions,
			},
			files: Object.keys(files),
		}),
	);
	return dir;
}

function compile(dir, ...args) {
	const { status, stdout } = spawnSync(
		process.execPath,
		[tool, "--project", path.join(dir, "tsconfig.json"), ...args],
		{ cwd: dir, encoding: "utf8" },
	);
	return { status, codes: stdout.match(/TS\d+/g) ?? [], stdout };
}

function importErrors(dir, source) {
	const out = path.join(dir, "out");
	fs.writeFileSync(path.join(out, "user.ts"), source);
	fs.writeFileSync(path.join(out, "jsx.d.ts"), JSX_TYPES);
	fs.writeFileSync(
		path.join(out, "tsconfig.json"),
		JSON.stringify({
			compilerOptions: {
				module: "ESNext",
				moduleResolution: "Bundler",
				noEmit: true,
				strict: true,
				lib: ["ES2022"],
				target: "ES2022",
				types: [],
			},
			files: ["user.ts", "jsx.d.ts"],
		}),
	);
	return compile(out);
}

test("an importer checks against the type that a declaration cannot name", () => {
	for (const { files, options, user, codes } of [
		{
			files: { "hidden.ts": HIDDEN, "settings.ts": SETTINGS },
			user: 'import settings from "./settings";\nexport const title: string = settings.title;\nexport const wrong: number = settings.title;\n',
			codes: ["TS2322"],
		},
		{
			files: {
				"hidden.ts": HIDDEN,
				"settings.ts": `const secret = 1;\n${SETTINGS.replace("export default", "export const settings =")}export const total = secret + 1;\n`,
			},
			user: 'import { secret, settings } from "./settings";\nexport const title: string = settings.title;\n',
			codes: ["TS2459"],
		},
		{
			files: {
				"hidden.ts": HIDDEN,
				"jsx.d.ts": JSX_TYPES,
				"panel.tsx":
					'import { define } from "./hidden";\nexport const settings = define({ title: "x" });\nexport const Panel = <T,>(value: T) => (\n\t<p title={String(value)}>\n\t\t<p title="inner" />\n\t</p>\n);\n',
			},
			options: { jsx: "react" },
			user: 'import { Panel, settings } from "./panel";\nexport const kind: "element" = Panel(1).kind;\nexport const wrong: number = settings.title;\nexport const other: number = Panel(1).kind;\n',
			codes: ["TS2322", "TS2322"],
		},
	]) {
		const dir = project({ files, compilerOptions: options });
		const built = compile(dir);
		assert.deepEqual([built.status, built.stdout], [0, ""]);
		assert.deepEqual(importErrors(dir, user).codes, codes);
		assert.deepEqual(compile(dir, "--noEmit").status, 0);
	}
});

test("a declaration map leads to the same line of the source", () => {
	const dir = project({
		files: { "hidden.ts": HIDDEN, "settings.ts": SETTINGS },
		compilerOptions: { declarationMap: true },
	});
	assert.equal(compile(dir).status, 0);
	const read = (name) => fs.readFileSync(path.join(dir, "out", name), "utf8");
	assert.match(
		read("settings.d.ts"),
		/\/\/# sourceMappingURL=settings\.d\.ts\.map$/,
	);
	const map = JSON.parse(read("settings.d.ts.map"));
	assert.deepEqual(map.sources, ["../settings.ts"]);
	assert.equal(map.mappings, ";AAAA;AACA;AACA");
});

test("an error that is not about a declaration still fails", () => {
	const wrong = `${SETTINGS}export const count: number = "one";\n`;
	for (const { name, files, compilerOptions, base, codes } of [
		{
			name: "a type error, without the declaration error next to it",
			files: { "hidden.ts": HIDDEN, "settings.ts": wrong },
			codes: ["TS2322"],
		},
		{
			name: "a syntax error",
			files: {
				"hidden.ts": HIDDEN,
				"settings.ts": `${SETTINGS}export const count = ;\n`,
			},
			codes: ["TS1109"],
		},
		{
			name: "a project that asks for declarations",
			files: { "hidden.ts": HIDDEN, "settings.ts": SETTINGS },
			base: { declaration: true },
			codes: ["TS4082"],
		},
		{
			name: "isolated declarations",
			files: { "hidden.ts": HIDDEN, "settings.ts": SETTINGS },
			compilerOptions: { isolatedDeclarations: true },
			codes: ["TS4082", "TS9037"],
		},
	]) {
		const dir = project({ files, compilerOptions, base });
		for (const args of [[], ["--noEmit"]]) {
			const { status, codes: found } = compile(dir, ...args);
			assert.notEqual(status, 0, name);
			assert.deepEqual(found, codes, name);
		}
	}
});
