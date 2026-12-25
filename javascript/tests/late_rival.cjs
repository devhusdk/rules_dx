"use strict";
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");

const { DX_JS_RIVAL, NODE_OPTIONS: _hook, ...env } = process.env;
const { renameSync, rmSync } = fs;

function rivalFirst(original) {
	return (...args) => {
		Object.assign(fs, { renameSync, rmSync });
		const [program, ...command] = JSON.parse(DX_JS_RIVAL);
		const { stdout } = spawnSync(program, command, { encoding: "utf8", env });
		const [root] = stdout.split("\n");
		fs.writeFileSync(path.join(root, "rival"), "");
		return original(...args);
	};
}

Object.assign(fs, {
	renameSync: rivalFirst(renameSync),
	rmSync: rivalFirst(rmSync),
});
