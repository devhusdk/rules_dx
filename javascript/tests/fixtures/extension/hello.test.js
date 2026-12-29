const assert = require("node:assert");
const test = require("node:test");
const { add } = require("./hello.node");

test("adds in C++", () => {
    assert.strictEqual(add(2, 3), 5);
});
