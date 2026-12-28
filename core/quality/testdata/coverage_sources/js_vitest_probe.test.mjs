import { expect, test } from "vitest";
import { greeting } from "./js_probe.cjs";

test("greets", () => {
	expect(greeting()).toBe("good day");
});
