import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";

const { DX_VITEST_DRIVER, JS_BINARY__RUNFILES, TEST_TMPDIR } = process.env;
const driver = path.resolve(JS_BINARY__RUNFILES, DX_VITEST_DRIVER);
const packages = path.join(JS_BINARY__RUNFILES, "_main/node_modules");

const passing = 'import { test } from "vitest";\ntest("works", () => {});\n';
const failing =
	'import { test } from "vitest";\ntest("breaks", () => { throw new Error("broken"); });\n';

const helper = `import { test as base } from "vitest";
export const test = base.extend({ size: 1 });
export const wide = test.extend({ width: 2 });
export function shared() {
	test("shared", () => {});
}
`;
const usesHelper = `import { shared, wide } from "./helper.js";
wide("extended", () => {});
shared();
`;
const looped = `import { describe, test } from "vitest";
[1].forEach((size) => {
	describe.skipIf(!size)("sizes", () => {
		test.each([size])("each %i", () => {});
		test(\`loop \${size}\`, () => {});
	});
});
`;

const linkedSetup = path.join(
	fs.mkdtempSync(path.join(TEST_TMPDIR, "linked-")),
	"setup.js",
);
fs.writeFileSync(linkedSetup, "globalThis.fromSetup = true;\n");
const browserLike = `export default {
	name: "browser-like",
	viteEnvironment: "client",
	setup: () => ({ teardown() {} }),
};
`;

function withoutParser(installed) {
	const vitest = fs.mkdtempSync(path.join(TEST_TMPDIR, "vitest-"));
	fs.cpSync(installed, vitest, { recursive: true });
	const node = path.join(vitest, "dist/node.js");
	fs.renameSync(node, path.join(vitest, "dist/all.js"));
	fs.writeFileSync(node, 'export { parseCLI, startVitest } from "./all.js";\n');
	fs.symlinkSync(
		path.dirname(installed),
		path.join(vitest, "node_modules"),
		"junction",
	);
	return vitest;
}

const cases = [
	{
		name: "gives the tests Vitest globals where the target asks for them",
		files: { "a.test.js": 'test("global", () => {});\n' },
		env: { DX_VITEST_GLOBALS: "1" },
		status: 0,
		xml: [/name="global"/],
	},
	{
		name: "reports each test of a failing file",
		files: { "a.test.js": passing, "b.test.js": failing },
		status: 1,
		xml: [/name="works"/, /name="breaks"/, /<failure message="broken"/],
	},
	{
		name: "runs the modules of a target that names no test file",
		files: { "helper.js": passing },
		status: 0,
		xml: [/name="works"/],
	},
	{
		name: "leaves out the helpers of a target",
		files: { "a_test.js": usesHelper, "helper.js": helper },
		status: 0,
		xml: [/name="extended"/, /name="shared"/],
	},
	{
		name: "leaves out a helper with JSX",
		files: {
			"a.test.js": passing,
			"view.jsx":
				"export const View = ({ name }) => <p title={name}>{name}</p>;\n",
		},
		status: 0,
		xml: [/name="works"/],
	},
	{
		name: "leaves out the helpers with a Vitest that exports no parser",
		files: { "a_test.js": usesHelper, "helper.js": helper },
		vitest: withoutParser,
		status: 0,
		xml: [/name="extended"/, /name="shared"/],
	},
	{
		name: "runs a file with tests whose name is not a test name",
		files: { "a.test.js": passing, "checks.js": failing },
		status: 1,
		xml: [/name="works"/, /<failure message="broken"/],
	},
	{
		name: "runs a file that makes its tests in a loop",
		files: { "a.test.js": passing, "looped.js": looped },
		status: 0,
		xml: [/name="works"/, /sizes &gt; each 1"/, /sizes &gt; loop 1"/],
	},
	{
		name: "ignores declarations and maps",
		files: {
			"a.test.d.ts": "export {};\n",
			"a.test.js": passing,
			"a.test.js.map": "{}",
		},
		status: 0,
		xml: [/a\.test\.js/],
	},
	{
		name: "runs a file whose name is a glob",
		files: { "[id].test.js": passing },
		status: 0,
		xml: [/\[id\]\.test\.js/],
	},
	{
		name: "runs a file with a space and an apostrophe in its name",
		files: { "it's one.test.js": passing },
		status: 0,
		xml: [/one\.test\.js/],
	},
	{
		name: "fails for a file without tests",
		files: { "a.test.js": "export {};\n" },
		status: 1,
		output: /No test suite found/,
	},
	{
		name: "fails for a snapshot that is not written yet",
		files: {
			"a.test.js":
				'import { expect, test } from "vitest";\ntest("snap", () => expect(1).toMatchSnapshot());\n',
		},
		status: 1,
		output: /Snapshot `snap 1` mismatched/,
	},
	{
		name: "fails for a target without modules",
		files: { "notes.txt": "" },
		status: 1,
		output: /srcs hold no JavaScript or TypeScript test file/,
	},
	{
		name: "takes the config out of the files of a library",
		files: { "a.test.js": 'test("global", () => {});\n' },
		config: {
			"shared.js": 'throw new Error("not the config");\n',
			"vitest.config.js": "export default { test: { globals: true } };\n",
		},
		status: 0,
		xml: [/name="global"/],
	},
	{
		name: "runs a project that extends the config by its TypeScript name",
		files: { "a.test.js": 'test("extended", () => {});\n' },
		config: {
			"vitest.config.js":
				'export default { test: { globals: true, projects: [{ extends: "./vitest.config.ts", test: { name: "unit", include: ["*.test.{js,ts}"] } }] } };\n',
		},
		status: 0,
		xml: [/name="extended"/],
	},
	{
		name: "fails when the config cannot be told apart",
		files: { "a.test.js": passing },
		config: { "one.js": "", "two.js": "" },
		status: 1,
		output: /config must give one JavaScript or TypeScript file/,
	},
	{
		name: "fails when the config leaves out a test file",
		files: { "a.test.js": passing, "b.test.js": passing },
		config: {
			"vitest.config.js": 'export default { test: { exclude: ["b.*"] } };\n',
		},
		status: 1,
		output: /vitest did not run b\.test\.js/,
	},
	{
		name: "runs the files that match the test filter",
		files: { "a.test.js": passing, "b.test.js": failing },
		env: { TESTBRIDGE_TEST_ONLY: "a.test" },
		status: 0,
		xml: [/name="works"/],
	},
	{
		name: "fails when no file matches the test filter",
		files: { "a.test.js": passing },
		env: { TESTBRIDGE_TEST_ONLY: "absent" },
		status: 1,
		output: /no test file matches the test filter absent/,
	},
	{
		name: "matches the test filter against the TypeScript name of a source",
		files: { "a.test.js": passing, "b.test.js": failing },
		env: { TESTBRIDGE_TEST_ONLY: "app/a\\.test\\.ts$" },
		status: 0,
		xml: [/name="works"/],
	},
	{
		name: "does not match the test filter against the copy it runs in",
		files: { "a.test.js": passing },
		env: { TESTBRIDGE_TEST_ONLY: "vitest-" },
		status: 1,
		output: /no test file matches the test filter vitest-/,
	},
	{
		name: "names a test filter that is not a regular expression",
		files: { "a.test.js": passing },
		env: { TESTBRIDGE_TEST_ONLY: "works(" },
		status: 1,
		output: /test filter works\( is not a regular expression/,
	},
	{
		name: "passes arguments on to vitest",
		files: { "a.test.js": passing + failing.split("\n")[1] },
		args: ["-t", "works"],
		status: 0,
		xml: [/name="works"/],
	},
	{
		name: "loads a setup file that a plugin adds from outside the root",
		files: {
			"a.test.js":
				'import { expect, test } from "vitest";\ntest("ready", () => expect(globalThis.fromSetup).toBe(true));\n',
		},
		config: {
			"vitest.config.js": `export default {
	plugins: [{ name: "setup", config: () => ({ test: { setupFiles: [${JSON.stringify(linkedSetup)}] } }) }],
	test: { environment: "./environment.js" },
};
`,
			"environment.js": browserLike,
		},
		status: 0,
		xml: [/name="ready"/],
	},
	{
		name: "names the package that is not linked",
		files: { "a.test.js": passing },
		linked: false,
		status: 1,
		output: /cannot load vitest\/node .* \(MODULE_NOT_FOUND\)/,
	},
];

function bazelQuoted(file) {
	return /^[\w@%+:,./-]+$/.test(file)
		? file
		: `'${file.replaceAll("'", "'\\''")}'`;
}

function run({
	files,
	config = {},
	env = {},
	args = [],
	linked = true,
	vitest = (installed) => installed,
}) {
	const runfiles = fs.mkdtempSync(path.join(TEST_TMPDIR, "runfiles-"));
	const workspace = path.join(runfiles, "_main");
	const app = path.join(workspace, "app");
	fs.mkdirSync(app, { recursive: true });
	for (const [name, text] of Object.entries({
		...files,
		...config,
		"package.json": '{"type":"module"}',
	})) {
		fs.writeFileSync(path.join(app, name), text);
	}
	if (linked) {
		const modules = path.join(workspace, "node_modules");
		fs.mkdirSync(modules);
		fs.symlinkSync(
			vitest(fs.realpathSync(path.join(packages, "vitest"))),
			path.join(modules, "vitest"),
			"junction",
		);
	}
	const list = (names) =>
		Object.keys(names)
			.map((name) => bazelQuoted(`_main/app/${name}`))
			.join(" ");
	const report = path.join(runfiles, "test.xml");
	const { COVERAGE_OUTPUT_FILE, TESTBRIDGE_TEST_ONLY, ...inherited } =
		process.env;
	const result = spawnSync(process.execPath, [driver, ...args], {
		cwd: app,
		encoding: "utf8",
		env: {
			...inherited,
			DX_VITEST_CONFIG: list(config),
			DX_VITEST_SRCS: list(files),
			JS_BINARY__RUNFILES: runfiles,
			JS_BINARY__WORKSPACE: "_main",
			NO_COLOR: "1",
			XML_OUTPUT_FILE: report,
			...env,
		},
	});
	return {
		status: result.status,
		output: result.stdout + result.stderr,
		xml: fs.existsSync(report) ? fs.readFileSync(report, "utf8") : "",
	};
}

for (const { name, status, output = /(?:)/, xml = [], ...input } of cases) {
	test(name, () => {
		const got = run(input);
		assert.equal(got.status, status, got.output);
		assert.match(got.output, output);
		for (const pattern of xml) {
			assert.match(got.xml, pattern);
		}
	});
}

test("every file runs in exactly one shard", () => {
	const files = {
		"a.test.js": passing,
		"b.test.js": passing,
		"c.test.js": passing,
	};
	const shards = [["a.test.js"], ["b.test.js"], ["c.test.js"], []];
	const ran = shards.map((_, index) => {
		const status = path.join(
			fs.mkdtempSync(path.join(TEST_TMPDIR, "shard-")),
			"status",
		);
		const got = run({
			files,
			env: {
				TEST_SHARD_INDEX: String(index),
				TEST_SHARD_STATUS_FILE: status,
				TEST_TOTAL_SHARDS: String(shards.length),
			},
		});
		assert.equal(got.status, 0, got.output);
		assert.equal(fs.existsSync(status), true);
		return [...got.xml.matchAll(/<testsuite name="([^"]+)"/g)].map(
			([, file]) => file,
		);
	});
	assert.deepEqual(ran, shards);
});
