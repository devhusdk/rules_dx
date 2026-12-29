const assert = require("node:assert");
const test = require("node:test");
const { answer } = require("./linked.node");

test("loads a linked library", () => {
    assert.strictEqual(answer(), 42);
});
