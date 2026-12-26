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
	"node_modules/@playwright/test/cli.js",
	`
	const fs = require("node:fs");
	const path = require("node:path");
	const { fork } = require("node:child_process");

	function remove(directory, done) {
		fs.readdir(directory, { withFileTypes: true }, (error, entries) => {
			if (error) throw error;
			const next = () => {
				const entry = entries.pop();
				if (!entry) return fs.rmdir(directory, done);
				const target = path.join(directory, entry.name);
				entry.isDirectory() ? remove(target, next) : fs.unlink(target, next);
			};
			next();
		});
	}

	if (process.send) {
		remove(process.argv[2], () => process.disconnect());
	} else {
		fs.readdir(process.env.LISTED, { withFileTypes: true }, (error, entries) => {
			if (error) throw error;
			const directories = entries.filter((entry) => entry.isDirectory());
			remove(process.env.OUTPUTS, () => {
				fork(__filename, [process.env.SCRATCH]).on("exit", (code) => {
					process.exitCode = code;
					process.stdout.write(
						JSON.stringify({
							browsers: process.env.PLAYWRIGHT_BROWSERS_PATH,
							directories: directories.map((entry) => entry.name),
						}),
					);
				});
			});
		});
	}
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

function run(manifestPath) {
	const outputs = link(path.join(root, "outputs"));
	const scratch = link(path.join(tree, "scratch"));
	const result = spawnSync(process.execPath, [runner], {
		cwd: root,
		encoding: "utf8",
		env: {
			...process.env,
			DX_PLAYWRIGHT_CHROMIUM_REVISION: revision,
			DX_PLAYWRIGHT_CLOSURE_DIR: "closure",
			DX_PLAYWRIGHT_CONFIG: "playwright.config.ts",
			DX_PLAYWRIGHT_MARKER: marker,
			DX_PLAYWRIGHT_VERSION: "1.0.0",
			JS_BINARY__PATCH_NODE_FS: "0",
			JS_BINARY__RUNFILES: tree,
			LISTED: listed,
			OUTPUTS: outputs,
			RUNFILES_MANIFEST_FILE: manifestPath,
			SCRATCH: scratch,
		},
	});
	assert.equal(fs.existsSync(kept), true);
	assert.equal(result.status, 0, result.stderr);
	assert.equal(fs.existsSync(outputs), false);
	assert.equal(fs.existsSync(scratch), false);
	return JSON.parse(result.stdout);
}

const listed = link(path.join(tree, "specs"));
const real = path.join(root, "external/chromium/browsers");
const inTree = path.join(tree, "chromium/browsers");

assert.deepEqual(run(manifestFile), {
	browsers: real,
	directories: ["linked"],
});
assert.equal(run("").browsers, real);

fs.writeFileSync(manifestFile, `${marker} ${path.join(root, "absent")}\n`);
assert.equal(run(manifestFile).browsers, inTree);
