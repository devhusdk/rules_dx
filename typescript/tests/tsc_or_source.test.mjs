import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { createInterface } from "node:readline";
import test, { mock } from "node:test";
import { pathToFileURL } from "node:url";

const tool = fs.realpathSync(
	path.join(process.env.JS_BINARY__RUNFILES, process.env.DX_TSC_OR_SOURCE),
);
const ts = createRequire(tool)("typescript");
let runs = 0;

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

async function compile(dir, ...args) {
	const output = [];
	const write = mock.method(ts.sys, "write", (text) => output.push(text));
	const { argv } = process;
	process.argv = [
		process.execPath,
		tool,
		"--project",
		path.join(dir, "tsconfig.json"),
		...args,
	];
	process.exitCode = 0;
	runs += 1;
	try {
		await import(`${pathToFileURL(tool)}?run=${runs}`);
		const stdout = output.join("");
		return {
			status: process.exitCode,
			codes: stdout.match(/TS\d+/g) ?? [],
			stdout,
		};
	} finally {
		process.exitCode = 0;
		process.argv = argv;
		write.mock.restore();
	}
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

for (const { name, files, options, user, codes } of [
	{
		name: "a default export",
		files: { "hidden.ts": HIDDEN, "settings.ts": SETTINGS },
		user: 'import settings from "./settings";\nexport const title: string = settings.title;\nexport const wrong: number = settings.title;\n',
		codes: ["TS2322"],
	},
	{
		name: "next to a name that is not exported",
		files: {
			"hidden.ts": HIDDEN,
			"settings.ts": `const secret = 1;\n${SETTINGS.replace("export default", "export const settings =")}export const total = secret + 1;\n`,
		},
		user: 'import { secret, settings } from "./settings";\nexport const title: string = settings.title;\n',
		codes: ["TS2459"],
	},
	{
		name: "next to JSX",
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
	test(`an importer checks against the type that a declaration cannot name: ${name}`, async () => {
		const dir = project({ files, compilerOptions: options });
		const built = await compile(dir);
		assert.deepEqual([built.status, built.stdout], [0, ""]);
		assert.deepEqual((await importErrors(dir, user)).codes, codes);
		assert.deepEqual((await compile(dir, "--noEmit")).status, 0);
	});
}

test("a declaration map leads to the same line of the source", async () => {
	const dir = project({
		files: { "hidden.ts": HIDDEN, "settings.ts": SETTINGS },
		compilerOptions: { declarationMap: true },
	});
	assert.equal((await compile(dir)).status, 0);
	const read = (name) => fs.readFileSync(path.join(dir, "out", name), "utf8");
	assert.match(
		read("settings.d.ts"),
		/\/\/# sourceMappingURL=settings\.d\.ts\.map$/,
	);
	const map = JSON.parse(read("settings.d.ts.map"));
	assert.deepEqual(map.sources, ["../settings.ts"]);
	assert.equal(map.mappings, ";AAAA;AACA;AACA");
});

for (const { source, declaration, specifier } of [
	{ source: "word.ts", declaration: "word.d.ts", specifier: "./word" },
	{ source: "word.tsx", declaration: "word.d.ts", specifier: "./word" },
	{ source: "word.mts", declaration: "word.d.mts", specifier: "./word.mjs" },
	{ source: "word.cts", declaration: "word.d.cts", specifier: "./word.cjs" },
]) {
	test(`the source of a dependency next to its declaration is not compiled: ${source}`, async () => {
		const dir = project({
			files: {
				"greet.ts": `import { word } from "${specifier}";\nexport const count: number = word;\n`,
			},
		});
		fs.writeFileSync(path.join(dir, source), 'export const word = "one";\n');
		fs.writeFileSync(
			path.join(dir, declaration),
			"export declare const word: number;\n",
		);
		const built = await compile(dir);
		assert.deepEqual([built.status, built.stdout], [0, ""]);
		assert.deepEqual(fs.readdirSync(path.join(dir, "out")).sort(), [
			"greet.d.ts",
			"greet.js",
		]);
	});
}

for (const { source, specifier } of [
	{ source: "word.js", specifier: "./word.js" },
	{ source: "word.jsx", specifier: "./word" },
	{ source: "word.mjs", specifier: "./word.mjs" },
	{ source: "word.cjs", specifier: "./word.cjs" },
]) {
	for (const { base, codes } of [
		{ base: { allowJs: true }, codes: ["TS2322"] },
		{ base: { checkJs: true }, codes: ["TS2322"] },
		{ base: {}, codes: ["TS7016"] },
	]) {
		test(`a JavaScript dependency is typed as the config says and not written: ${source} ${JSON.stringify(base)}`, async () => {
			const dir = project({
				files: {
					"greet.ts": `import { word } from "${specifier}";\nexport const count: number = word;\n`,
				},
				base,
				compilerOptions: { allowJs: false, checkJs: false, jsx: "preserve" },
			});
			fs.writeFileSync(path.join(dir, source), 'export const word = "one";\n');
			const built = await compile(dir);
			assert.deepEqual(built.codes, codes);
			const hints = built.stdout
				.split("\n")
				.filter((line) => line.includes('set "allowJs": true'));
			assert.equal(hints.length, codes.includes("TS7016") ? 1 : 0);
			assert.ok(hints.every((line) => line.startsWith("  ")));
			assert.deepEqual(
				fs.readdirSync(path.join(dir, "out")).filter((n) => /^word/.test(n)),
				[],
			);
		});
	}
}

test("a source of the project is compiled next to an older declaration of it", async () => {
	const dir = project({
		files: {
			"greet.ts":
				'import { word } from "./word";\nexport const count: number = word;\n',
			"word.ts": "export const word = 1;\n",
		},
	});
	fs.writeFileSync(
		path.join(dir, "word.d.ts"),
		"export declare const word: string;\n",
	);
	const built = await compile(dir);
	assert.deepEqual([built.status, built.stdout], [0, ""]);
	assert.ok(fs.existsSync(path.join(dir, "out", "word.js")));
});

const wrong = `${SETTINGS}export const count: number = "one";\n`;
test("declarations that were asked for still fail when they cannot be written", async () => {
	const dir = project({
		files: { "hidden.ts": HIDDEN, "settings.ts": SETTINGS },
	});
	process.env.DX_TSC_DECLARATIONS_ASKED = "1";
	try {
		const built = await compile(dir);
		assert.notEqual(built.status, 0);
		assert.ok(!fs.existsSync(path.join(dir, "out", "settings.d.ts")));
	} finally {
		delete process.env.DX_TSC_DECLARATIONS_ASKED;
	}
});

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
	for (const args of [[], ["--noEmit"]]) {
		test(`an error that is not about a declaration still fails: ${[name, ...args].join(" ")}`, async () => {
			const dir = project({ files, compilerOptions, base });
			const { status, codes: found } = await compile(dir, ...args);
			assert.notEqual(status, 0);
			assert.deepEqual(found, codes);
		});
	}
}

for (const [name, store] of [
	["a directory", "node_modules/base"],
	["a link into a store", "node_modules/.store/base@1/node_modules/base"],
]) {
	test(`a config that is extended through a package that is ${name} reads the sources next to its links`, async () => {
		const temp = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "linked-"));
		const [linked, real] = ["linked", "real"].map((root) =>
			path.join(temp, root, "bazel-out", "cfg", "bin"),
		);
		const up = path.posix.relative(store, ".");
		const files = {
			[`${store}/tsconfig.json`]: JSON.stringify({
				compilerOptions: {
					lib: ["ES2022"],
					module: "ESNext",
					moduleResolution: "Bundler",
					noEmit: true,
					rootDirs: [up, `${up}/types`],
					strict: true,
					types: [],
				},
			}),
			"tsconfig.json": JSON.stringify({
				extends: "base/tsconfig.json",
				files: ["src/user.ts"],
			}),
			"types/src/$types.d.ts": "export type Title = string;\n",
			"src/user.ts":
				'import type { Title } from "./$types";\nexport const title: Title = "x";\n',
		};
		for (const [file, text] of Object.entries(files)) {
			fs.mkdirSync(path.dirname(path.join(real, file)), { recursive: true });
			fs.writeFileSync(path.join(real, file), text);
		}
		const link = (dir, target) => {
			const at = path.join(linked, dir);
			if (!fs.existsSync(at)) {
				fs.mkdirSync(path.dirname(at), { recursive: true });
				fs.symlinkSync(path.join(real, target), at, "junction");
			}
		};
		link("node_modules/base", store);
		for (const dir of [store, "src", "types"]) {
			link(dir, dir);
		}
		fs.copyFileSync(
			path.join(real, "tsconfig.json"),
			path.join(linked, "tsconfig.json"),
		);
		const { codes, stdout } = await compile(linked);
		assert.deepEqual(codes, [], stdout);
	});
}

test("declaration files are checked only when the project asks for it", async () => {
	const files = {
		"typed.d.ts": "export declare const value: Missing;\n",
		"main.ts":
			'import { value } from "./typed";\nexport const copy: unknown = value;\n',
	};

	const unset = await compile(project({ files }));
	const checked = await compile(
		project({ files, base: { skipLibCheck: false } }),
	);

	assert.deepEqual(unset.codes, [], unset.stdout);
	assert.deepEqual(checked.codes, ["TS2304"], checked.stdout);
});

test("a worker answers each request with the exit code and errors of that compile", async () => {
	const dir = project({
		files: { "count.ts": "export const count = 1;\n" },
	});
	const worker = spawn(process.execPath, [tool, "--persistent_worker"], {
		cwd: dir,
		env: { ...process.env, JS_BINARY__EXECROOT: dir },
		stdio: ["pipe", "pipe", "inherit"],
	});
	const replies = createInterface({ input: worker.stdout })[
		Symbol.asyncIterator
	]();
	const ask = async (requestId) => {
		worker.stdin.write(
			`${JSON.stringify({ arguments: ["@params"], requestId })}\n`,
		);
		return JSON.parse((await replies.next()).value);
	};
	const emitted = () =>
		fs.readFileSync(path.join(dir, "out", "count.js"), "utf8");
	fs.writeFileSync(path.join(dir, "params"), "--project\ntsconfig.json\n");
	try {
		assert.deepEqual(await ask(0), { exitCode: 0, output: "", requestId: 0 });
		assert.equal(emitted(), "export const count = 1;\n");

		fs.writeFileSync(
			path.join(dir, "count.ts"),
			'export const count: number = "one";\n',
		);
		const failed = await ask(1);
		assert.notEqual(failed.exitCode, 0);
		assert.equal(failed.requestId, 1);
		assert.match(failed.output, /TS2322/);

		fs.writeFileSync(path.join(dir, "count.ts"), "export const count = 2;\n");
		assert.deepEqual(await ask(2), { exitCode: 0, output: "", requestId: 2 });
		assert.equal(emitted(), "export const count = 2;\n");
	} finally {
		worker.stdin.end();
	}
});

test("a persistent worker drops held declarations before its heap fills", async () => {
	const Requests = 40;
	const members = Array.from(
		{ length: 8000 },
		(_, index) => `\tmember${index}: { key: string; at: ${index} };`,
	).join("\n");
	const dir = project({
		files: { "count.ts": "export const count = 1;\n" },
		compilerOptions: { skipLibCheck: true },
	});
	const worker = spawn(
		process.execPath,
		["--max-old-space-size=256", tool, "--persistent_worker"],
		{
			cwd: dir,
			env: { ...process.env, JS_BINARY__EXECROOT: dir },
			stdio: ["pipe", "pipe", "inherit"],
		},
	);
	const replies = createInterface({ input: worker.stdout })[
		Symbol.asyncIterator
	]();
	const ask = async (requestId) => {
		const name = `held${requestId}.d.ts`;
		fs.writeFileSync(
			path.join(dir, name),
			`export interface Held${requestId} {\n${members}\n}\n`,
		);
		const request = {
			arguments: [name, "--noEmit", "--ignoreConfig"],
			requestId,
		};
		worker.stdin.write(`${JSON.stringify(request)}\n`);
		const { value } = await replies.next();
		return value === undefined ? "the worker died" : JSON.parse(value);
	};
	const held = async (requestId) => {
		if (requestId === Requests) {
			return;
		}
		assert.deepEqual(await ask(requestId), {
			exitCode: 0,
			output: "",
			requestId,
		});
		await held(requestId + 1);
	};
	try {
		await held(0);
	} finally {
		worker.stdin.end();
		worker.kill();
	}
});
