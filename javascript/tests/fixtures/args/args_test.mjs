import { existsSync, readFileSync } from "node:fs";
import { join, isAbsolute } from "node:path";

const args = process.argv.slice(2);
if (args.length !== 2 || args[0] !== "--marker") {
	process.stderr.write(`want --marker <path>, got ${JSON.stringify(args)}\n`);
	process.exit(1);
}
const [, rel] = args;
const roots = [
	process.cwd(),
	process.env.RUNFILES_DIR && join(process.env.RUNFILES_DIR, "_main"),
	process.env.JS_BINARY__RUNFILES &&
		join(process.env.JS_BINARY__RUNFILES, "_main"),
].filter(Boolean);
const candidates = isAbsolute(rel) ? [rel] : roots.map((r) => join(r, rel));
const found = candidates.find((p) => existsSync(p));
if (!found) {
	process.stderr.write(
		`cannot open ${rel}; tried ${JSON.stringify(candidates)}\n`,
	);
	process.exit(1);
}
if (readFileSync(found, "utf8") !== "dx args marker\n") {
	process.stderr.write("unexpected marker contents\n");
	process.exit(1);
}
