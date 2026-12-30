"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const runfiles = process.env.JS_BINARY__RUNFILES || process.env.RUNFILES_DIR;
const resolve = (rlocation) => path.resolve(runfiles, rlocation);
const pins = require(resolve(process.env.DX_PLAYWRIGHT_PINS));

const pinned = {
	browserVersion: process.env.DX_PLAYWRIGHT_CHROMIUM_VERSION,
	revision: process.env.DX_PLAYWRIGHT_CHROMIUM_REVISION,
	version: process.env.DX_PLAYWRIGHT_VERSION,
};
const found = pins.installed(process.cwd());

assert.deepEqual(found, pinned);
assert.equal(pins.mismatch(pinned.revision, found), null);
assert.equal(
	pins.revision(
		`/x/browsers/chromium_headless_shell-${pinned.revision}/INSTALLATION_COMPLETE`,
	),
	pinned.revision,
);
assert.equal(
	pins.mismatch("1", { revision: "9999", version: "9.9.9" }),
	"this build has Chromium headless shell revision 1, " +
		"but the installed @playwright/test 9.9.9 needs revision 9999; " +
		'add playwright.from_lock(lock = "//:pnpm-lock.yaml") for the lock that installs it to MODULE.bazel',
);

const missing = (browser) =>
	`Error: browserType.launch: Executable doesn't exist at /x/runfiles/repo/browsers/${browser}/run`;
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
