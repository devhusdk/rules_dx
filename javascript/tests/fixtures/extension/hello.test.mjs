import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";

const { add } = createRequire(import.meta.url)("./hello.node");

const left = 2;
const right = 3;

test("adds in C++ from a module", () => {
	assert.equal(add(left, right), left + right);
});
