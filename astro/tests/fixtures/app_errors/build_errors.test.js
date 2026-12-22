import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(
	process.env.RUNFILES_DIR ?? process.env.JS_BINARY__RUNFILES,
	process.env.VITE_TOOL,
);

test("astro_build fails on a page that throws, names the package and leaves no temporary files", () => {
	const tmp = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "build-"));
	const child = spawnSync(
		process.execPath,
		[tool, "astro", path.join(tmp, "o"), "astro.config.mjs"],
		{
			cwd: path.join(here, "build_fail"),
			encoding: "utf8",
			env: {
				...process.env,
				BAZEL_BINDIR: "astro/tests/fixtures/app_errors",
				TEMP: tmp,
				TMP: tmp,
				TMPDIR: tmp,
				VITE_TOOL_PACKAGE: "build_fail",
			},
		},
	);
	expect(child.status).toBe(1);
	expect(child.stderr).toMatch(/^build_fail(\/\S+)?: render boom$/m);
	expect(
		fs.readdirSync(tmp).filter((name) => /^(astro-src|vite-tool)-/.test(name)),
	).toEqual([]);
});
