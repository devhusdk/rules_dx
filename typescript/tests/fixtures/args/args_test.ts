/// <reference types="node" />
// Fails unless the wrapped test receives exactly `--marker <path>` and the
// file holds "dx args marker". See javascript/tests/fixtures/args for the
// path-resolution notes.
import { existsSync, readFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";

declare const process: {
	argv: string[];
	env: Record<string, string | undefined>;
	stderr: { write: (text: string) => void };
	cwd: () => string;
	exit: (code: number) => never;
};

const args: string[] = process.argv.slice(2);
if (args.length !== 2 || args[0] !== "--marker") {
	process.stderr.write(`want --marker <path>, got ${JSON.stringify(args)}\n`);
	process.exit(1);
}
const rel: string = args[1];
const roots: string[] = [
	process.cwd(),
	process.env.RUNFILES_DIR ? join(process.env.RUNFILES_DIR, "_main") : "",
	process.env.JS_BINARY__RUNFILES
		? join(process.env.JS_BINARY__RUNFILES, "_main")
		: "",
].filter((r) => r !== "");
const candidates: string[] = isAbsolute(rel)
	? [rel]
	: roots.map((r) => join(r, rel));
const found = candidates.find((p) => existsSync(p));
if (found === undefined) {
	process.stderr.write(
		`cannot open ${rel}; tried ${JSON.stringify(candidates)}\n`,
	);
	process.exit(1);
}
if (readFileSync(found, "utf8") !== "dx args marker\n") {
	process.stderr.write("unexpected marker contents\n");
	process.exit(1);
}
