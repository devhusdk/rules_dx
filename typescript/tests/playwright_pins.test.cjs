"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const runfiles = process.env.JS_BINARY__RUNFILES || process.env.RUNFILES_DIR;
const resolve = (rlocation) => path.resolve(runfiles, rlocation);
const pins = require(resolve(process.env.DX_PLAYWRIGHT_PINS));
const browser = require("../../javascript/private/browser_env.cjs");

const pinned = {
	browserVersion: process.env.DX_PLAYWRIGHT_CHROMIUM_VERSION,
	revisions: {
		chromium: process.env.DX_PLAYWRIGHT_CHROMIUM_REVISION,
		firefox: process.env.DX_PLAYWRIGHT_FIREFOX_REVISION,
		webkit: process.env.DX_PLAYWRIGHT_WEBKIT_REVISION,
	},
	version: process.env.DX_PLAYWRIGHT_VERSION,
};
const found = browser.installed(process.cwd());

assert.deepEqual(found, { name: "@playwright/test", ...pinned });
for (const [engine, revision] of Object.entries(pinned.revisions)) {
	assert.equal(browser.mismatch({ engine, revision }, found), null);
}

const missing = (install) =>
	`Error: browserType.launch: Executable doesn't exist at /x/runfiles/repo/browsers/${install}/run`;
assert.equal(pins.unpinned(missing("chromium_headless_shell-1/shell")), null);
assert.equal(
	pins.unpinned(missing("webkit-2/minibrowser") + missing("firefox-3/firefox")),
	"typescript_playwright_test has only Chromium, not firefox or webkit: " +
		"remove those projects from the config, or pass --project; `playwright install` has no effect here",
);

const declared = JSON.parse(
	fs.readFileSync(resolve(process.env.DX_PACKAGE_JSON), "utf8"),
);
assert.equal(declared.devDependencies["@playwright/test"], pinned.version);
