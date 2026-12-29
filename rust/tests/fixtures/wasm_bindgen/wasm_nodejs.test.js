import { test } from "node:test";
import assert from "node:assert/strict";
import { greet } from "./wasm_hello_nodejs_bindgen/wasm_hello_nodejs.js";

test("imports the nodejs bindings from a type module package", () => {
	assert.equal(greet("dx"), "Hello from wasm, dx!");
});
