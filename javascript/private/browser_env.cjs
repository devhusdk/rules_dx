"use strict";

const fs = require("node:fs");
const path = require("node:path");

const ENGINES = {
	chromium: {
		download: "chromium-headless-shell",
		folder: "chromium_headless_shell-",
		title: "Chromium headless shell",
		tag: "",
	},
	firefox: {
		download: "firefox",
		folder: "firefox-",
		title: "Firefox",
		tag: ', browsers = ["firefox"]',
	},
	webkit: {
		download: "webkit",
		folder: "webkit-",
		title: "WebKit",
		tag: ', browsers = ["webkit"]',
	},
};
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
	const revisions = {};
	for (const [engine, { download }] of Object.entries(ENGINES)) {
		revisions[engine] = browsers.find(
			(browser) => browser.name === download,
		)?.revision;
	}
	return {
		name,
		version: JSON.parse(fs.readFileSync(file, "utf8")).version,
		browserVersion: browsers.find(
			(browser) => browser.name === ENGINES.chromium.download,
		)?.browserVersion,
		revisions,
	};
}

function downloaded(marker) {
	const folder = path.basename(path.dirname(marker));
	const engine = Object.keys(ENGINES).find((name) =>
		folder.startsWith(ENGINES[name].folder),
	);
	return { engine, revision: folder.slice(ENGINES[engine].folder.length) };
}

function mismatch({ engine, revision }, found) {
	if (found.revisions[engine] === revision) {
		return null;
	}
	const { title, tag } = ENGINES[engine];
	return (
		`this build has ${title} revision ${revision}, ` +
		`but the installed ${found.name} ${found.version} needs revision ${found.revisions[engine]}; ` +
		`add playwright.from_lock(lock = "//:pnpm-lock.yaml"${tag}) for the lock that installs it to MODULE.bazel`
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

function together(directories, tmp) {
	const [first, ...rest] = directories;
	if (rest.length === 0) {
		return path.dirname(first);
	}
	const joined = fs.mkdtempSync(path.join(tmp, "browsers-"));
	for (const directory of directories) {
		fs.symlinkSync(
			directory,
			path.join(joined, path.basename(directory)),
			"junction",
		);
	}
	return joined;
}

function graphics(directory, env) {
	if (directory === undefined) {
		return {};
	}
	const closure = path.join(
		path.dirname(path.dirname(directory)),
		env.DX_PLAYWRIGHT_CLOSURE_DIR,
	);
	const vendor = path.join(closure, "egl", "mesa.json");
	if (!fs.existsSync(vendor)) {
		return {};
	}
	return {
		LIBGL_DRIVERS_PATH: path.join(closure, "lib"),
		__EGL_VENDOR_LIBRARY_FILENAMES: vendor,
	};
}

function browserEnv(env, from) {
	const markers = env.DX_PLAYWRIGHT_MARKERS.split(" ").map((marker) =>
		fetched(marker, env),
	);
	const found = installed(from);
	for (const marker of markers) {
		const rejection = mismatch(downloaded(marker), found);
		if (rejection) {
			return { rejection };
		}
	}
	const directories = markers.map((marker) => path.dirname(marker));
	const added = {
		PLAYWRIGHT_BROWSERS_PATH: together(directories, env.TEST_TMPDIR),
	};
	const closures = directories
		.map((directory) =>
			path.join(
				path.dirname(path.dirname(directory)),
				env.DX_PLAYWRIGHT_CLOSURE_DIR,
				"lib",
			),
		)
		.filter((closure) => fs.existsSync(closure));
	if (closures.length > 0) {
		added.DX_PLAYWRIGHT_CLOSURE = closures.join(path.delimiter);
	}
	const engines = markers.map((marker) => downloaded(marker).engine);
	if (engines.some((engine) => engine !== "chromium")) {
		added.PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS = "1";
	}
	Object.assign(added, graphics(directories[engines.indexOf("webkit")], env));
	return { added };
}

module.exports = {
	CHROMIUM_ENV,
	browserEnv,
	downloaded,
	installed,
	mismatch,
};
