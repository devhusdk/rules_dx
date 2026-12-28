import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));

function recordedBuild(name) {
	return JSON.parse(fs.readFileSync(path.join(here, `${name}.json`), "utf8"));
}

function tailwindClasses(files) {
	const sheet = Object.keys(files).find((file) => file.endsWith(".css"));
	return files[sheet].text;
}

test("svelte_build fails on a compile error and names the file", () => {
	const { files, status, stderr } = recordedBuild("compile_error");
	expect(status).toBe(1);
	expect(stderr).toMatch(/src\/Broken\.svelte:\d+:\d+/);
	expect(files).toEqual({});
});

test("the bundler does not report timings and keeps the other checks of the app", () => {
	const { files, status, stderr } = recordedBuild("bundler_checks");
	expect(stderr).toBe("");
	expect(status).toBe(0);
	const checks = { bundlerTimings: false, circularDependency: true };
	expect(JSON.parse(files["checks.json"].text)).toEqual({
		build: checks,
		worker: checks,
	});
});

test("Tailwind does not see a file that is not an input", () => {
	const { files, status, stderr } = recordedBuild("undeclared_input");
	expect(stderr).toBe("");
	expect(status).toBe(0);
	const css = tailwindClasses(files);
	expect(css).toContain(".underline");
	expect(css).toContain(".uppercase");
	expect(css).not.toContain(".italic");
});

test("a read-only directory can be an input", () => {
	const { files, leftovers, status, stderr } = recordedBuild("read_only_input");
	expect(stderr).toBe("");
	expect(status).toBe(0);
	expect(tailwindClasses(files)).toContain(".uppercase");
	expect(leftovers).toEqual([]);
});

test("an app in an external module builds", () => {
	const { files, status, stderr } = recordedBuild("external_module");
	expect(stderr).toBe("");
	expect(status).toBe(0);
	expect(tailwindClasses(files)).toContain(".uppercase");
});

test("a listed input that does not exist fails the build", () => {
	const { status, stderr } = recordedBuild("missing_input");
	expect(status).not.toBe(0);
	expect(stderr).toContain(
		"the input svelte/tests/fixtures/app_errors/undeclared_input/src/absent.js does not exist",
	);
});

test("an npm package that is not an input does not resolve", () => {
	const { status, stderr } = recordedBuild("missing_package");
	expect(status).not.toBe(0);
	expect(stderr).toContain("tailwindcss/utilities");
});

test("two checkouts can build the same app at once", () => {
	const { builds, leftovers } = recordedBuild("two_checkouts");
	expect(builds.map(({ checkout }) => checkout)).toEqual(["first", "second"]);
	for (const { checkout, files, status, stderr } of builds) {
		expect(stderr).toBe("");
		expect(status).toBe(0);
		expect(files["index.html"].text).toContain(`<p>${checkout}</p>`);
	}
	expect(leftovers).toEqual([]);
});

test("a types step may print more than a mebibyte", () => {
	const { status, stderr } = recordedBuild("types_step_loud");
	expect(stderr).toBe("");
	expect(status).toBe(0);
});

const killed = recordedBuild("types_step_killed");
const describeSignals = killed ? describe : describe.skip;

describeSignals("on a host with signals", () => {
	test("a killed types step names its command and the signal", () => {
		const { status, stderr } = killed;
		expect(status).toBe(2);
		expect(stderr).toContain("syncing");
		expect(stderr).toContain("`fake_sync killed` did not finish: SIGKILL");
	});
});

test("a relative link in the output stays relative", () => {
	const record = path.join(process.env.TEST_TMPDIR, "output_link.json");
	const run = spawnSync(
		process.execPath,
		[path.join(here, "record_build.mjs"), "output_link", record],
		{
			encoding: "utf8",
			env: {
				...process.env,
				RUNFILES_DIR: process.env.JS_BINARY__RUNFILES,
			},
		},
	);
	expect(run).toMatchObject({ status: 0, stderr: "" });
	const { files, status, stderr } = JSON.parse(fs.readFileSync(record, "utf8"));
	const refused = process.env.DX_WINDOWS_SYMLINKS === "off";
	if (!refused && process.platform === "win32" && stderr.includes("EPERM")) {
		throw new Error(
			`Windows refused to create a link. Turn on Developer Mode, or run Bazel with --test_env=DX_WINDOWS_SYMLINKS=off.\n${stderr}`,
		);
	}
	const built = {
		files: expect.objectContaining({
			"d/f": { text: "linked" },
			"d/rel": { link: "f" },
		}),
		status: 0,
		stderr: "",
	};
	const failed = {
		files: {},
		status: 1,
		stderr: expect.stringContaining("EPERM"),
	};
	expect({ files, status, stderr }).toEqual(refused ? failed : built);
});
