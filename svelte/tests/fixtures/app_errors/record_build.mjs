import { spawn } from "node:child_process";
import { once } from "node:events";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { text } from "node:stream/consumers";

const PACKAGE = "svelte/tests/fixtures/app_errors";
const BINDIR = "bazel-out/config/bin";
const READ_ONLY_DIR = 0o555;
const WRITABLE_DIR = 0o755;
const RUN_DETAILS =
	/(?<=\b(?:build|vite-tool)-)\w{6}\b|\bin [\d.]+m?s$|^ +at .*\n/gm;
const VITE = [
	"node_modules/.aspect_rules_js",
	"node_modules/@tailwindcss/vite",
	"node_modules/svelte",
	"node_modules/@sveltejs/vite-plugin-svelte",
	"node_modules/tailwindcss",
	"node_modules/vite",
];
const TAILWIND_APP = [
	"shared_classes/classes.js",
	"undeclared_input/index.html",
	"undeclared_input/src/style.css",
	"undeclared_input/vite.config.mjs",
];

const FAKE_SYNC = `
const fs = require("node:fs");
if (process.argv[2] === "killed") {
	process.stdout.write("syncing\\n", () => process.kill(process.pid, "SIGKILL"));
} else {
	fs.mkdirSync("types", { recursive: true });
	fs.writeFileSync("types/app.d.ts", "export {};\\n");
	process.stdout.write("x".repeat(2 * 1024 * 1024));
}
`;

const [scenario, record] = process.argv.slice(2);
const tool = path.resolve(
	process.env.RUNFILES_DIR ?? process.env.JS_BINARY__RUNFILES,
	process.env.VITE_TOOL,
);
const modulesDir = fs.realpathSync("node_modules");
const tmp = fs.realpathSync.native(
	fs.mkdtempSync(path.join(os.tmpdir(), "record-build-")),
);

function scratchDir() {
	return fs.mkdtempSync(path.join(tmp, "build-"));
}

function toPosix(file) {
	return file.split(path.sep).join("/");
}

function buildTree(repo = "") {
	const bin = path.join(scratchDir(), BINDIR);
	const fixtures = path.posix.join(repo, PACKAGE);
	fs.cpSync(PACKAGE, path.join(bin, fixtures), {
		dereference: true,
		recursive: true,
	});
	fs.symlinkSync(modulesDir, path.join(bin, "node_modules"), "junction");
	return { bin, fixtures };
}

function outputFiles(out) {
	if (!fs.existsSync(out)) {
		return {};
	}
	const entries = fs
		.readdirSync(out, { recursive: true })
		.map((file) => [file, fs.lstatSync(path.join(out, file))])
		.filter(([, stat]) => !stat.isDirectory())
		.map(([name, stat]) => {
			const file = path.join(out, name);
			const content = stat.isSymbolicLink()
				? { link: fs.readlinkSync(file) }
				: { text: fs.readFileSync(file, "utf8") };
			return [toPosix(name), content];
		});
	return Object.fromEntries(entries.sort(([a], [b]) => (a < b ? -1 : 1)));
}

async function build(
	{ bin, fixtures },
	app,
	inputs,
	{
		env,
		modules = VITE,
		temp = scratchDir(),
		builder = "vite",
		config = "vite.config.mjs",
	} = {},
) {
	const cwd = path.join(bin, fixtures, app);
	const list = path.join(scratchDir(), "inputs");
	fs.writeFileSync(
		list,
		[...inputs.map((input) => `${fixtures}/${input}`), ...modules].join("\n"),
	);
	const child = spawn(process.execPath, [tool, builder, "o", config], {
		cwd,
		env: {
			...process.env,
			BAZEL_BINDIR: BINDIR,
			TEMP: temp,
			TMP: temp,
			TMPDIR: temp,
			VITE_TOOL_INPUTS: list,
			...env,
		},
		stdio: ["ignore", "ignore", "pipe"],
	});
	const [stderr, [status, signal]] = await Promise.all([
		text(child.stderr),
		once(child, "close"),
	]);
	if (status === null) {
		throw new Error(`the Vite build of ${app} was killed by ${signal}`);
	}
	return {
		files: outputFiles(path.join(cwd, "o")),
		status,
		stderr: stderr
			.replaceAll(tmp, "")
			.replaceAll(toPosix(tmp), "")
			.replaceAll(RUN_DETAILS, ""),
	};
}

async function buildReadOnlyInput() {
	const tree = buildTree();
	const dir = path.join(tree.bin, tree.fixtures, "shared_classes");
	const temp = scratchDir();
	fs.chmodSync(dir, READ_ONLY_DIR);
	try {
		const result = await build(
			tree,
			"undeclared_input",
			TAILWIND_APP.map((input) => input.replace("/classes.js", "")),
			{ temp },
		);
		return { ...result, leftovers: fs.readdirSync(temp) };
	} finally {
		fs.chmodSync(dir, WRITABLE_DIR);
	}
}

async function buildTwoCheckouts() {
	const meeting = scratchDir();
	const temp = scratchDir();
	const builds = await Promise.all(
		["first", "second"].map(async (checkout) => {
			const tree = buildTree();
			const page = path.join(tree.bin, tree.fixtures, "meeting/index.html");
			const html = fs.readFileSync(page, "utf8");
			fs.rmSync(page);
			fs.writeFileSync(page, html.replace("shared", checkout));
			const result = await build(
				tree,
				"meeting",
				["meeting/index.html", "meeting/vite.config.mjs"],
				{ env: { MEETING_DIR: meeting }, temp },
			);
			fs.writeFileSync(path.join(meeting, checkout), "");
			return { ...result, checkout };
		}),
	);
	return { builds, leftovers: fs.readdirSync(temp) };
}

function typesStep(mode) {
	const tree = buildTree();
	const app = path.join(tree.bin, tree.fixtures, "types_step");
	const sync = path.join(app, "node_modules/fake_sync");
	fs.mkdirSync(sync, { recursive: true });
	fs.writeFileSync(path.join(sync, "package.json"), '{"bin":"cli.cjs"}');
	fs.writeFileSync(path.join(sync, "cli.cjs"), FAKE_SYNC);
	const step = {
		package: "fake_sync",
		command: [mode],
		outs: ["types"],
		declarations: ["types/app.d.ts"],
	};
	return build(tree, "types_step", ["types_step/node_modules/fake_sync"], {
		builder: "types",
		config: JSON.stringify(step),
		modules: [],
	});
}

const CASES = {
	bundler_checks: () =>
		build(buildTree(), "bundler_checks", [
			"bundler_checks/index.html",
			"bundler_checks/vite.config.mjs",
		]),
	compile_error: () =>
		build(buildTree(), "build_fail", [
			"build_fail/index.html",
			"build_fail/src/Broken.svelte",
			"build_fail/src/main.js",
			"build_fail/vite.config.mjs",
		]),
	external_module: () =>
		build(buildTree("external/app+"), "undeclared_input", TAILWIND_APP),
	missing_input: () =>
		build(buildTree(), "undeclared_input", [
			...TAILWIND_APP,
			"undeclared_input/src/absent.js",
		]),
	missing_package: () =>
		build(buildTree(), "undeclared_input", TAILWIND_APP, {
			modules: VITE.filter((entry) => entry !== "node_modules/tailwindcss"),
		}),
	output_link: () =>
		build(
			buildTree(),
			"output_link",
			["output_link/index.html", "output_link/vite.config.mjs"],
			{ modules: ["node_modules/.aspect_rules_js", "node_modules/vite"] },
		),
	read_only_input: buildReadOnlyInput,
	types_step_killed: () =>
		process.platform === "win32" ? null : typesStep("killed"),
	types_step_loud: () => typesStep("loud"),
	two_checkouts: buildTwoCheckouts,
	undeclared_input: () => build(buildTree(), "undeclared_input", TAILWIND_APP),
};

try {
	const result = await CASES[scenario]();
	fs.writeFileSync(record, JSON.stringify(result));
} finally {
	fs.rmSync(tmp, { force: true, maxRetries: 3, recursive: true });
}
