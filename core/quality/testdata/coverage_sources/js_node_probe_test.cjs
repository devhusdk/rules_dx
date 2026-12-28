"use strict";
const assert = require("node:assert/strict");
const { greeting } = require("./js_probe.cjs");
const { expected } = require("./js_support.cjs");

assert.strictEqual(greeting(), expected());
