import { createHash } from "node:crypto";
import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { stripVTControlCharacters } from "node:util";

const DIAGNOSTICS = 1;
const HASH_LENGTH = 16;
const BIN = `/${process.env.BAZEL_BINDIR}/`;
const SCOPE = ".bazel-bin";
const BIN_LINK = path.join(SCOPE, "bin", path.sep);
const NEUTRAL_SCOPE = {
	".gitignore": "*\n",
	"package.json": "{}\n",
	"tsconfig.json": '{"compilerOptions":{"useDefineForClassFields":true}}\n',
};

process.env.ASTRO_TELEMETRY_DISABLED = "1";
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

function importPackage(specifier) {
	return import(pathToFileURL(resolvePath(specifier)).href);
}

function nonEmptyDir(dir) {
	return fs.existsSync(dir) && fs.readdirSync(dir).length > 0;
}

function removeOnExit(dir) {
	process.on("exit", () => {
		fs.rmSync(dir, { recursive: true, force: true, maxRetries: 3 });
	});
}

function scratchDir() {
	const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "vite-tool-"));
	removeOnExit(scratch);
	return scratch;
}

function parents(dir) {
	const parent = path.dirname(dir);
	return parent === dir ? [dir] : [dir, ...parents(parent)];
}

function toPosix(file) {
	return file.split(path.sep).join("/");
}

function workspacePath(prefix, root, file) {
	const relative = path.relative(root, path.resolve(file));
	if (relative.startsWith(BIN_LINK)) {
		return toPosix(relative.slice(BIN_LINK.length));
	}
	const local = relative.startsWith("..") ? file : relative;
	return path.posix.join(prefix, toPosix(local));
}

function hideBinLink(root, text) {
	return [path.join(root, BIN_LINK), BIN_LINK]
		.flatMap((link) => [link, toPosix(link)])
		.reduce((shown, link) => shown.replaceAll(link, ""), text);
}

function formatMessage(prefix, root, message) {
	const loc = message.loc ?? {};
	const place = message.place?.start ?? message.place ?? {};
	const clean = (text) => hideBinLink(root, stripVTControlCharacters(text));
	const reason = clean(String(message.reason ?? message.message ?? message))
		.split("\n")[0]
		.trim();
	const quoted = /\((\d+):(\d+)(?:-\d+:\d+)?\)$/.exec(reason) ?? [];
	const file = loc.file || message.file || message.id;
	const line = message.line ?? loc.line ?? place.line ?? quoted[1];
	const column = message.column ?? loc.column ?? place.column ?? quoted[2];
	const where = [file ? workspacePath(prefix, root, file) : prefix];
	if (line) {
		where.push(line, column ?? 1);
	}
	const rule = [message.source, message.ruleId].filter(Boolean).join(":");
	const lines = [`${where.join(":")}: ${reason}${rule ? ` [${rule}]` : ""}`];
	if (message.hint) {
		lines.push(clean(String(message.hint)));
	}
	if (!line && message.stack) {
		lines.push(
			clean(message.stack).replaceAll(`${root}${path.sep}`, `${prefix}/`),
		);
	}
	return lines.join("\n");
}

function pathInBin(file) {
	const at = file.lastIndexOf(BIN);
	return at < 0 ? undefined : file.slice(at + BIN.length);
}

function pathsInBuildTree(root, file) {
	const modules = file.indexOf("/node_modules/");
	if (modules >= 0) {
		const parents = root.split("/");
		return parents.map(
			(_, dropped) =>
				parents.slice(0, parents.length - dropped).join("/") +
				file.slice(modules),
		);
	}
	const segments = file.split("/");
	return segments
		.map((_, skipped) => path.posix.join(root, ...segments.slice(skipped)))
		.slice(1);
}

function keepBuildTreePaths(root, bin) {
	return {
		name: "vite-tool:keep-build-tree-paths",
		enforce: "pre",
		async resolveId(source, importer, options) {
			const resolve = (specifier) =>
				this.resolve(specifier, importer, { ...options, skipSelf: true });
			let resolved = await resolve(source);
			if (!resolved) {
				const dir =
					source.startsWith(".") && importer
						? path.posix.dirname(importer)
						: "";
				const inBin = pathInBin(path.posix.join(dir, source));
				if (inBin !== undefined) {
					resolved = await resolve(path.posix.join(bin, inBin));
				}
			}
			if (!resolved || resolved.external) {
				return resolved;
			}
			const [file] = resolved.id.split(/[?#]/, 1);
			if (!path.isAbsolute(file) || file.startsWith(`${root}/`)) {
				return resolved;
			}
			const inBin = pathInBin(file);
			const inCopy = inBin === undefined ? undefined : path.posix.join(bin, inBin);
			if (inCopy && fs.existsSync(inCopy)) {
				return { ...resolved, id: inCopy + resolved.id.slice(file.length) };
			}
			const locals = pathsInBuildTree(root, file).filter((candidate) =>
				fs.existsSync(candidate),
			);
			const targets = await Promise.all(
				locals.map((candidate) => this.resolve(candidate, undefined, { skipSelf: true })),
			);
			const local = locals.find((_, index) => targets[index]?.id === file);
			return local ? { ...resolved, id: local + resolved.id.slice(file.length) } : resolved;
		},
	};
}

function hashSvelteStylesFrom(rootDir) {
	return {
		name: "vite-tool:hash-svelte-styles",
		configResolved({ plugins }) {
			const svelte = plugins.find(
				({ name }) => name === "vite-plugin-svelte:config",
			);
			if (svelte) {
				svelte.api.options.compilerOptions.rootDir ??= rootDir;
			}
		},
	};
}

async function buildVite(prefix, outDir, config, ssrEntry) {
	const vite = await importPackage("vite");
	const cwd = process.cwd();
	process.on("exit", () => process.chdir(cwd));
	const { root, bin } = materialize(outDir, () => true);
	process.chdir(root);
	await reportErrors(prefix, root, () =>
		vite.build({
			root,
			plugins: [
				keepBuildTreePaths(vite.normalizePath(root), vite.normalizePath(bin)),
				hashSvelteStylesFrom(bin),
			],
			configFile: path.resolve(root, config),
			cacheDir: path.join(scratchDir(), "vite"),
			logLevel: "warn",
			build: {
				emptyOutDir: true,
				outDir,
				...(ssrEntry ? { ssr: ssrEntry, copyPublicDir: false } : {}),
			},
		}),
	);
}

function declaredInputs() {
	const list = process.env.VITE_TOOL_INPUTS;
	if (!list) {
		usage("VITE_TOOL_INPUTS does not name the list of the inputs");
	}
	return fs.readFileSync(list, "utf8").split("\n").filter(Boolean);
}

function materialize(outDir, copied) {
	const root = process.cwd();
	const bindir = process.env.BAZEL_BINDIR;
	if (!bindir) {
		usage("BAZEL_BINDIR is not set; run vite_tool through js_run_binary");
	}
	const relative = path.join(bindir, process.env.VITE_TOOL_PACKAGE ?? "");
	const execroot = root.slice(0, root.length - relative.length);
	if (path.join(execroot, relative) !== root) {
		usage(`${root} does not end in ${relative}`);
	}
	const hash = createHash("sha256")
		.update(`${relative}\0${path.relative(root, outDir)}`)
		.digest("hex")
		.slice(0, HASH_LENGTH);
	const base = path.join(fs.realpathSync.native(os.tmpdir()), `vite-tool-src-${hash}`);
	fs.rmSync(base, { recursive: true, force: true });
	removeOnExit(base);
	const copy = path.join(base, relative);
	fs.mkdirSync(copy, { recursive: true });
	const packages = new Set(parents(relative));
	for (const entry of declaredInputs().filter(copied)) {
		const file = path.join(bindir, entry);
		fs.cpSync(path.join(execroot, file), path.join(base, file), {
			recursive: true,
			dereference: true,
			filter: (source) =>
				path.basename(source) !== "node_modules" && !source.endsWith(".runfiles") && fs.existsSync(source),
		});
		for (const dir of parents(path.dirname(file))) {
			packages.add(dir);
		}
	}
	for (const dir of packages) {
		const modules = path.join(execroot, dir, "node_modules");
		if (fs.existsSync(modules)) {
			const link = path.join(base, dir, "node_modules");
			fs.mkdirSync(path.dirname(link), { recursive: true });
			fs.symlinkSync(modules, link, "junction");
		}
	}
	return { root: copy, bin: path.join(base, bindir), realBin: path.join(execroot, bindir) };
}

function linkOutsideAppScope(root, target) {
	const scope = path.join(root, SCOPE);
	fs.mkdirSync(scope);
	for (const [name, content] of Object.entries(NEUTRAL_SCOPE)) {
		fs.writeFileSync(path.join(scope, name), content);
	}
	const link = path.join(scope, "bin");
	fs.symlinkSync(target, link, "junction");
	return link;
}

async function buildAstro(prefix, outDir, config) {
	const astro = await importPackage("astro");
	const scratch = scratchDir();
	const app = path.posix.join(process.env.VITE_TOOL_PACKAGE ?? "", "/");
	const { root, realBin } = materialize(outDir, (entry) => app === "/" || entry.startsWith(app));
	const bin = linkOutsideAppScope(root, realBin);
	await reportErrors(prefix, root, () =>
		astro.build({
			root,
			outDir,
			configFile: config,
			cacheDir: path.join(scratch, "astro"),
			logLevel: "warn",
			telemetry: false,
			vite: {
				cacheDir: path.join(scratch, "vite"),
				plugins: [
					keepBuildTreePaths(toPosix(root), toPosix(bin)),
					hashSvelteStylesFrom(root),
				],
				build: { rolldownOptions: { cwd: root } },
			},
		}),
	);
}

async function reportErrors(prefix, root, build) {
	try {
		await build();
	} catch (error) {
		const causes = error instanceof Object && Array.isArray(error.errors) ? error.errors : [error];
		for (const cause of causes) {
			process.stderr.write(`${formatMessage(prefix, root, cause)}\n`);
		}
		process.exit(DIAGNOSTICS);
	}
}

const BUILDERS = { astro: buildAstro, vite: buildVite };

async function main([builder, out, config, ssrEntry]) {
	if (!Object.hasOwn(BUILDERS, builder)) {
		usage(`unknown builder '${builder}'; expected ${Object.keys(BUILDERS).join(" or ")}`);
	}
	if (!out || !config) {
		usage("a build requires an output directory and a config");
	}
	const outDir = path.resolve(out);
	await BUILDERS[builder](process.env.VITE_TOOL_PACKAGE || ".", outDir, config, ssrEntry);
	if (ssrEntry && !nonEmptyDir(outDir)) {
		usage(`SSR build produced an empty ${out}`);
	}
	if (!ssrEntry && !fs.existsSync(path.join(outDir, "index.html"))) {
		usage(`build produced no ${out}/index.html`);
	}
}

await main(process.argv.slice(2));
