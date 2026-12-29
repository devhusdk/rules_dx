import assert from "node:assert/strict";
import { test } from "node:test";

test("compiles the JSX a config preserves", () => {
	assert.equal((<p>hi</p>).type, "p");
});
