"use strict";

const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");
const browser = require("../../../javascript/private/browser_env.cjs");
const pins = require("./pins.cjs");

const extra = process.argv.slice(2);
const { DX_PLAYWRIGHT_CONFIG: configPath, DX_PLAYWRIGHT_APP: appPath } =
	process.env;
const runfiles = process.env.JS_BINARY__RUNFILES || process.env.RUNFILES_DIR;
const resolve = (rlocation) => path.resolve(runfiles, rlocation);

function main() {
	const cli = require.resolve("@playwright/test/cli", {
		paths: [process.cwd()],
	});
	const config = resolve(configPath);
	const { added, rejection } = browser.browserEnv(process.env, process.cwd());
	if (rejection) {
		process.stderr.write(`${rejection}\n`);
		process.exit(1);
	}
	const outputs = process.env.TEST_UNDECLARED_OUTPUTS_DIR;
	const env = {
		...process.env,
		...added,
		PLAYWRIGHT_JUNIT_OUTPUT_FILE: process.env.XML_OUTPUT_FILE,
	};
	if (added.DX_PLAYWRIGHT_CLOSURE) {
		env.NODE_OPTIONS = [
			process.env.NODE_OPTIONS,
			"--require",
			JSON.stringify(browser.CHROMIUM_ENV),
		]
			.filter(Boolean)
			.join(" ");
	}
	if (appPath) {
		env.DX_PLAYWRIGHT_APP = resolve(appPath);
	}
	const args = [
		path.join(__dirname, "runfiles_links.cjs"),
		cli,
		"test",
		"--config",
		config,
		"--reporter",
		"junit,line",
		"--trace",
		"retain-on-failure",
	];
	if (outputs) {
		args.push("--output", path.join(outputs, "playwright"));
	}
	const result = spawnSync(process.execPath, args.concat(extra), {
		env,
		stdio: "inherit",
	});
	const report = process.env.XML_OUTPUT_FILE;
	if (result.status !== 0 && report && fs.existsSync(report)) {
		const hint = pins.unpinned(fs.readFileSync(report, "utf8"));
		if (hint) {
			process.stderr.write(`${hint}\n`);
		}
	}
	process.exit(result.status === null ? 1 : result.status);
}

main();
