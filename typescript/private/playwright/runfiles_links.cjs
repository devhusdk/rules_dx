"use strict";

const fs = require("node:fs");
const path = require("node:path");

const { readdir } = fs;
const runfiles = path.resolve(
	process.env.JS_BINARY__RUNFILES || process.env.RUNFILES_DIR,
);

function inRunfiles(directory) {
	const [first] = path.relative(runfiles, directory).split(path.sep);
	return first !== ".." && !path.isAbsolute(first);
}

function followed(entry) {
	if (
		!entry.isSymbolicLink() ||
		typeof entry.name !== "string" ||
		!inRunfiles(entry.parentPath)
	) {
		return entry;
	}
	const target = fs.statSync(path.join(entry.parentPath, entry.name), {
		throwIfNoEntry: false,
	});
	if (target) {
		entry.isFile = () => target.isFile();
		entry.isDirectory = () => target.isDirectory();
		entry.isSymbolicLink = () => false;
	}
	return entry;
}

fs.readdir = function (directory, ...rest) {
	const [options, callback] = rest;
	if (!options?.withFileTypes) {
		return readdir.call(this, directory, ...rest);
	}
	return readdir.call(this, directory, options, (error, entries) =>
		callback(error, entries?.map(followed)),
	);
};

process.argv.splice(1, 1);
const [, cli] = process.argv;
const playwright = require.resolve("playwright/package.json", {
	paths: [path.dirname(cli)],
});
require(path.join(path.dirname(playwright), "lib", "runner", "index.js"));
fs.readdir = readdir;

require(cli);
