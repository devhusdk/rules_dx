declare function test(name: string, fn: () => void): void;
declare const expect: (actual: unknown) => {
	toBe: (expected: unknown) => void;
};

test("passes", () => {
	expect(1).toBe(1);
});

export {};
