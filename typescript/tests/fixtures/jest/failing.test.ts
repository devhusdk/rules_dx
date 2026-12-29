declare function test(name: string, fn: () => void): void;
declare const expect: (actual: unknown) => {
	toBe: (expected: unknown) => void;
};

test("fails", () => {
	expect("found").toBe("hidden");
});

export {};
