import assert from "node:assert";
import { createRequire } from "node:module";
import test from "node:test";

const { add } = createRequire(import.meta.url)("./hello.node");

test("adds in C++ from a module", () => {
    assert.strictEqual(add(2, 3), 5);
});
