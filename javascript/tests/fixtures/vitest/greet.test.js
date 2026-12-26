import { greet, shout } from "@/greet.js";
import { describe, expect, test } from "vitest";

describe("greetings", () => {
	test.each([
		[greet, "hello vitest"],
		[shout, "HELLO VITEST"],
	])("%o", (greeting, expected) => {
		expect(greeting(globalThis.subject)).toBe(expected);
	});
});
