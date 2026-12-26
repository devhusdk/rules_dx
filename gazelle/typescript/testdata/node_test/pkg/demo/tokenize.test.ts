import test from "node:test";
import assert from "node:assert/strict";
import { tokenize } from "./tokenize.js";

test("splits words", () => {
	assert.deepEqual(tokenize("a b"), ["a", "b"]);
});
