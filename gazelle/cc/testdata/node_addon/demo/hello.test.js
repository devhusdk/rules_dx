const test = require("node:test");
const assert = require("node:assert");

test("returns the answer", () => {
  assert.strictEqual(require("./hello.node"), 42);
});
