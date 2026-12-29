/// <reference types="node" />
import { strictEqual } from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "node:test";

const load = createRequire(import.meta.url);
const addon = load("./hello.node") as typeof import("./hello.node");

const left = 2;
const right = 3;

test("adds in C++ from TypeScript", () => {
	strictEqual(addon.add(left, right), left + right);
});
