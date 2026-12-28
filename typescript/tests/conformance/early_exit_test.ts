declare function test(name: string, fn: () => void): void;
declare const process: {
	env: Record<string, string | undefined>;
	exit: (code: number) => never;
};

test("exits before the suite ends", () => {
	if (process.env.EXIT_EARLY) {
		process.exit(0);
	}
});
