/// <reference types="node" />
import { total } from "./app.js";

import { test } from "node:test";

function equal(actual: unknown, expected: unknown): void {
	if (actual !== expected) {
		throw new Error(`want ${String(expected)} got ${String(actual)}`);
	}
}

const sum = 6;

test("totals small lists", () => {
	equal(total([1, 2, 2, 1]), sum);
});
