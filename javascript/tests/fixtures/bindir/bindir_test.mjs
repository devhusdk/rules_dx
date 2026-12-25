import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

test("a test gets the output directory it was built into", () => {
	assert.equal(process.env.JS_BINARY__BINDIR, process.env.WANT_BINDIR);
});

test("a tool gets its own output directory, not that of the action", () => {
	const text = readFileSync(new URL("tool.txt", import.meta.url), "utf8");
	const [tool, bindir] = text.trimEnd().split("\n");
	assert.match(bindir, /^bazel-out\/[^/]+\/bin$/);
	assert.ok(tool.startsWith(`${bindir}/`), text);
});
