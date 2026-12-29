"use strict";
const relative = require("./folder.cjs");
const alias = require("@/folder.cjs");

test("an imported file finds the files that the test finds", () => {
	expect(relative.folder).toBe(__dirname);
});

test("an alias and a relative path load the same file once", () => {
	expect(alias).toBe(relative);
});
