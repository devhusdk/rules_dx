import { spawnSync } from "node:child_process";
import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { stripVTControlCharacters } from "node:util";

const DIAGNOSTICS = 1;
const NUXT_STEP = "nuxt-step";
const WRITABLE_MODE = 0o755;
const STEP_OUTPUT_LIMIT = 268_435_456;
const MODULE_LINK = /^(?:.*\/)?node_modules\//;
const BIN = `/${process.env.BAZEL_BINDIR}/`;
const SCOPE = ".bazel-bin";
const BIN_LINK = path.join(SCOPE, "bin", path.sep);
const NEUTRAL_SCOPE = {
	".gitignore": "*\n",
	"package.json": "{}\n",
	"tsconfig.json": '{"compilerOptions":{"useDefineForClassFields":true}}\n',
};

process.env.ASTRO_TELEMETRY_DISABLED = "1";
process.env.NUXT_TELEMETRY_DISABLED = "1";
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

function scratchDir(sameDriveAs) {
	const temp = fs.realpathSync.native(os.tmpdir());
	const parent =
		sameDriveAs && path.parse(sameDriveAs).root !== path.parse(temp).root
			? sameDriveAs
			: temp;
	const scratch = fs.mkdtempSync(path.join(parent, "vite-tool-"));
	removeOnExit(scratch);
	return scratch;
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
	const loc = message.loc ?? message.location ?? {};
	const place = message.place?.start ?? message.place ?? {};
	const clean = (text) => hideBinLink(root, stripVTControlCharacters(text));
	const reason = clean(
		String(message.reason ?? message.message ?? message.text ?? message),
	)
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
			const skipSelf = { ...options, skipSelf: true };
			const dir =
				source.startsWith(".") && importer
					? path.posix.dirname(toPosix(importer))
					: "";
			const written = pathInBin(path.posix.join(dir, source));
			const resolved =
				(await this.resolve(source, importer, skipSelf)) ??
				(written === undefined
					? null
					: await this.resolve(
							path.posix.join(bin, written),
							importer,
							skipSelf,
						));
			if (!resolved || resolved.external) {
				return resolved;
			}
			const [id] = resolved.id.split(/[?#]/, 1);
			const file = toPosix(id);
			const movedTo = (target) => ({
				...resolved,
				id:
					(id === file ? target : path.normalize(target)) +
					resolved.id.slice(id.length),
			});
			if (!path.isAbsolute(file) || file.startsWith(`${root}/`)) {
				return resolved;
			}
			const inBin = pathInBin(file);
			const inCopy =
				inBin === undefined ? undefined : path.posix.join(bin, inBin);
			if (inCopy && fs.existsSync(inCopy)) {
				return movedTo(inCopy);
			}
			const locals = pathsInBuildTree(root, file).filter((candidate) =>
				fs.existsSync(candidate),
			);
			const targets = await Promise.all(
				locals.map((candidate) =>
					this.resolve(candidate, undefined, { skipSelf: true }),
				),
			);
			const local = locals.find(
				(_, index) => targets[index] && toPosix(targets[index].id) === file,
			);
			return local ? movedTo(local) : resolved;
		},
	};
}

function withoutTimings() {
	return { rolldownOptions: { checks: { bundlerTimings: false } } };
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

async function buildVite({ prefix, tree, out, config, ssrEntry }) {
	const vite = await importPackage("vite");
	const { root, bin } = materialize(tree, () => true);
	const outDir = path.join(root, out);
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
				...withoutTimings(),
				outDir,
				...(ssrEntry ? { ssr: ssrEntry, copyPublicDir: false } : {}),
			},
			worker: withoutTimings(),
		}),
	);
	return { [out]: outDir };
}

function declaredInputs() {
	const list = process.env.VITE_TOOL_INPUTS;
	if (!list) {
		usage("VITE_TOOL_INPUTS does not name the list of the inputs");
	}
	return fs.readFileSync(list, "utf8").split("\n").filter(Boolean);
}

function buildTree() {
	if (!process.env.BAZEL_BINDIR) {
		usage("BAZEL_BINDIR is not set; run vite_tool through js_run_binary");
	}
	const bindir = path.normalize(process.env.BAZEL_BINDIR);
	const root = process.cwd();
	const at = `${root}${path.sep}`.lastIndexOf(
		`${path.sep}${bindir}${path.sep}`,
	);
	if (at < 0) {
		usage(`${root} is not in ${bindir}`);
	}
	const bin = path.join(root.slice(0, at + 1), bindir);
	return { bin, bindir, app: path.relative(bin, root) };
}

function copyWritable(source, target) {
	if (!fs.statSync(source).isDirectory()) {
		fs.mkdirSync(path.dirname(target), { recursive: true });
		fs.copyFileSync(source, target);
		fs.chmodSync(target, WRITABLE_MODE);
		return;
	}
	fs.mkdirSync(target, { recursive: true });
	for (const name of fs.readdirSync(source)) {
		if (name !== "node_modules" && !name.endsWith(".runfiles")) {
			copyWritable(path.join(source, name), path.join(target, name));
		}
	}
}

function materialize({ app, bin, bindir }, copied, sameDriveAs) {
	const copy = path.join(scratchDir(sameDriveAs), bindir);
	const root = path.join(copy, app);
	fs.mkdirSync(root, { recursive: true });
	for (const entry of declaredInputs()) {
		const source = path.join(bin, entry);
		const target = path.join(copy, entry);
		if (!fs.existsSync(source)) {
			usage(`the input ${entry} does not exist`);
		}
		if (MODULE_LINK.test(entry)) {
			fs.mkdirSync(path.dirname(target), { recursive: true });
			fs.symlinkSync(source, target, "junction");
		} else if (copied(entry)) {
			copyWritable(source, target);
		}
	}
	return { root, bin: copy };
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

async function buildAstro({ prefix, tree, out, config }) {
	const astro = await importPackage("astro");
	const scratch = scratchDir();
	const app = tree.app ? `${toPosix(tree.app)}/` : "";
	const { root } = materialize(tree, (entry) => entry.startsWith(app));
	const bin = linkOutsideAppScope(root, tree.bin);
	const outDir = path.join(root, out);
	process.chdir(root);
	await reportErrors(prefix, root, () =>
		astro.build({
			root,
			outDir,
			configFile: config,
			cacheDir: path.join(scratch, "astro"),
			logLevel: "warn",
			telemetry: false,
			vite: {
				build: withoutTimings(),
				cacheDir: path.join(scratch, "vite"),
				plugins: [
					keepBuildTreePaths(toPosix(root), toPosix(bin)),
					hashSvelteStylesFrom(root),
				],
				worker: withoutTimings(),
			},
		}),
	);
	return { [out]: outDir };
}

function installedPackage(root, name) {
	for (let dir = root; dir !== path.dirname(dir); dir = path.dirname(dir)) {
		const folder = path.join(dir, "node_modules", name);
		const manifest = path.join(folder, "package.json");
		if (fs.existsSync(manifest)) {
			return { folder, ...JSON.parse(fs.readFileSync(manifest, "utf8")) };
		}
	}
	return usage(`cannot find '${name}' from ${root}; add it to node_modules`);
}

function packageBin(root, name) {
	const { folder, bin } = installedPackage(root, name);
	const [entry] = typeof bin === "string" ? [bin] : Object.values(bin ?? {});
	return entry
		? path.join(folder, entry)
		: usage(`the package ${name} has no command`);
}

function importInstalled(root, name) {
	const { folder, exports } = installedPackage(root, name);
	return import(pathToFileURL(path.join(folder, exports["."].import)).href);
}

const SOURCE = /(?<!\.d)\.[cm]?[jt]sx?$/;
const EXTENSION = /(?:\.d)?\.[cm]?[jt]sx?$/;

function isInside(dir, file) {
	return path.resolve(file).startsWith(`${dir}${path.sep}`);
}

function projectTypescript(root) {
	try {
		return createRequire(path.join(root, "package.json"))("typescript");
	} catch (error) {
		if (error.code !== "MODULE_NOT_FOUND") {
			throw error;
		}
		return undefined;
	}
}

function projectOptions(ts, root) {
	const config = ["tsconfig.json", "jsconfig.json"]
		.map((name) => path.join(root, name))
		.find((file) => fs.existsSync(file));
	return config
		? ts.parseJsonConfigFileContent(
				ts.readConfigFile(config, ts.sys.readFile).config,
				ts.sys,
				root,
			).options
		: {};
}

function isGenerated(generated, file) {
	return generated.some((dir) => isInside(dir, file));
}

function pointAtDeclared({ ts, root, generated, options }, file) {
	const declared = path.join(generated[0], "declared");
	const text = fs.readFileSync(file, "utf8");
	const sources = [];
	let rewritten = text;
	for (const { fileName } of ts.preProcessFile(text, true, true)
		.importedFiles) {
		const resolved = fileName.startsWith(".")
			? ts.resolveModuleName(fileName, file, options, ts.sys).resolvedModule
					?.resolvedFileName
			: undefined;
		if (
			!resolved ||
			!SOURCE.test(resolved) ||
			!isInside(root, resolved) ||
			isGenerated(generated, resolved)
		) {
			continue;
		}
		const target = path.join(
			declared,
			path.relative(root, path.dirname(resolved)),
			path.basename(resolved).replace(EXTENSION, "") + path.extname(fileName),
		);
		const specifier = toPosix(path.relative(path.dirname(file), target));
		const relative = specifier.startsWith(".") ? specifier : `./${specifier}`;
		for (const quote of ['"', "'"]) {
			rewritten = rewritten.replaceAll(
				`${quote}${fileName}${quote}`,
				`${quote}${relative}${quote}`,
			);
		}
		sources.push(resolved);
	}
	if (rewritten !== text) {
		fs.writeFileSync(file, rewritten);
	}
	return sources;
}

function declareSources(root, generated) {
	const files = () =>
		generated
			.flatMap((dir) =>
				fs.readdirSync(dir, { recursive: true, withFileTypes: true }),
			)
			.filter((entry) => entry.isFile())
			.map((entry) => path.join(entry.parentPath, entry.name));
	const own = files().filter((file) => SOURCE.test(file));
	const ts = projectTypescript(root);
	if (ts) {
		const options = {
			...projectOptions(ts, root),
			allowJs: true,
			checkJs: false,
			composite: false,
			declaration: true,
			declarationDir: undefined,
			emitDeclarationOnly: true,
			incremental: false,
			noEmit: false,
			noEmitOnError: false,
			outDir: undefined,
			rootDir: root,
			skipLibCheck: true,
		};
		const emit = (roots) => {
			const program = ts.createProgram(roots, options);
			for (const source of program.getSourceFiles()) {
				const file = path.resolve(source.fileName);
				if (
					SOURCE.test(file) &&
					isInside(root, file) &&
					!file.includes(`${path.sep}node_modules${path.sep}`)
				) {
					const write = (emitted, content) => {
						const target = isGenerated(generated, emitted)
							? emitted
							: path.join(
									generated[0],
									"declared",
									path.relative(root, emitted),
								);
						ts.sys.writeFile(target, content);
					};
					program.emit(source, write, undefined, true, undefined, true);
				}
			}
		};
		if (own.length > 0) {
			emit(own);
		}
		const project = { ts, root, generated, options };
		const referenced = files()
			.filter((file) => file.endsWith(".d.ts"))
			.flatMap((file) => pointAtDeclared(project, file));
		if (referenced.length > 0) {
			emit([
				...referenced,
				...files().filter((file) => file.endsWith(".d.ts")),
			]);
		}
	}
	for (const file of own) {
		fs.rmSync(file);
	}
}

function runPackage(app, name, command, env = process.env) {
	const argv = [packageBin(app.root, name), ...command];
	runNode(app, [name, ...command].join(" "), argv, env);
}

function runNode({ root, prefix }, label, argv, env) {
	const run = spawnSync(process.execPath, argv, {
		cwd: root,
		env,
		encoding: "utf8",
		maxBuffer: STEP_OUTPUT_LIMIT,
	});
	if (run.status !== 0) {
		const said = stripVTControlCharacters(
			`${run.stdout ?? ""}${run.stderr ?? ""}`,
		);
		process.stderr.write(hideBinLink(root, said).replaceAll(root, prefix));
		const died = run.error?.message ?? run.signal;
		if (died) {
			usage(`\`${label}\` did not finish: ${died}`);
		}
		process.exit(DIAGNOSTICS);
	}
}

function materializeApp(tree) {
	const up = tree.bindir.split(path.sep).map(() => "..");
	const execroot = path.resolve(tree.bin, ...up);
	return materialize(tree, () => true, execroot);
}

function buildNext({ prefix, tree, out }) {
	const { root } = materializeApp(tree);
	runPackage({ root, prefix }, "next", ["build", "--webpack"], {
		...process.env,
		NEXT_TELEMETRY_DISABLED: "1",
	});
	const outDir = path.join(root, out);
	fs.rmSync(path.join(outDir, "cache"), { recursive: true, force: true });
	return { [out]: outDir };
}

function buildNuxt({ prefix, tree, out, config }) {
	const { root, bin } = materializeApp(tree);
	const argv = [fileURLToPath(import.meta.url), NUXT_STEP, prefix, bin, config];
	runNode({ root, prefix }, "nuxt build", argv, {
		...process.env,
		NODE_ENV: "production",
	});
	const outDir = path.join(root, out);
	keepSourceMapsInCopy(outDir, bin);
	return { [out]: outDir };
}

function keepSourceMapsInCopy(outDir, bin) {
	const maps = fs
		.readdirSync(outDir, { recursive: true })
		.filter((file) => file.endsWith(".map"))
		.map((file) => path.join(outDir, file));
	for (const map of maps) {
		const dir = path.dirname(map);
		const content = JSON.parse(fs.readFileSync(map, "utf8"));
		const sources = content.sources.map((source) => {
			const inBin = pathInBin(toPosix(path.resolve(dir, source)));
			return inBin === undefined
				? source
				: toPosix(path.relative(dir, path.join(bin, inBin)));
		});
		fs.writeFileSync(map, JSON.stringify({ ...content, sources }));
	}
}

async function runNuxt([prefix, bin, config]) {
	const root = process.cwd();
	const { build, loadNuxt } = await importInstalled(root, "nuxt");
	const keep = () => keepBuildTreePaths(toPosix(root), toPosix(bin));
	await reportErrors(prefix, root, async () => {
		const nuxt = await loadNuxt({
			cwd: root,
			configFile: config,
			overrides: {
				logLevel: "silent",
				vite: { plugins: [keep()] },
				nitro: {
					externals: { chmod: true },
					rollupConfig: { plugins: [keep()] },
				},
			},
		});
		await build(nuxt);
		await nuxt.close();
	});
}

function serveNext(args) {
	const bin = packageBin(process.cwd(), "next");
	process.env.NEXT_TELEMETRY_DISABLED = "1";
	process.argv = [process.execPath, bin, "start", ...args];
	createRequire(bin)(bin);
}

async function serveNuxt() {
	const server = path.resolve(".output", "server", "index.mjs");
	await import(pathToFileURL(server).href);
}

function pointIntoCopy(copy, generated) {
	const quoted = /(["'])([^"'\n]*)\1/g;
	const files = generated
		.flatMap((dir) =>
			fs.readdirSync(dir, { recursive: true, withFileTypes: true }),
		)
		.filter((entry) => entry.isFile())
		.map((entry) => path.join(entry.parentPath, entry.name));
	for (const file of files) {
		const text = fs.readFileSync(file, "utf8");
		const rewritten = text.replace(quoted, (match, quote, value) => {
			const inBin = toPosix(value).includes(BIN.slice(1))
				? pathInBin(toPosix(path.resolve(path.dirname(file), value)))
				: undefined;
			if (inBin === undefined) {
				return match;
			}
			const target = path.join(copy, inBin);
			const relative = toPosix(path.relative(path.dirname(file), target));
			return `${quote}${relative.startsWith(".") ? relative : `./${relative}`}${quote}`;
		});
		if (rewritten !== text) {
			fs.writeFileSync(file, rewritten);
		}
	}
}

function writeTypesIndex(root, out, references, declarations) {
	const index = path.join(out, "dx_types", "dx");
	fs.mkdirSync(index, { recursive: true });
	fs.writeFileSync(
		path.join(index, "index.d.ts"),
		[
			...references.map((name) => `/// <reference types="${name}" />\n`),
			...declarations.map((file) => {
				const target = toPosix(path.relative(index, path.join(root, file)));
				return `/// <reference path="${target}" />\n`;
			}),
		].join(""),
	);
}

function generateTypes({ prefix, tree, config }) {
	const step = JSON.parse(config);
	const app = tree.app ? `${toPosix(tree.app)}/` : "";
	const { root, bin } = materialize(tree, (entry) => entry.startsWith(app));
	runPackage({ root, prefix }, step.package, step.command);
	const generated = step.outs.map((out) => path.join(root, out));
	if (step.from) {
		const written = path.join(root, step.from);
		if (fs.existsSync(written)) {
			fs.renameSync(written, generated[0]);
		}
	}
	for (const dir of generated) {
		fs.mkdirSync(dir, { recursive: true });
	}
	pointIntoCopy(bin, generated);
	declareSources(root, generated);
	const declarations = step.declarations.filter((file) =>
		fs.existsSync(path.join(root, file)),
	);
	if (declarations.length === 0) {
		usage(
			`the command of ${step.package} wrote none of ${step.declarations.join(", ")}`,
		);
	}
	writeTypesIndex(
		root,
		step.index ? path.join(root, step.index) : generated[0],
		step.references ?? [],
		declarations,
	);
	const written = step.index ? [...step.outs, step.index] : [...step.outs];
	const bases = step.tsconfig ? [step] : [];
	for (const scope of Object.values(step.scopes ?? {})) {
		writeTypesIndex(root, path.join(root, scope.index), [], scope.declarations);
		written.push(scope.index);
		bases.push(scope);
	}
	for (const { base, tsconfig } of bases) {
		fs.writeFileSync(
			path.join(root, base),
			`${JSON.stringify({ extends: `./${tsconfig}` })}\n`,
		);
		written.push(base);
	}
	return Object.fromEntries(written.map((out) => [out, path.join(root, out)]));
}

async function reportErrors(prefix, root, build) {
	try {
		await build();
	} catch (error) {
		const causes =
			error instanceof Object && Array.isArray(error.errors)
				? error.errors
				: [error];
		for (const cause of causes) {
			process.stderr.write(`${formatMessage(prefix, root, cause)}\n`);
		}
		process.exit(DIAGNOSTICS);
	}
}

const BUILDERS = {
	astro: buildAstro,
	next: buildNext,
	nuxt: buildNuxt,
	types: generateTypes,
	vite: buildVite,
};

async function main([builder, ...args]) {
	if (builder === "serve-next") {
		serveNext(args);
		return;
	}
	if (builder === NUXT_STEP) {
		await runNuxt(args);
		return;
	}
	if (builder === "serve-nuxt") {
		await serveNuxt();
		return;
	}
	const [out, config, ssrEntry] = args;
	if (!Object.hasOwn(BUILDERS, builder)) {
		usage(
			`unknown builder '${builder}'; expected ${Object.keys(BUILDERS).join(" or ")}`,
		);
	}
	if (!out || !config) {
		usage("a build requires an output directory and a config");
	}
	const cwd = process.cwd();
	process.on("exit", () => process.chdir(cwd));
	const tree = buildTree();
	const built = await BUILDERS[builder]({
		prefix: toPosix(tree.app) || ".",
		tree,
		out,
		config,
		ssrEntry,
	});
	if (ssrEntry && !nonEmptyDir(built[out])) {
		usage(`SSR build produced an empty ${out}`);
	}
	if (
		!ssrEntry &&
		["astro", "vite"].includes(builder) &&
		!fs.existsSync(path.join(built[out], "index.html"))
	) {
		usage(`build produced no ${out}/index.html`);
	}
	for (const [name, dir] of Object.entries(built)) {
		fs.cpSync(dir, path.join(cwd, name), {
			recursive: true,
			verbatimSymlinks: true,
		});
	}
}

await main(process.argv.slice(2));
