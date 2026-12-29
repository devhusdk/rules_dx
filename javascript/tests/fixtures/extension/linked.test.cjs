"use strict";
const assert = require("node:assert/strict");
const test = require("node:test");
const { answer } = require("./linked.node");

const expected = 42;

test("loads a linked library", () => {
	assert.equal(answer(), expected);
});
