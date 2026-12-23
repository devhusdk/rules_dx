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

const linked = recordedBuild("output_link");
const describeLinks = linked ? describe : describe.skip;

describeLinks("on a host that allows symbolic links", () => {
	test("a relative link in the output stays relative", () => {
		const { files, status, stderr } = linked;
		expect(stderr).toBe("");
		expect(status).toBe(0);
		expect(files["d/f"]).toEqual({ text: "linked" });
		expect(files["d/rel"]).toEqual({ link: "f" });
	});
});
