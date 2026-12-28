export const joined: string = ["one", "two"].join(" ");

if (joined !== "one two") {
	throw new Error(`want one two, got ${joined}`);
}
