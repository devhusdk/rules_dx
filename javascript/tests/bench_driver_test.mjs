import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";

const ITERATIONS = 3;

const { DX_BENCH_DRIVER, JS_BINARY__RUNFILES, TEST_TMPDIR } = process.env;
const driver = path.resolve(JS_BINARY__RUNFILES, DX_BENCH_DRIVER);
const tinybench = path.join(
	JS_BINARY__RUNFILES,
	"_main/node_modules/tinybench",
);

function run(options, body, dxBench) {
	const dir = fs.mkdtempSync(path.join(TEST_TMPDIR, "bench-"));
	fs.mkdirSync(path.join(dir, "node_modules"));
	fs.symlinkSync(
		fs.realpathSync(tinybench),
		path.join(dir, "node_modules/tinybench"),
		"junction",
	);
	fs.writeFileSync(
		path.join(dir, "sample.mjs"),
		`import { appendFileSync } from "node:fs";
import { Bench } from "tinybench";
const bench = new Bench(${JSON.stringify(options)});
const call = (name) => appendFileSync(new URL(name, import.meta.url), "x");
${body}
export default bench;
`,
	);
	const { DX_BENCH, ...inherited } = process.env;
	const env = { ...inherited, TEST_UNDECLARED_OUTPUTS_DIR: dir };
	if (dxBench !== undefined) {
		env.DX_BENCH = dxBench;
	}
	const result = spawnSync(process.execPath, [driver, "sample.mjs"], {
		cwd: dir,
		encoding: "utf8",
		env,
	});
	const read = (name) => {
		const file = path.join(dir, name);
		return fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
	};
	return {
		status: result.status,
		output: result.stdout + result.stderr,
		calls: (name) => read(name).length,
		report: read("dx-bench.json"),
	};
}

// Why: without async: false, tinybench calls a function once more to see whether it is async.
const two = `bench.add("sync", () => call("sync"), { async: false });
bench.add("async", async () => call("async"));`;

for (const [name, options, dxBench] of [
	["default limits", {}, undefined],
	["limits of the module", { iterations: 5, warmupIterations: 5 }, undefined],
	["concurrent iterations", { concurrency: "task", threshold: 4 }, undefined],
	["DX_BENCH=0", {}, "0"],
]) {
	test(`runs each benchmark once with ${name}`, () => {
		const got = run(options, two, dxBench);
		assert.equal(got.status, 0, got.output);
		assert.deepEqual([got.calls("sync"), got.calls("async")], [1, 1]);
		assert.equal(got.report, "");
	});
}

test("measures under dx bench", () => {
	const options = { iterations: ITERATIONS, time: 0, warmup: false };
	const got = run(options, two, "1");
	assert.equal(got.status, 0, got.output);
	assert.deepEqual(
		[got.calls("sync"), got.calls("async")],
		[ITERATIONS, ITERATIONS],
	);
	const { schema, results } = JSON.parse(got.report);
	assert.equal(schema, "dx-bench/v1");
	assert.deepEqual(
		results.map(({ name, iterations }) => [name, iterations]),
		[
			["sync", ITERATIONS],
			["async", ITERATIONS],
		],
	);
});

for (const dxBench of [undefined, "1"]) {
	test(`fails for a benchmark that throws with DX_BENCH=${dxBench}`, () => {
		const got = run(
			{},
			'bench.add("bad", () => { throw new Error("broken benchmark"); });',
			dxBench,
		);
		assert.equal(got.status, 1, got.output);
		assert.match(
			got.output,
			/benchmark bad did not complete: Error: broken benchmark/,
		);
		assert.equal(got.report, "");
	});
}
