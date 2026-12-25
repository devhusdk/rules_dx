import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));

function recordedBuild(app) {
	return JSON.parse(fs.readFileSync(path.join(here, `${app}.json`), "utf8"));
}

test("astro_build fails on a page that throws, names the package and leaves no temporary files", () => {
	const { leftovers, status, stderr } = recordedBuild("build_fail");
	expect(status).toBe(1);
	expect(stderr).toMatch(
		/^astro\/tests\/fixtures\/app_errors\/build_fail(\/\S+)?: render boom$/m,
	);
	expect(leftovers).toEqual([]);
});

test("astro_build names a file of another package by its workspace path", () => {
	const { status, stderr } = recordedBuild("import_fail");
	expect(status).toBe(1);
	expect(stderr).toMatch(
		/^astro\/tests\/fixtures\/app_errors\/shared\/heading\.js:1:\d+: .*"astro\/tests\/fixtures\/app_errors\/shared\/texts\.js"/m,
	);
	expect(stderr).not.toContain(".bazel-bin");
});

test("astro_build does not see a file that is not an input", () => {
	const { status, stderr } = recordedBuild("undeclared_input");
	expect(status).toBe(1);
	expect(stderr).toMatch(/: found \.\.\/notes\/declared\.js$/m);
});

test("the bundler of astro_build does not report timings", () => {
	const { status, stderr } = recordedBuild("bundler_checks");
	expect(status).toBe(1);
	expect(stderr).toMatch(/: timings false and false$/m);
});
