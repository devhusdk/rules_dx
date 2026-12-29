import assert from "node:assert/strict";
import { test } from "node:test";
import { shared } from "./shared.js";

test("reads the shared module", () => {
	assert.equal(shared, "shared");
});
