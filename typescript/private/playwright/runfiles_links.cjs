"use strict";

const fs = require("node:fs");
const path = require("node:path");

const { readdir } = fs;

function followed(entry) {
	if (!entry.isSymbolicLink() || typeof entry.name !== "string") {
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
