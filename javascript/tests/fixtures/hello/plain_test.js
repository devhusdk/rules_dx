import { test } from "node:test";
import assert from "node:assert/strict";
import { hello } from "./hello.js";

test("greets by name", () => {
	assert.equal(hello("world"), "hello world");
});
