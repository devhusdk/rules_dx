"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const { installed, mismatch, revision } = require("../private/browser_env.cjs");

const project = (packages) => {
	const root = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "project-"));
	const write = (name, file, value) => {
		const directory = path.join(root, "node_modules", name);
		fs.mkdirSync(directory, { recursive: true });
		fs.writeFileSync(path.join(directory, file), JSON.stringify(value));
	};
	for (const [name, version] of Object.entries(packages)) {
		write(name, "package.json", { version });
	}
	write("playwright-core", "browsers.json", {
		browsers: [
			{
				name: "chromium-headless-shell",
				revision: "7",
				browserVersion: "1.2",
			},
		],
	});
	return root;
};

const base = { playwright: "1.0.0", "playwright-core": "1.0.0" };
const cases = [
	{
		packages: { "@playwright/test": "2.0.0", "@vitest/browser": "3.0.0" },
		name: "@playwright/test",
		version: "2.0.0",
	},
	{
		packages: {
			"@vitest/browser": "3.0.0",
			"@vitest/browser-playwright": "4.0.0",
		},
		name: "@vitest/browser-playwright",
		version: "4.0.0",
	},
	{
		packages: { "@vitest/browser": "3.0.0" },
		name: "@vitest/browser",
		version: "3.0.0",
	},
];
for (const { packages, name, version } of cases) {
	assert.deepEqual(installed(project({ ...base, ...packages })), {
		name,
		version,
		revision: "7",
		browserVersion: "1.2",
	});
}
assert.throws(
	() => installed(project(base)),
	/install @playwright\/test or @vitest\/browser-playwright or @vitest\/browser/,
);

assert.equal(
	revision("/x/chromium_headless_shell-7/INSTALLATION_COMPLETE"),
	"7",
);
const found = {
	name: "@vitest/browser-playwright",
	version: "4.0.0",
	revision: "7",
};
assert.equal(mismatch("7", found), null);
assert.equal(
	mismatch("1", found),
	"this build has Chromium headless shell revision 1, " +
		"but the installed @vitest/browser-playwright 4.0.0 needs revision 7; " +
		'add playwright.from_lock(lock = "//:pnpm-lock.yaml") for the lock that installs it to MODULE.bazel',
);
