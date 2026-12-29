import { total } from "./totals.js";

declare function test(name: string, fn: () => void): void;
declare const expect: (actual: unknown) => {
	toBe: (expected: unknown) => void;
};

const SMALL_LENGTH = 3;
const SMALL_LIST = Array.from(
	{ length: SMALL_LENGTH },
	(_, index) => index + 1,
);
const SMALL_TOTAL = 6;

test("totals small lists", () => {
	expect(total(SMALL_LIST)).toBe(SMALL_TOTAL);
});
