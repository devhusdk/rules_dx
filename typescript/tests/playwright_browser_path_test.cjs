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
	"process.stdout.write(process.env.PLAYWRIGHT_BROWSERS_PATH);",
);
write("node_modules/playwright/package.json", manifest);
write("node_modules/playwright-core/package.json", manifest);
write(
	"node_modules/playwright-core/browsers.json",
	JSON.stringify({ browsers: [{ name: "chromium-headless-shell", revision }] }),
);

const marker =
	"chromium/browsers/chromium_headless_shell-1/INSTALLATION_COMPLETE";
const fetched = write(path.join("external", marker), "");
const linked = path.join(root, "deep/package/hello_test.runfiles", marker);
fs.mkdirSync(path.dirname(linked), { recursive: true });
fs.symlinkSync(fetched, linked, "file");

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
		JS_BINARY__RUNFILES: path.join(root, "deep/package/hello_test.runfiles"),
	},
});

assert.equal(result.status, 0, result.stderr);
assert.equal(result.stdout, path.join(root, "external/chromium/browsers"));
