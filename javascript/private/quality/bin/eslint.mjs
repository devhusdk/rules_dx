import * as nodeModule from "node:module";
import { realpathSync } from "node:fs";
import { basename, dirname, isAbsolute, join, relative, sep } from "node:path";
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

const { DX_CONFIG_PACKAGE: link, DX_CONFIG_PACKAGE_PATH: linkPath } =
	process.env;
const linkedRoot = link?.slice(0, -linkPath.length);
const workspace = realpathSync(process.cwd());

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

const eslintRoot = dirname(require.resolve("eslint/package.json"));
await import(pathToFileURL(join(eslintRoot, "bin", "eslint.js")).href);
