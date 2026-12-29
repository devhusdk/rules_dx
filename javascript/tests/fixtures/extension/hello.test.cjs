"use strict";
const assert = require("node:assert/strict");
const test = require("node:test");
const { add } = require("./hello.node");

const left = 2;
const right = 3;

test("adds in C++", () => {
	assert.equal(add(left, right), left + right);
});
