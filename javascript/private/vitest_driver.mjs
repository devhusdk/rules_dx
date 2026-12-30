import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const CONFIG = /[\\/]vite(?:st)?\.config\.[^\\/]+$/;
const DECLARATION = /\.d\.[cm]?ts$/;
const CONFIG_SOURCES = { ".js": ".ts", ".mjs": ".mts", ".cjs": ".cts" };
const MODULE = /\.[cm]?[jt]sx?$/;
const QUOTED_WORD = /(?:'[^']*'|\\.|[^\s'\\])+/g;
const QUOTE = /'([^']*)'|\\(.)/g;
const TEST_MODULE = /[._](?:test|spec)\.[cm]?[jt]sx?$/;
const TEST_CALL = /^(?:describe|it|suite|test)$/;
const TEST_MODIFIER =
	/^(?:concurrent|each|fails|for|only|runIf|sequential|shuffle|skip|skipIf|todo)$/;
const COMPILED = {
	".ts": [".js"],
	".tsx": [".js", ".jsx"],
	".mts": [".mjs"],
	".cts": [".cjs"],
};

const {
	COVERAGE_DIR,
	COVERAGE_OUTPUT_FILE,
	DX_VITEST_ANGULAR,
	DX_VITEST_CONFIG,
	DX_VITEST_GLOBALS,
	DX_VITEST_SRCS,
	JS_BINARY__RUNFILES,
	JS_BINARY__WORKSPACE,
	NODE_V8_COVERAGE,
	TESTBRIDGE_TEST_ONLY,
	TEST_SHARD_INDEX,
	TEST_SHARD_STATUS_FILE,
	TEST_TARGET,
	TEST_TMPDIR,
	TEST_TOTAL_SHARDS,
	XML_OUTPUT_FILE,
} = process.env;

const WRITABLE = 0o755;
const SOURCE_MAP = /^\/\/# sourceMappingURL=(\S+)\s*$/m;
const INLINE_MAP = /^data:[^,]*;base64,(.+)$/;

function stop(message) {
	process.stderr.write(`${TEST_TARGET}: ${message}\n`);
	process.exit(1);
}

function sourceMapOf(file) {
	const url = SOURCE_MAP.exec(fs.readFileSync(file, "utf8"))?.[1];
	if (!url) {
		return undefined;
	}
	const inline = INLINE_MAP.exec(url)?.[1];
	if (inline) {
		return JSON.parse(Buffer.from(inline, "base64").toString("utf8"));
	}
	const written = path.resolve(path.dirname(file), url);
	return fs.existsSync(written)
		? JSON.parse(fs.readFileSync(written, "utf8"))
		: undefined;
}

function writeSourcesOf(file) {
	const {
		sources = [],
		sourcesContent = [],
		sourceRoot,
	} = sourceMapOf(file) ?? {};
	for (const [index, source] of sources.entries()) {
		const text = sourcesContent[index];
		const url = new URL(
			sourceRoot ? `${sourceRoot}/${source}` : source,
			pathToFileURL(file),
		);
		if (typeof text !== "string" || url.protocol !== "file:") {
			continue;
		}
		const original = fileURLToPath(url);
		if (original.startsWith(copy + path.sep) && !fs.existsSync(original)) {
			fs.mkdirSync(path.dirname(original), { recursive: true });
			fs.writeFileSync(original, text);
		}
	}
}

function writeSources(dir) {
	for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
		const file = path.join(dir, entry.name);
		if (entry.isDirectory() && entry.name !== "node_modules") {
			writeSources(file);
		} else if (entry.isFile() && MODULE.test(entry.name)) {
			writeSourcesOf(file);
		}
	}
}

function writeConfigSource(config) {
	const extension = path.extname(config);
	const source = CONFIG_SOURCES[extension];
	if (!CONFIG.test(config) || !source) {
		return;
	}
	const original = config.slice(0, -extension.length) + source;
	if (!fs.existsSync(original)) {
		fs.copyFileSync(config, original);
	}
}

function copyWithLinkedPackages(source, target) {
	fs.mkdirSync(target, { recursive: true });
	const linked = path.basename(source) === "node_modules";
	for (const name of fs.readdirSync(source)) {
		const from = path.join(source, name);
		const to = path.join(target, name);
		if (linked) {
			fs.symlinkSync(from, to, "junction");
		} else if (!fs.statSync(from).isDirectory()) {
			fs.copyFileSync(from, to);
			fs.chmodSync(to, WRITABLE);
			writeConfigSource(to);
		} else if (!name.endsWith(".runfiles")) {
			copyWithLinkedPackages(from, to);
		}
	}
}

function modulesOf(list) {
	return (list.match(QUOTED_WORD) ?? [])
		.map((word) => path.resolve(tree, word.replace(QUOTE, "$1$2")))
		.filter((file) => MODULE.test(file) && !DECLARATION.test(file));
}

function configFile() {
	if (!DX_VITEST_CONFIG) {
		return undefined;
	}
	const modules = modulesOf(DX_VITEST_CONFIG);
	const named = modules.filter((file) => CONFIG.test(file));
	const [config, ...others] = named.length > 0 ? named : modules;
	if (!config || others.length > 0) {
		stop(
			`config must give one JavaScript or TypeScript file, got ${DX_VITEST_CONFIG}`,
		);
	}
	return config;
}

function namesTest(callee) {
	switch (callee.type) {
		case "Identifier":
			return TEST_CALL.test(callee.name);
		case "CallExpression":
			return namesTest(callee.callee);
		case "TaggedTemplateExpression":
			return namesTest(callee.tag);
		case "MemberExpression":
			return (
				TEST_MODIFIER.test(callee.property.name) && namesTest(callee.object)
			);
		default:
			return false;
	}
}

function declaresTest(node, called = false) {
	if (Array.isArray(node)) {
		return node.some((child) => declaresTest(child, called));
	}
	if (!node || typeof node !== "object") {
		return false;
	}
	if (/Function|^Class/.test(node.type) && !called) {
		return false;
	}
	if (node.type === "CallExpression") {
		return (
			namesTest(node.callee) ||
			declaresTest(node.callee, true) ||
			declaresTest(node.arguments, true)
		);
	}
	return Object.values(node).some((child) => declaresTest(child));
}

async function moduleParser() {
	const vitePackage = resolvePackage(
		path.dirname(vitestNode),
		"vite/package.json",
	);
	const { parseAst, transformWithEsbuild, transformWithOxc } = await import(
		pathToFileURL(path.join(path.dirname(vitePackage), "dist/node/index.js"))
			.href
	);
	return async (code, file, lang) => {
		if (transformWithOxc) {
			return parseAst(code, { jsx: true, lang });
		}
		const plain = await transformWithEsbuild(code, file, {
			loader: lang,
			sourcemap: false,
			tsconfigRaw: "{}",
		});
		return parseAst(plain.code);
	};
}

async function holdsTests(file, parse) {
	const lang = /\.[cm]?ts$/.test(file) ? "ts" : "tsx";
	try {
		const { body } = await parse(fs.readFileSync(file, "utf8"), file, lang);
		return declaresTest(body);
	} catch (error) {
		return stop(
			`cannot tell whether ${path.relative(tree, file)} holds tests: ${error.message}`,
		);
	}
}

async function testFiles() {
	const modules = modulesOf(DX_VITEST_SRCS);
	const named = modules.filter((file) => TEST_MODULE.test(file));
	if (modules.length === 0) {
		stop("srcs hold no JavaScript or TypeScript test file");
	}
	if (named.length === 0 || named.length === modules.length) {
		return modules.sort();
	}
	const parse = await moduleParser();
	const holding = await Promise.all(
		modules.map((file) => named.includes(file) || holdsTests(file, parse)),
	);
	return modules.filter((_, index) => holding[index]).sort();
}

function sourceNames(name) {
	const module = path.extname(name);
	return Object.keys(COMPILED)
		.filter((source) => COMPILED[source].includes(module))
		.map((source) => name.slice(0, -module.length) + source);
}

function testFilter() {
	try {
		return new RegExp(TESTBRIDGE_TEST_ONLY);
	} catch (error) {
		return stop(
			`test filter ${TESTBRIDGE_TEST_ONLY} is not a regular expression: ${error.message}`,
		);
	}
}

function matching(files) {
	const filter = testFilter();
	return files.filter((file) => {
		const name = path.relative(copy, file).split(path.sep).join("/");
		return [name, ...sourceNames(name)].some((other) => filter.test(other));
	});
}

function selected(files) {
	const wanted = TESTBRIDGE_TEST_ONLY ? matching(files) : files;
	if (wanted.length === 0) {
		stop(`no test file matches the test filter ${TESTBRIDGE_TEST_ONLY}`);
	}
	if (!TEST_SHARD_STATUS_FILE) {
		return wanted;
	}
	fs.writeFileSync(TEST_SHARD_STATUS_FILE, "");
	return wanted.filter(
		(_, index) =>
			index % Number(TEST_TOTAL_SHARDS) === Number(TEST_SHARD_INDEX),
	);
}

function resolvePackage(root, specifier) {
	try {
		return createRequire(path.join(root, "package.json")).resolve(specifier);
	} catch (error) {
		return stop(
			`cannot load ${specifier} from ${root}; add its package to package.json and to the data of the test (${error.code})`,
		);
	}
}

function compiledSources() {
	return {
		name: "dx:compiled-sources",
		enforce: "pre",
		resolveId(source, importer) {
			const [file, query = ""] = source.split(/(?=[?#])/, 2);
			const extensions = COMPILED[path.extname(file)];
			if (
				!extensions ||
				!(path.isAbsolute(file) || (file.startsWith(".") && importer))
			) {
				return null;
			}
			const absolute = path.resolve(path.dirname(importer ?? file), file);
			const stem = absolute.slice(0, -path.extname(file).length);
			const compiled = extensions
				.map((ext) => stem + ext)
				.find((candidate) => fs.existsSync(candidate));
			return compiled ? compiled + query : null;
		},
	};
}

function packageFrom(root, specifier) {
	try {
		createRequire(path.join(root, "package.json")).resolve(specifier);
		return true;
	} catch (error) {
		if (error.code === "MODULE_NOT_FOUND") {
			return false;
		}
		throw error;
	}
}

function angularSetup() {
	const zone = packageFrom(testRoot, "zone.js")
		? 'import "zone.js";\nimport "zone.js/testing";\n'
		: "";
	return `${zone}import "@angular/compiler";
import { NgModule, provideZoneChangeDetection, ɵflushModuleScopingQueueAsMuchAsPossible as flush } from "@angular/core";
import { getTestBed, ɵgetCleanupHook as cleanup, TestComponentRenderer } from "@angular/core/testing";
import { BrowserTestingModule, platformBrowserTesting } from "@angular/platform-browser/testing";
import { ɵgetDOM as dom } from "@angular/common";
import { afterEach, beforeAll, beforeEach } from "vitest";

beforeAll(() => flush());
beforeEach(cleanup(false));
afterEach(cleanup(true));

class Renderer extends TestComponentRenderer {
	insertRootElement(id) {
		this.removeAllRootElements();
		const document = dom().getDefaultDocument();
		const root = document.createElement("div");
		root.setAttribute("id", id);
		document.body.appendChild(root);
	}
	removeAllRootElements() {
		for (const root of dom().getDefaultDocument().querySelectorAll("[id^=root]")) {
			dom().remove(root);
		}
	}
}

const ready = Symbol.for("@angular/cli/testbed-setup");
if (!globalThis[ready]) {
	globalThis[ready] = true;
	const providers = [
		...(typeof Zone === "undefined" ? [] : [provideZoneChangeDetection()]),
		{ provide: TestComponentRenderer, useClass: Renderer },
	];
	const testModule = NgModule({ providers })(class {});
	getTestBed().initTestEnvironment([BrowserTestingModule, testModule], platformBrowserTesting(), {
		errorOnUnknownElements: true,
		errorOnUnknownProperties: true,
	});
}
`;
}

function componentNames(ts, root) {
	return root.statements
		.filter(
			(statement) =>
				ts.isImportDeclaration(statement) &&
				statement.moduleSpecifier.text === "@angular/core",
		)
		.flatMap(({ importClause }) => importClause?.namedBindings?.elements ?? [])
		.filter((named) => (named.propertyName ?? named.name).text === "Component")
		.map((named) => named.name.text);
}

function inlinedResources(ts, factory, file, metadata) {
	const read = (url) =>
		fs.readFileSync(path.resolve(path.dirname(file), url.text), "utf8");
	const style = (url) =>
		factory.createStringLiteral(url.text.endsWith(".css") ? read(url) : "");
	const listed = (value) =>
		ts.isArrayLiteralExpression(value) ? [...value.elements] : [value];
	const styles = [];
	const properties = [];
	for (const property of metadata.properties) {
		const value = property.initializer;
		switch (ts.isPropertyAssignment(property) && property.name.text) {
			case "templateUrl":
				properties.push(
					factory.createPropertyAssignment(
						"template",
						factory.createStringLiteral(read(value)),
					),
				);
				break;
			case "styleUrl":
			case "styleUrls":
				styles.push(...listed(value).map(style));
				break;
			case "styles":
				styles.push(...listed(value));
				break;
			default:
				properties.push(property);
		}
	}
	if (styles.length > 0) {
		properties.push(
			factory.createPropertyAssignment(
				"styles",
				factory.createArrayLiteralExpression(styles),
			),
		);
	}
	return factory.updateObjectLiteralExpression(metadata, properties);
}

function componentResources(ts) {
	return (context) => (root) => {
		const { factory } = context;
		const components = componentNames(ts, root);
		const visit = (node) => {
			const call = ts.isDecorator(node) && node.expression;
			const metadata = call?.arguments?.[0];
			if (
				metadata &&
				components.includes(call.expression.text) &&
				ts.isObjectLiteralExpression(metadata)
			) {
				return factory.updateDecorator(
					node,
					factory.updateCallExpression(call, call.expression, undefined, [
						inlinedResources(ts, factory, root.fileName, metadata),
					]),
				);
			}
			return ts.visitEachChild(node, visit, context);
		};
		return ts.visitNode(root, visit);
	};
}

async function angularSources() {
	const load = (specifier) =>
		import(pathToFileURL(resolvePackage(testRoot, specifier)).href);
	const { default: ts } = await load("typescript");
	const { angularJitApplicationTransform } = await load(
		"@angular/compiler-cli",
	);
	const compilerOptions = {
		experimentalDecorators: true,
		importHelpers: false,
		inlineSources: true,
		module: ts.ModuleKind.ESNext,
		noLib: true,
		noResolve: true,
		sourceMap: true,
		target: ts.ScriptTarget.ES2022,
		useDefineForClassFields: false,
	};
	return (file) => {
		const program = ts.createProgram([file], compilerOptions);
		const source = program.getSourceFile(file);
		const [problem] = program.getSyntacticDiagnostics(source);
		if (problem) {
			stop(
				`cannot compile ${path.relative(tree, file)}: ${ts.flattenDiagnosticMessageText(problem.messageText, "\n")}`,
			);
		}
		const written = {};
		program.emit(
			source,
			(name, text) => {
				written[name.endsWith(".map") ? "map" : "code"] = text;
			},
			undefined,
			false,
			{
				before: [
					componentResources(ts),
					angularJitApplicationTransform(program),
				],
			},
		);
		return {
			code: written.code.replace(SOURCE_MAP, ""),
			map: JSON.parse(written.map),
		};
	};
}

function typescriptOf(file) {
	return Object.keys(COMPILED)
		.filter((source) => COMPILED[source].includes(path.extname(file)))
		.map((source) => file.slice(0, -path.extname(file).length) + source)
		.find((source) => fs.existsSync(source));
}

function angular(transform) {
	return {
		name: "dx:angular",
		enforce: "pre",
		load(id) {
			const file = path.resolve(id.split("?")[0]);
			if (!file.startsWith(copy + path.sep)) {
				return null;
			}
			const source = typescriptOf(file);
			return source ? transform(source) : null;
		},
		config(user) {
			if (user.test?.environment) {
				return null;
			}
			const environment = packageFrom(testRoot, "happy-dom")
				? "happy-dom"
				: "jsdom";
			return { test: { environment } };
		},
	};
}

function snapshotPath(testPath, extension) {
	const dir = path.join(path.dirname(testPath), "__snapshots__");
	const name = path.basename(testPath);
	const own = path.join(dir, name + extension);
	const sources = sourceNames(name).map((source) =>
		path.join(dir, source + extension),
	);
	return [own, ...sources].find((candidate) => fs.existsSync(candidate)) ?? own;
}

function globOf(root, file) {
	return path
		.relative(root, file)
		.split(path.sep)
		.join("/")
		.replace(/[\\$^*+?()[\]{}!@|]/g, "\\$&");
}

function checkRan(runner, files) {
	const ran = runner.state.getFiles().map(({ filepath }) => filepath);
	const missed = files.filter(
		(file) => !ran.some((other) => path.resolve(other) === file),
	);
	if (missed.length > 0 && !process.exitCode) {
		stop(
			`vitest did not run ${missed.map((file) => path.relative(testRoot, file)).join(", ")}; check the include, exclude and projects of its config`,
		);
	}
}

const workspace = path.join(JS_BINARY__RUNFILES, JS_BINARY__WORKSPACE);
const tree = fs.realpathSync(fs.mkdtempSync(path.join(TEST_TMPDIR, "vitest-")));
const copy = path.join(tree, JS_BINARY__WORKSPACE);
const covered = Boolean(COVERAGE_OUTPUT_FILE && NODE_V8_COVERAGE);
const configPath = configFile();
const testRoot = configPath
	? path.dirname(configPath)
	: path.join(copy, path.relative(workspace, process.cwd()));
copyWithLinkedPackages(workspace, copy);
if (covered) {
	writeSources(copy);
}
process.chdir(testRoot);
process.env.CI ??= "true";
function setUpBrowser() {
	if (!process.env.DX_PLAYWRIGHT_MARKERS) {
		return;
	}
	const load = createRequire(import.meta.url);
	const browser = load("./browser_env.cjs");
	const { added, rejection } = browser.browserEnv(process.env, testRoot);
	if (rejection) {
		stop(rejection);
	}
	Object.assign(process.env, added);
	if (added.DX_PLAYWRIGHT_CLOSURE) {
		load(browser.CHROMIUM_ENV);
	}
}

setUpBrowser();
const vitestNode = resolvePackage(testRoot, "vitest/node");
const { parseCLI, startVitest } = await import(pathToFileURL(vitestNode).href);
const chosen = selected(await testFiles());
if (chosen.length === 0) {
	process.exit(0);
}
const { filter, options } = parseCLI([
	"vitest",
	"run",
	...process.argv.slice(2),
]);
const reportsDirectory = path.join(tree, "coverage");
const plugins = [compiledSources()];
const injected = {};
if (DX_VITEST_ANGULAR) {
	const setup = path.join(testRoot, ".dx-angular-setup.mjs");
	fs.writeFileSync(setup, angularSetup());
	plugins.push(angular(await angularSources()));
	injected.setupFiles = [setup];
}
if (DX_VITEST_ANGULAR || DX_VITEST_GLOBALS) {
	injected.globals = true;
}

const vitest = await startVitest(
	"test",
	filter,
	{
		...options,
		config: configPath ?? false,
		coverage: covered
			? {
					enabled: true,
					reporter: [["lcovonly", { file: "coverage.dat", projectRoot: copy }]],
					reportsDirectory,
				}
			: { enabled: false },
		include: chosen.map((file) => globOf(testRoot, file)),
		outputFile: { junit: XML_OUTPUT_FILE },
		passWithNoTests: false,
		reporters: ["default", "junit"],
		root: testRoot,
		watch: false,
	},
	{
		cacheDir: path.join(tree, "cache"),
		plugins,
		server: { fs: { strict: false } },
		test: { ...injected, resolveSnapshotPath: snapshotPath },
	},
);
await vitest.close();
checkRan(vitest, chosen);
if (covered && !process.exitCode) {
	const report = path.join(reportsDirectory, "coverage.dat");
	process.on("exit", () =>
		fs.copyFileSync(report, path.join(COVERAGE_DIR, "_rules_js_report.dat")),
	);
}
