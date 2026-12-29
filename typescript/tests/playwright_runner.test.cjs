"use strict";

const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");

const runfiles = process.env.JS_BINARY__RUNFILES || process.env.RUNFILES_DIR;
const runner = path.resolve(runfiles, process.env.DX_PLAYWRIGHT_RUNNER);

const root = fs.realpathSync(
	fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "browser-")),
);
const write = (file, text) => {
	const target = path.join(root, file);
	fs.mkdirSync(path.dirname(target), { recursive: true });
	fs.writeFileSync(target, text);
	return target;
};

const revision = "1";
const manifest = JSON.stringify({ version: "1.0.0" });
write("node_modules/@playwright/test/package.json", manifest);
write(
	"node_modules/playwright/lib/runner/index.js",
	`
	const fs = require("node:fs");
	const { promisify } = require("node:util");
	const readdir = promisify(fs.readdir);
	exports.discover = (directory) => readdir(directory, { withFileTypes: true });
	`,
);
write(
	"node_modules/@playwright/test/cli.js",
	`
	const fs = require("node:fs");
	const path = require("node:path");
	const { fork } = require("node:child_process");
	const { once } = require("node:events");
	const { promisify } = require("node:util");
	const { discover } = require("../../playwright/lib/runner/index.js");

	const all = { force: true, recursive: true };
	const walk = (list) => async function remove(directory) {
		for (const entry of await list(directory, { withFileTypes: true })) {
			const target = path.join(directory, entry.name);
			await (entry.isDirectory() ? remove(target) : fs.promises.unlink(target));
		}
		await fs.promises.rmdir(directory);
	};
	const forms = {
		callback: (directory) => promisify(fs.rm)(directory, all),
		promise: (directory) => fs.promises.rm(directory, all),
		sync: async (directory) => fs.rmSync(directory, all),
		walkCallback: walk((...args) => promisify(fs.readdir)(...args)),
		walkPromise: walk(fs.promises.readdir),
		walkSync: walk(async (...args) => fs.readdirSync(...args)),
	};

	async function main() {
		const parent = process.send ? "child" : "main";
		for (const base of JSON.parse(process.env.DELETED)) {
			for (const [form, remove] of Object.entries(forms)) {
				await remove(path.join(base, parent, form));
			}
		}
		if (process.send) return process.disconnect();
		const [code] = await once(fork(__filename), "exit");
		process.exitCode = code;
		const entries = await discover(process.env.LISTED);
		process.stdout.write(
			JSON.stringify({
				browsers: process.env.PLAYWRIGHT_BROWSERS_PATH,
				directories: entries
					.filter((entry) => entry.isDirectory())
					.map((entry) => entry.name),
			}),
		);
	}
	main();
	`,
);
write("node_modules/playwright/package.json", manifest);
write("node_modules/playwright-core/package.json", manifest);
write(
	"node_modules/playwright-core/browsers.json",
	JSON.stringify({ browsers: [{ name: "chromium-headless-shell", revision }] }),
);

const marker =
	"chromium/browsers/chromium_headless_shell-1/INSTALLATION_COMPLETE";
const tree = path.join(root, "deep/package/hello_test.runfiles");
const source = write(path.join("external", marker), "");
write(path.join("deep/package/hello_test.runfiles", marker), "");
const manifestFile = write(
	"deep/package/hello_test.runfiles/MANIFEST",
	`${marker}.other /dx_other\n${marker} ${source}\n`,
);

const kept = write("outside/kept.txt", "kept");
const link = (directory) => {
	fs.mkdirSync(directory, { recursive: true });
	fs.symlinkSync(
		path.dirname(kept),
		path.join(directory, "linked"),
		"junction",
	);
	return directory;
};

const FORMS = [
	"callback",
	"promise",
	"sync",
	"walkCallback",
	"walkPromise",
	"walkSync",
];

function run(manifestPath) {
	const deleted = [path.join(root, "outputs"), path.join(tree, "scratch")];
	const directories = deleted.flatMap((base) =>
		["main", "child"].flatMap((parent) =>
			FORMS.map((form) => path.join(base, parent, form)),
		),
	);
	for (const directory of directories) {
		link(directory);
		link(path.join(directory, "nested"));
	}
	const result = spawnSync(process.execPath, [runner], {
		cwd: root,
		encoding: "utf8",
		env: {
			...process.env,
			DELETED: JSON.stringify(deleted),
			DX_PLAYWRIGHT_CHROMIUM_REVISION: revision,
			DX_PLAYWRIGHT_CLOSURE_DIR: "closure",
			DX_PLAYWRIGHT_CONFIG: "playwright.config.ts",
			DX_PLAYWRIGHT_MARKER: marker,
			DX_PLAYWRIGHT_VERSION: "1.0.0",
			JS_BINARY__PATCH_NODE_FS: "0",
			JS_BINARY__RUNFILES: tree,
			LISTED: listed,
			RUNFILES_MANIFEST_FILE: manifestPath,
		},
	});
	assert.equal(fs.existsSync(kept), true);
	assert.equal(result.status, 0, result.stderr);
	assert.deepEqual(directories.filter(fs.existsSync), []);
	return JSON.parse(result.stdout);
}

const listed = link(path.join(tree, "specs"));
const real = path.join(root, "external/chromium/browsers");
const copied = path.join(tree, "chromium/browsers");

assert.deepEqual(run(manifestFile), {
	browsers: real,
	directories: ["linked"],
});
assert.equal(run("").browsers, real);

fs.writeFileSync(manifestFile, `${marker} ${path.join(root, "absent")}\n`);
assert.equal(run(manifestFile).browsers, copied);

fs.rmSync(path.join(tree, "chromium"), { recursive: true });
fs.symlinkSync(
	path.join(root, "external/chromium"),
	path.join(tree, "chromium"),
	"junction",
);
assert.equal(run(manifestFile).browsers, real);
fs.rmSync(manifestFile);
assert.equal(run("").browsers, real);
