"use strict";

const childProcess = require("node:child_process");
const fs = require("node:fs");
const { syncBuiltinESMExports } = require("node:module");
const path = require("node:path");

const { PLAYWRIGHT_BROWSERS_PATH: browsers, DX_PLAYWRIGHT_CLOSURE: closure } =
	process.env;

const SHEBANG = "#!";

function isScript(command) {
	const start = Buffer.alloc(SHEBANG.length);
	const file = fs.openSync(command, "r");
	try {
		fs.readSync(file, start, 0, start.length, 0);
	} finally {
		fs.closeSync(file);
	}
	return start.toString("latin1") === SHEBANG;
}

function libraries(command) {
	return isScript(command)
		? { DX_PLAYWRIGHT_CLOSURE: closure }
		: { LD_LIBRARY_PATH: closure };
}

if (browsers && closure) {
	const { spawn } = childProcess;
	childProcess.spawn = function (command, args, options, ...rest) {
		if (
			typeof command !== "string" ||
			!command.startsWith(browsers + path.sep)
		) {
			return spawn.call(this, command, args, options, ...rest);
		}
		const given = Array.isArray(args) ? options : args;
		const env = { ...(given?.env || process.env), ...libraries(command) };
		return spawn.call(this, command, Array.isArray(args) ? args : [], {
			...given,
			env,
		});
	};
	syncBuiltinESMExports();
}
