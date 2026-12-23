"use strict";

const { createRequire } = require("node:module");
const path = require("node:path");

const [node, , target, ...rest] = process.argv;
if (!target) {
	process.stderr.write(
		"usage: fuzz_driver.cjs <fuzz target> [libFuzzer arguments]\n",
	);
	process.exit(2);
}

const cli = createRequire(path.resolve(target)).resolve(
	"@jazzer.js/core/dist/cli.js",
);
process.argv = [node, cli, target, "--", ...rest];
require(cli);
