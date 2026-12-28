import {
	existsSync,
	mkdirSync,
	readFileSync,
	rmSync,
	writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const PLUGINS = {
	"prettier-plugin-astro": [".astro"],
	"prettier-plugin-svelte": [".svelte"],
	"@prettier/plugin-xml": [
		".csproj",
		".fsproj",
		".wsdl",
		".xml",
		".xsd",
		".xsl",
		".xslt",
	],
	"prettier-plugin-gherkin": [".feature"],
	"@prettier/plugin-php": [".php"],
	"prettier-plugin-tailwindcss": [],
};
const PHP_PLUGIN = "@prettier/plugin-php";
const PHP_SHEBANG = /^#!.*[/ \t]php[0-9.]*([ \t]|$)/;
const DOCKERFILE_PLUGIN = "prettier-plugin-sh";
const RESERVED = [
	"--config",
	"--no-config",
	"--config-precedence",
	"--plugin",
	"--ignore-path",
];

const DX_CONFIG = "--dx-config";

function fail(message) {
	process.stderr.write(`prettier: ${message}\n`);
	process.exit(2);
}

const dxConfigs = [];
const args = process.argv.slice(2).filter((arg) => {
	if (arg === DX_CONFIG) {
		fail(`${DX_CONFIG} needs a value: ${DX_CONFIG}=<absolute path>`);
	}
	if (!arg.startsWith(`${DX_CONFIG}=`)) {
		return true;
	}
	dxConfigs.push(arg.slice(DX_CONFIG.length + 1));
	return false;
});
if (dxConfigs.length > 1) {
	fail(`${DX_CONFIG} was passed ${dxConfigs.length} times`);
}
const [dxConfig] = dxConfigs;
if (dxConfig !== undefined && (dxConfig === "" || !path.isAbsolute(dxConfig))) {
	fail(
		`${DX_CONFIG} must be an absolute path, got ${JSON.stringify(dxConfig)}`,
	);
}
const reserved = args.find((arg) =>
	RESERVED.some((flag) => arg === flag || arg.startsWith(`${flag}=`)),
);
if (reserved !== undefined) {
	process.stderr.write(
		`prettier: ${reserved.split("=")[0]} is set by dx and cannot be passed\n`,
	);
	process.exit(2);
}
const isAvdl = (arg) =>
	!arg.startsWith("-") && arg.toLowerCase().endsWith(".avdl");
function isHelmOnly(arg) {
	if (arg.startsWith("-")) {
		return false;
	}
	const base = path.basename(arg).toLowerCase();
	if (
		base.endsWith(".tpl") ||
		base.endsWith(".txt") ||
		base === ".helmignore"
	) {
		return true;
	}
	for (
		let dir = path.dirname(arg);
		path.basename(dir) !== "" && dir !== path.dirname(dir);
		dir = path.dirname(dir)
	) {
		if (
			path.basename(dir) === "templates" &&
			existsSync(path.join(path.dirname(dir), "Chart.yaml"))
		) {
			return true;
		}
	}
	return false;
}
function isPhpProgram(file) {
	if (file.startsWith("-") || path.extname(file) !== "" || !existsSync(file)) {
		return false;
	}
	const [firstLine] = readFileSync(file, "utf8").split("\n", 1);
	return PHP_SHEBANG.test(firstLine);
}
function isDockerfileName(file) {
	const base = path.basename(file);
	if (base.endsWith(".dockerignore")) {
		return false;
	}
	const stems = ["dockerfile", "containerfile"];
	const suffixes = [".dockerfile", ".containerfile"];
	return (
		stems.some(
			(stem) =>
				base === stem ||
				(base.startsWith(`${stem}.`) && base.length > stem.length + 1),
		) ||
		suffixes.some(
			(suffix) => base.endsWith(suffix) && base.length > suffix.length,
		)
	);
}
function pluginsFor(names) {
	const lower = names.map((file) => file.toLowerCase());
	const needed = Object.entries(PLUGINS)
		.filter(([, extensions]) =>
			lower.some((file) =>
				extensions.some((extension) => file.endsWith(extension)),
			),
		)
		.map(([name]) => name);
	if (lower.some(isDockerfileName)) {
		needed.push(DOCKERFILE_PLUGIN);
	}
	if (names.some(isPhpProgram) && !needed.includes(PHP_PLUGIN)) {
		needed.push(PHP_PLUGIN);
	}
	return needed.map((name) => fileURLToPath(import.meta.resolve(name)));
}
// Why: prettier looks up the plugins a config names from the working directory, which holds none of the plugins dx ships.
async function linkConfigPlugins(config, sources) {
	const { resolveConfig } = await import("prettier");
	const configs = await Promise.all(
		sources.map((file) =>
			resolveConfig(file, { config, editorconfig: false }).catch(() => null),
		),
	);
	const named = new Set(configs.flatMap((found) => found?.plugins ?? []));
	const shipped = [...Object.keys(PLUGINS), DOCKERFILE_PLUGIN];
	for (const name of shipped.filter((entry) => named.has(entry))) {
		const stub = path.resolve("node_modules", name);
		if (!existsSync(stub)) {
			mkdirSync(stub, { recursive: true });
			writeFileSync(
				path.join(stub, "package.json"),
				JSON.stringify({ type: "module", main: "index.js" }),
			);
			writeFileSync(
				path.join(stub, "index.js"),
				`import * as plugin from ${JSON.stringify(import.meta.resolve(name))};\nexport default plugin.default ?? plugin;\n`,
			);
			process.on("exit", () => rmSync(stub, { recursive: true }));
		}
	}
}
function inChart(file) {
	let dir = path.dirname(path.resolve(file));
	while (!existsSync(path.join(dir, "Chart.yaml"))) {
		if (dir === path.dirname(dir)) {
			return false;
		}
		dir = path.dirname(dir);
	}
	return true;
}
// Why: a chart also holds Chart.lock, a LICENSE and files of any other type, and prettier fails on a file it has no parser for.
async function isOtherChartFile(arg) {
	if (
		arg.startsWith("-") ||
		arg.toLowerCase().endsWith(".template") ||
		isPhpProgram(arg) ||
		!inChart(arg)
	) {
		return false;
	}
	const { getFileInfo } = await import("prettier");
	const { inferredParser } = await getFileInfo(arg, {
		plugins: pluginsFor([arg]),
		resolveConfig: false,
	});
	return inferredParser === null;
}
const skipped = await Promise.all(
	args.map(
		async (arg) =>
			isAvdl(arg) || isHelmOnly(arg) || (await isOtherChartFile(arg)),
	),
);
const forwarded = args.filter((_, index) => !skipped[index]);
if (
	forwarded.length < args.length &&
	forwarded.every((arg) => arg.startsWith("-"))
) {
	process.exit(0);
}
const paths = forwarded.filter((arg) => !arg.startsWith("-"));
const files = paths.map((arg) => arg.toLowerCase());
if (dxConfig !== undefined) {
	await linkConfigPlugins(dxConfig, paths);
}
const plugins = pluginsFor(paths).map((plugin) => `--plugin=${plugin}`);
const phpPrograms = paths.some(isPhpProgram);
const dockerfiles = files.length > 0 && files.every(isDockerfileName);
const parser = dockerfiles ? ["--parser=dockerfile"] : [];
if (
	phpPrograms &&
	paths.every((arg) => arg.toLowerCase().endsWith(".php") || isPhpProgram(arg))
) {
	parser.push("--parser=php");
}
function templateParser(file) {
	const lower = file.toLowerCase();
	if (lower.endsWith(".json")) {
		return "json";
	}
	if (lower.endsWith(".yaml") || lower.endsWith(".yml")) {
		return "yaml";
	}
	if (!lower.endsWith(".template")) {
		return undefined;
	}
	return readFileSync(file, "utf8").trimStart().startsWith("{")
		? "json"
		: "yaml";
}
const templates = forwarded.filter(
	(arg) => !arg.startsWith("-") && arg.toLowerCase().endsWith(".template"),
);
if (templates.length > 0) {
	const parsers = new Set(
		forwarded.filter((arg) => !arg.startsWith("-")).map(templateParser),
	);
	if (parsers.size !== 1 || parsers.has(undefined)) {
		fail(
			`.template files need a batch of one format (all JSON or all YAML): ${templates.join(", ")}`,
		);
	}
	parser.push(`--parser=${[...parsers][0]}`);
}
const options = `--config=${dxConfig ?? fileURLToPath(new URL("prettier_config.json", import.meta.url))}`;
const ignore = `--ignore-path=${fileURLToPath(new URL("./prettier_ignore", import.meta.url))}`;
process.argv.splice(
	2,
	args.length,
	...plugins,
	...parser,
	options,
	ignore,
	...forwarded,
);
createRequire(import.meta.url)("prettier/bin/prettier.cjs");
