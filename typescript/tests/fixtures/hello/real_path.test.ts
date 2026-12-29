/// <reference types="node" />
import { hello } from "./hello.js";

import { test } from "node:test";

function equal(actual: unknown, expected: unknown): void {
	if (actual !== expected) {
		throw new Error(`want ${String(expected)} got ${String(actual)}`);
	}
}

test("greets by name", () => {
	equal(hello("world"), "hello world");
});
