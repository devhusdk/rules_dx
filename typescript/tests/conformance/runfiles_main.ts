/// <reference types="node" />
import { readFileSync } from "node:fs";

declare const process: {
	argv: [string, string, string];
	env: { JS_BINARY__RUNFILES: string };
	stdout: { write: (text: string) => void };
};

const text = readFileSync(
	`${process.env.JS_BINARY__RUNFILES}/${process.argv[2]}`,
	"utf8",
);
process.stdout.write(`${text.trim()}\n`);
