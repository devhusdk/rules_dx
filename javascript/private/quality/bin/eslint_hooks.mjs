import * as nodeModule from "node:module";
import fs from "node:fs";
import {
	basename,
	dirname,
	isAbsolute,
	join,
	relative,
	resolve,
	sep,
} from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const require = nodeModule.createRequire(import.meta.url);
const MANAGED = require("./eslint_packages.json");
const NOT_FOUND = ["ERR_MODULE_NOT_FOUND", "MODULE_NOT_FOUND"];

if (typeof nodeModule.registerHooks !== "function") {
	process.stderr.write(
		`eslint: node ${process.version} lacks module.registerHooks; dx needs node 22.15 or newer\n`,
	);
	process.exit(2);
}

const managed = (specifier) =>
	MANAGED.some(
		(name) => specifier === name || specifier.startsWith(`${name}/`),
	);

const { realpathSync } = fs;
let linkedRoot;
let workspace;

export const rebase = () => {
	const { DX_CONFIG_PACKAGE: link, DX_CONFIG_PACKAGE_PATH: linkPath } =
		process.env;
	linkedRoot = link?.slice(0, -linkPath.length);
	workspace = realpathSync(process.cwd());
};
rebase();

const behindStagedLink = (path) => {
	const file = resolve(path instanceof URL ? fileURLToPath(path) : `${path}`);
	const inside = relative(workspace, file);
	if (isAbsolute(inside)) {
		return path;
	}
	const parts = inside.split(sep);
	let at = workspace;
	for (const [index, part] of parts.entries()) {
		if (part === "..") {
			return path;
		}
		at = join(at, part);
		if (fs.lstatSync(at, { throwIfNoEntry: false })?.isSymbolicLink()) {
			const target = resolve(dirname(at), fs.readlinkSync(at));
			return join(target, ...parts.slice(index + 1));
		}
	}
	return path;
};

const fromStagedLink =
	(realpath) =>
	(path, ...options) =>
		realpath(behindStagedLink(path), ...options);

// Why: the rules_js guard only checks a path that starts in the exec root. An npm package in the scratch is a link into the exec root, so without this step its real path leads out of the sandbox, to packages that are no input.
fs.realpathSync = Object.assign(fromStagedLink(realpathSync), {
	native: fromStagedLink(realpathSync.native),
});
nodeModule.syncBuiltinESMExports();

const workspacePath = (url) => {
	if (!url?.startsWith("file:")) {
		return null;
	}
	const file = fileURLToPath(url);
	const path = relative(
		workspace,
		join(realpathSync(dirname(file)), basename(file)),
	);
	const outside =
		isAbsolute(path) ||
		path.split(sep).some((part) => part === ".." || part === "node_modules");
	return outside ? null : path;
};

const importedPackage = (specifier) =>
	/^(?:@[^/:]+\/)?[^./#@:][^/:]*(?=\/|$)/.exec(specifier)?.[0];

const notFound = (error) => NOT_FOUND.includes(error?.code);

nodeModule.registerHooks({
	resolve(specifier, context, nextResolve) {
		const name = importedPackage(specifier);
		const ours = managed(specifier);
		const importer =
			name && !ours && !nodeModule.isBuiltin(specifier)
				? workspacePath(context.parentURL)
				: null;
		if (importer && linkedRoot) {
			try {
				const parentURL = pathToFileURL(join(linkedRoot, importer)).href;
				return nextResolve(specifier, { ...context, parentURL });
			} catch (error) {
				if (!notFound(error)) {
					throw error;
				}
			}
		}
		try {
			return nextResolve(specifier, context);
		} catch (error) {
			if (!notFound(error)) {
				throw error;
			}
			if (ours) {
				// Why: node 22 ignores a changed parentURL for require, such as the one a plugin makes from the working directory to find the parser.
				if (context.conditions.includes("require")) {
					const url = pathToFileURL(require.resolve(specifier)).href;
					return { url, shortCircuit: true };
				}
				return nextResolve(specifier, {
					...context,
					parentURL: import.meta.url,
				});
			}
			if (importer) {
				error.message = `${importer.replaceAll(sep, "/")} imports ${name}, which dx cannot find. Add ${name} to package.json, update the lockfile and run \`dx generate\`.`;
			}
			throw error;
		}
	},
});
