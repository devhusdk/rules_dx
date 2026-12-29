/// <reference types="node" />
import { test } from "node:test";
import { makeRow } from "../dep/dep.js";

test("makes a row", () => {
	makeRow(1);
});
