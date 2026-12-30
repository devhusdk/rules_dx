"use strict";

const fs = require("node:fs");
const path = require("node:path");

const SHELL = "chromium-headless-shell";
const PACKAGES = [
	"@playwright/test",
	"@vitest/browser-playwright",
	"@vitest/browser",
];
const CHROMIUM_ENV = path.join(__dirname, "chromium_env.cjs");

function packageFile(name, from) {
	return require.resolve(`${name}/package.json`, { paths: [from] });
}

function installedPackage(from) {
	for (const name of PACKAGES) {
		try {
			return { name, file: packageFile(name, from) };
		} catch (error) {
			if (error.code !== "MODULE_NOT_FOUND") {
				throw error;
			}
		}
	}
	throw new Error(`install ${PACKAGES.join(" or ")} to run a browser test`);
}

function installed(from) {
	const { name, file } = installedPackage(from);
	const playwright = packageFile("playwright", path.dirname(file));
	const core = packageFile("playwright-core", path.dirname(playwright));
	const { browsers } = JSON.parse(
		fs.readFileSync(path.join(path.dirname(core), "browsers.json"), "utf8"),
	);
	const shell = browsers.find((browser) => browser.name === SHELL);
	return {
		name,
		version: JSON.parse(fs.readFileSync(file, "utf8")).version,
		revision: shell ? shell.revision : undefined,
		browserVersion: shell ? shell.browserVersion : undefined,
	};
}

function revision(marker) {
	const folder = path.basename(path.dirname(marker));
	return folder.slice(folder.lastIndexOf("-") + 1);
}

function mismatch(downloaded, found) {
	if (found.revision === downloaded) {
		return null;
	}
	return (
		`this build has Chromium headless shell revision ${downloaded}, ` +
		`but the installed ${found.name} ${found.version} needs revision ${found.revision}; ` +
		'add playwright.from_lock(lock = "//:pnpm-lock.yaml") for the lock that installs it to MODULE.bazel'
	);
}

function fetched(rlocation, env) {
	const runfiles = env.JS_BINARY__RUNFILES || env.RUNFILES_DIR;
	const manifest =
		env.RUNFILES_MANIFEST_FILE || path.join(runfiles, "MANIFEST");
	if (fs.existsSync(manifest)) {
		const entry = fs
			.readFileSync(manifest, "utf8")
			.split(/\r?\n/)
			.find((line) => line.startsWith(`${rlocation} `));
		const source = entry?.slice(rlocation.length + 1);
		if (source && fs.existsSync(source)) {
			return path.resolve(source);
		}
	}
	return fs.realpathSync(path.resolve(runfiles, rlocation));
}

function browserEnv(env, from) {
	const marker = fetched(env.DX_PLAYWRIGHT_MARKER, env);
	const rejection = mismatch(revision(marker), installed(from));
	if (rejection) {
		return { rejection };
	}
	const shell = path.dirname(path.dirname(marker));
	const added = { PLAYWRIGHT_BROWSERS_PATH: shell };
	const closure = path.join(
		path.dirname(shell),
		env.DX_PLAYWRIGHT_CLOSURE_DIR,
		"lib",
	);
	if (fs.existsSync(closure)) {
		added.DX_PLAYWRIGHT_CLOSURE = closure;
	}
	return { added };
}

module.exports = { CHROMIUM_ENV, browserEnv, installed, mismatch, revision };
