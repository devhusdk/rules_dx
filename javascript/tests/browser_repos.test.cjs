"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const runfiles = process.env.JS_BINARY__RUNFILES || process.env.RUNFILES_DIR;
const fetched = (query) => [
	...new Set(
		fs
			.readFileSync(path.resolve(runfiles, process.env[query]), "utf8")
			.split("\n")
			.map((label) =>
				/(dx_playwright_(?:chromium|firefox|webkit))_\w+\/\//.exec(label),
			)
			.filter(Boolean)
			.map((found) => found[1]),
	),
];

test("a Chromium only test depends on no Firefox or WebKit repository", () => {
	assert.deepEqual(fetched("DX_CHROMIUM_TEST_DEPS"), [
		"dx_playwright_chromium",
	]);
});

test("a Firefox test depends on the Firefox repositories alone", () => {
	assert.deepEqual(fetched("DX_FIREFOX_TEST_DEPS"), ["dx_playwright_firefox"]);
});

test("a WebKit test depends on the WebKit repositories alone", () => {
	assert.deepEqual(fetched("DX_WEBKIT_TEST_DEPS"), ["dx_playwright_webkit"]);
});
