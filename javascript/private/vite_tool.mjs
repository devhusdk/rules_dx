import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { stripVTControlCharacters } from "node:util";

const DIAGNOSTICS = 1;

process.env.NO_COLOR = "1";
process.env.FORCE_COLOR = "0";

function usage(message) {
	process.stderr.write(`vite_tool: ${message}\n`);
	process.exit(2);
}

function resolvePath(specifier) {
	const require = createRequire(path.join(process.cwd(), "package.json"));
	try {
		return require.resolve(specifier);
	} catch (error) {
		usage(
			`cannot resolve '${specifier}' from ${process.cwd()}; add it to node_modules (${error.code})`,
		);
	}
}

async function importPackage(specifier) {
	return import(pathToFileURL(resolvePath(specifier)).href);
}

function nonEmptyDir(dir) {
	return fs.existsSync(dir) && fs.readdirSync(dir).length > 0;
}

function workspacePath(prefix, file) {
	const relative = path.relative(process.cwd(), path.resolve(file));
	const local = relative.startsWith("..") ? file : relative;
	return path.posix.join(prefix, local.split(path.sep).join("/"));
}

function formatMessage(prefix, fallbackFile, message) {
	const loc = message.loc ?? {};
	const place = message.place?.start ?? message.place ?? {};
	const reason = stripVTControlCharacters(
		String(message.reason ?? message.message ?? message),
	)
		.split("\n")[0]
		.trim();
	const quoted = /\((\d+):(\d+)(?:-\d+:\d+)?\)$/.exec(reason) ?? [];
	const file = loc.file || message.file || message.id || fallbackFile;
	const line = message.line ?? loc.line ?? place.line ?? quoted[1];
	const column = message.column ?? loc.column ?? place.column ?? quoted[2];
	const where = [file ? workspacePath(prefix, file) : prefix];
	if (line) where.push(line, column ?? 1);
	const rule = [message.source, message.ruleId].filter(Boolean).join(":");
	return `${where.join(":")}: ${reason}${rule ? ` [${rule}]` : ""}`;
}

function buildMessages(prefix, error) {
	const causes = Array.isArray(error?.errors) ? error.errors : [error];
	return causes.map((cause) => formatMessage(prefix, undefined, cause));
}

function* pathsInBuildTree(root, file) {
	const modules = file.indexOf("/node_modules/");
	if (modules >= 0) {
		const parents = root.split("/");
		for (let kept = parents.length; kept > 0; kept--) {
			yield parents.slice(0, kept).join("/") + file.slice(modules);
		}
		return;
	}
	const segments = file.split("/");
	for (let skipped = 1; skipped < segments.length; skipped++) {
		yield path.posix.join(root, ...segments.slice(skipped));
	}
}

function keepBuildTreePaths(root) {
	return {
		name: "vite-tool:keep-build-tree-paths",
		enforce: "pre",
		async resolveId(source, importer, options) {
			const resolved = await this.resolve(source, importer, {
				...options,
				skipSelf: true,
			});
			if (!resolved || resolved.external) return resolved;
			const [file] = resolved.id.split(/[?#]/, 1);
			if (!path.isAbsolute(file) || file.startsWith(`${root}/`)) {
				return resolved;
			}
			for (const local of pathsInBuildTree(root, file)) {
				if (!fs.existsSync(local)) continue;
				const target = await this.resolve(local, undefined, { skipSelf: true });
				if (target?.id === file) {
					return { ...resolved, id: local + resolved.id.slice(file.length) };
				}
			}
			return resolved;
		},
	};
}

async function build(out, config, ssrEntry) {
	if (!out || !config) usage("build requires an output directory and a config");
	const root = process.cwd();
	const prefix = process.env.VITE_TOOL_PACKAGE ?? ".";
	const vite = await importPackage("vite");
	const cacheDir = path.join(
		fs.mkdtempSync(path.join(os.tmpdir(), "vite-tool-")),
		"vite",
	);
	const outDir = path.resolve(root, out);
	try {
		await vite.build({
			root,
			plugins: [keepBuildTreePaths(vite.normalizePath(root))],
			configFile: path.resolve(root, config),
			cacheDir,
			logLevel: "warn",
			build: {
				emptyOutDir: true,
				outDir,
				...(ssrEntry ? { ssr: ssrEntry, copyPublicDir: false } : {}),
			},
		});
	} catch (error) {
		for (const line of buildMessages(prefix, error)) {
			process.stderr.write(`${line}\n`);
		}
		process.exit(DIAGNOSTICS);
	}
	if (ssrEntry && !nonEmptyDir(outDir)) {
		usage(`SSR build produced an empty ${out}`);
	}
	if (!ssrEntry && !fs.existsSync(path.join(outDir, "index.html"))) {
		usage(`build produced no ${out}/index.html`);
	}
}

const [command, ...rest] = process.argv.slice(2);
switch (command) {
	case "build":
		await build(rest[0], rest[1], rest[2]);
		break;
	default:
		usage(`unknown command '${command}'; expected build`);
}
