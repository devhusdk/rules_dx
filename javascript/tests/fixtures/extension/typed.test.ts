/// <reference types="node" />
import { strictEqual } from "node:assert";
import { createRequire } from "node:module";
import { test } from "node:test";

const load = createRequire(import.meta.url);
const addon = load("./hello.node") as typeof import("./hello.node");

test("adds in C++ from TypeScript", () => {
	strictEqual(addon.add(2, 3), 5);
});
