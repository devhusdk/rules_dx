import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(
	process.env.RUNFILES_DIR ?? process.env.JS_BINARY__RUNFILES,
	process.env.VITE_TOOL,
);

function build(app) {
	const tmp = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "build-"));
	const child = spawnSync(
		process.execPath,
		[tool, "astro", path.join(tmp, "o"), "astro.config.mjs"],
		{
			cwd: path.join(here, app),
			encoding: "utf8",
			env: {
				...process.env,
				BAZEL_BINDIR: "astro/tests/fixtures/app_errors",
				TEMP: tmp,
				TMP: tmp,
				TMPDIR: tmp,
				VITE_TOOL_PACKAGE: app,
			},
		},
	);
	return { ...child, tmp };
}

test("astro_build fails on a page that throws, names the package and leaves no temporary files", () => {
	const { status, stderr, tmp } = build("build_fail");
	expect(status).toBe(1);
	expect(stderr).toMatch(/^build_fail(\/\S+)?: render boom$/m);
	expect(
		fs.readdirSync(tmp).filter((name) => /^(astro-src|vite-tool)-/.test(name)),
	).toEqual([]);
});

test("astro_build names a file of another package by its workspace path", () => {
	const { status, stderr } = build("import_fail");
	expect(status).toBe(1);
	expect(stderr).toMatch(/^shared\/heading\.js:1:\d+: .*"shared\/texts\.js"/m);
	expect(stderr).not.toContain(".bazel-bin");
});
