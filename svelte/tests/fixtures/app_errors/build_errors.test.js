import { spawn } from "node:child_process";
import { once } from "node:events";
import fs from "node:fs";
import path from "node:path";
import { text } from "node:stream/consumers";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(
	process.env.RUNFILES_DIR ?? process.env.JS_BINARY__RUNFILES,
	process.env.VITE_TOOL,
);

const PACKAGE = "svelte/tests/fixtures/app_errors";
const BINDIR = "bazel-out/config/bin";
const READ_ONLY_DIR = 0o555;
const WRITABLE_DIR = 0o755;
const MODULES = fs.realpathSync(path.join(here, "../../../../node_modules"));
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

function scratchDir() {
	return fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "build-"));
}

function buildTree(repo = "") {
	const bin = path.join(scratchDir(), BINDIR);
	const fixtures = path.posix.join(repo, PACKAGE);
	fs.cpSync(here, path.join(bin, fixtures), {
		dereference: true,
		recursive: true,
	});
	fs.symlinkSync(MODULES, path.join(bin, "node_modules"), "junction");
	return { bin, fixtures };
}

async function build(
	{ bin, fixtures },
	app,
	inputs,
	{ env, modules = VITE } = {},
) {
	const cwd = path.join(bin, fixtures, app);
	const out = path.join(cwd, "o");
	const list = path.join(scratchDir(), "inputs");
	fs.writeFileSync(
		list,
		[...inputs.map((input) => `${fixtures}/${input}`), ...modules].join("\n"),
	);
	const child = spawn(
		process.execPath,
		[tool, "vite", "o", "vite.config.mjs"],
		{
			cwd,
			env: {
				...process.env,
				BAZEL_BINDIR: BINDIR,
				VITE_TOOL_INPUTS: list,
				...env,
			},
			stdio: ["ignore", "ignore", "pipe"],
		},
	);
	const [stderr, [status]] = await Promise.all([
		text(child.stderr),
		once(child, "close"),
	]);
	return { out, status, stderr };
}

function hostAllowsLinks() {
	try {
		fs.symlinkSync("f", path.join(scratchDir(), "rel"), "file");
		return true;
	} catch (error) {
		if (process.platform === "win32" && error.code === "EPERM") {
			return false;
		}
		throw error;
	}
}

function tailwindClasses(out) {
	const [sheet] = fs.readdirSync(path.join(out, "assets"));
	return fs.readFileSync(path.join(out, "assets", sheet), "utf8");
}

test("svelte_build fails on a compile error and names the file", async () => {
	const { out, status, stderr } = await build(buildTree(), "build_fail", [
		"build_fail/index.html",
		"build_fail/src/Broken.svelte",
		"build_fail/src/main.js",
		"build_fail/vite.config.mjs",
	]);
	expect(status).not.toBe(0);
	expect(stderr).toMatch(/src\/Broken\.svelte:\d+:\d+/);
	expect(fs.existsSync(path.join(out, "index.html"))).toBe(false);
});

test("Tailwind does not see a file that is not an input", async () => {
	const { out, status, stderr } = await build(
		buildTree(),
		"undeclared_input",
		TAILWIND_APP,
	);
	expect(stderr).toBe("");
	expect(status).toBe(0);
	const css = tailwindClasses(out);
	expect(css).toContain(".underline");
	expect(css).toContain(".uppercase");
	expect(css).not.toContain(".italic");
});

test("a read-only directory can be an input", async () => {
	const tree = buildTree();
	const shared = scratchDir();
	const dir = path.join(tree.bin, tree.fixtures, "shared_classes");
	fs.chmodSync(dir, READ_ONLY_DIR);
	const { out, status, stderr } = await build(
		tree,
		"undeclared_input",
		TAILWIND_APP.map((input) => input.replace("/classes.js", "")),
		{ env: { TEMP: shared, TMP: shared, TMPDIR: shared } },
	);
	fs.chmodSync(dir, WRITABLE_DIR);
	expect(stderr).toBe("");
	expect(status).toBe(0);
	expect(tailwindClasses(out)).toContain(".uppercase");
	expect(fs.readdirSync(shared)).toEqual([]);
});

test("an app in an external module builds", async () => {
	const { out, status, stderr } = await build(
		buildTree("external/app+"),
		"undeclared_input",
		TAILWIND_APP,
	);
	expect(stderr).toBe("");
	expect(status).toBe(0);
	expect(tailwindClasses(out)).toContain(".uppercase");
});

test("a listed input that does not exist fails the build", async () => {
	const { status, stderr } = await build(buildTree(), "undeclared_input", [
		...TAILWIND_APP,
		"undeclared_input/src/absent.js",
	]);
	expect(status).not.toBe(0);
	expect(stderr).toContain(
		`the input ${PACKAGE}/undeclared_input/src/absent.js does not exist`,
	);
});

test("an npm package that is not an input does not resolve", async () => {
	const { status, stderr } = await build(
		buildTree(),
		"undeclared_input",
		TAILWIND_APP,
		{ modules: VITE.filter((entry) => entry !== "node_modules/tailwindcss") },
	);
	expect(status).not.toBe(0);
	expect(stderr).toContain("tailwindcss/utilities");
});

test("two checkouts can build the same app at once", async () => {
	const meeting = scratchDir();
	const shared = scratchDir();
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
				{
					env: {
						MEETING_DIR: meeting,
						TEMP: shared,
						TMP: shared,
						TMPDIR: shared,
					},
				},
			);
			fs.writeFileSync(path.join(meeting, checkout), "");
			return { ...result, checkout };
		}),
	);
	for (const { checkout, out, status, stderr } of builds) {
		expect(stderr).toBe("");
		expect(status).toBe(0);
		expect(fs.readFileSync(path.join(out, "index.html"), "utf8")).toContain(
			`<p>${checkout}</p>`,
		);
	}
	expect(fs.readdirSync(shared)).toEqual([]);
});

const describeLinks = hostAllowsLinks() ? describe : describe.skip;

describeLinks("on a host that allows symbolic links", () => {
	test("a relative link in the output stays relative", async () => {
		const { out, status, stderr } = await build(buildTree(), "output_link", [
			"output_link/index.html",
			"output_link/vite.config.mjs",
		]);
		expect(stderr).toBe("");
		expect(status).toBe(0);
		const link = path.join(out, "d/rel");
		expect(fs.readlinkSync(link)).toBe("f");
		expect(fs.readFileSync(link, "utf8")).toBe("linked");
	});
});
