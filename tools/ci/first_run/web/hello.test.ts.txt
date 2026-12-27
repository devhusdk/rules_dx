import { expect, test } from "vitest";
import { greet } from "./hello.js";

test("greets", () => {
	expect(greet("world")).toBe("Hello, world!");
});
