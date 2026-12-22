import { readFileSync } from "node:fs";

const text = readFileSync(
	`${process.env.JS_BINARY__RUNFILES}/${process.argv[2]}`,
	"utf8",
);
process.stdout.write(`${text.trim()}\n`);
