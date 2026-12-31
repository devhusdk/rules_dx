<<<<<<< Updated upstream
import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";
=======
import fs, { syncBuiltinESMExports } from "node:fs";
>>>>>>> Stashed changes
import { basename, join, relative, resolve } from "node:path";

const CONFIG = /^(?:svelte|vite)\.config\.[cm]?[jt]s$/;

const declared = JSON.parse(process.env.DX_SVELTE_CONFIGS).flatMap((config) => [
	resolve(config),
	fs.realpathSync(config),
]);

const isHidden = (path) =>
	CONFIG.test(basename(String(path))) &&
	!declared.some((config) => relative(config, String(path)) === "");

const visible = (directory, entries) =>
	entries.filter(
		(entry) => !isHidden(join(String(directory), entry.name ?? entry)),
	);

const { existsSync, readdir, readdirSync } = fs;
fs.existsSync = (path) => existsSync(path) && !isHidden(path);
fs.readdirSync = (path, ...rest) => visible(path, readdirSync(path, ...rest));
fs.readdir = (path, ...rest) => {
	const done = rest.pop();
	readdir(path, ...rest, (error, entries) =>
		done(error, error ? entries : visible(path, entries)),
	);
};
syncBuiltinESMExports();
