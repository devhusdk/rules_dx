import { expect, test } from "vitest";
import { greet } from "./greet.js";

test("greets", () => {
	expect(greet("you")).toBe("hello you");
});
