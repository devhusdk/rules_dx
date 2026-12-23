import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(
	process.env.RUNFILES_DIR ?? process.env.JS_BINARY__RUNFILES,
	process.env.VITE_TOOL,
);

const PACKAGE = "svelte/tests/fixtures/app_errors";

function build(app, inputs) {
	const tmp = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "build-"));
	const out = path.join(tmp, "o");
	const list = path.join(tmp, "inputs");
	fs.writeFileSync(
		list,
		inputs.map((input) => `${PACKAGE}/${input}`).join("\n"),
	);
	const { status, stderr } = spawnSync(
		process.execPath,
		[tool, "vite", out, "vite.config.mjs"],
		{
			cwd: path.join(here, app),
			encoding: "utf8",
			env: {
				...process.env,
				BAZEL_BINDIR: ".",
				VITE_TOOL_INPUTS: list,
				VITE_TOOL_PACKAGE: `${PACKAGE}/${app}`,
			},
		},
	);
	return { out, status, stderr };
}

test("svelte_build fails on a compile error and names the file", () => {
	const { out, status, stderr } = build("build_fail", [
		"build_fail/index.html",
		"build_fail/src/Broken.svelte",
		"build_fail/src/main.js",
		"build_fail/vite.config.mjs",
	]);
	expect(status).not.toBe(0);
	expect(stderr).toMatch(/src\/Broken\.svelte:\d+:\d+/);
	expect(fs.existsSync(path.join(out, "index.html"))).toBe(false);
});

test("Tailwind does not see a file that is not an input", () => {
	const { out, status, stderr } = build("undeclared_input", [
		"shared_classes/classes.js",
		"undeclared_input/index.html",
		"undeclared_input/src/style.css",
		"undeclared_input/vite.config.mjs",
	]);
	expect(stderr).toBe("");
	expect(status).toBe(0);
	const [sheet] = fs.readdirSync(path.join(out, "assets"));
	const css = fs.readFileSync(path.join(out, "assets", sheet), "utf8");
	expect(css).toContain(".underline");
	expect(css).toContain(".uppercase");
	expect(css).not.toContain(".italic");
});
