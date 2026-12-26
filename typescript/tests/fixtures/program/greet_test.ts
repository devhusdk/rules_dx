/// <reference types="node" />
import { greeting } from "./greet.js";

import { readFileSync } from "node:fs";
import { test } from "node:test";

test("a program runs and can be imported", () => {
	const printed = readFileSync(new URL("printed.txt", import.meta.url), "utf8");
	if (printed !== `${greeting}\n`) {
		throw new Error(`the program printed ${JSON.stringify(printed)}`);
	}
});
