import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
	add,
	add_via_snippet,
	greet,
	initSync,
} from "./wasm_hello_web_bindgen/wasm_hello_web.js";

const bytes = readFileSync(
	new URL("./wasm_hello_web_bindgen/wasm_hello_web_bg.wasm", import.meta.url),
);
initSync({ module: bytes });

const sum = { left: 40, right: 2, total: 42 };

test("calls greet through the generated bindings", () => {
	assert.equal(greet("dx"), "Hello from wasm, dx!");
});

test("calls add through the generated bindings", () => {
	assert.equal(add(sum.left, sum.right), sum.total);
});

test("calls into the snippet through the generated bindings", () => {
	assert.equal(add_via_snippet(sum.left, sum.right), sum.total);
});
