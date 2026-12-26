import { expect, test } from "vitest";
import { greet } from "./greet";

test("greets the name of the setup file", () => {
	expect(greet(String(Reflect.get(globalThis, "subject")))).toBe(
		"hello vitest",
	);
});

test("reads the snapshot of the TypeScript file", () => {
	expect({ greeting: greet("snapshot") }).toMatchSnapshot();
});
