import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const [, , target] = process.argv;
if (!target) {
	process.stderr.write("usage: bench_driver.mjs <bench module>\n");
	process.exit(2);
}

const mod = await import(pathToFileURL(path.resolve(target)).href);
const bench = mod.default ?? mod.bench;
if (!bench || typeof bench.run !== "function") {
	process.stderr.write(
		`${target} must export a tinybench Bench as its default export\n`,
	);
	process.exit(2);
}

// Why: a plain test run proves that each benchmark works; only dx bench measures.
const measure = process.env.DX_BENCH === "1";
if (!measure) {
	Object.assign(bench, { iterations: 1, time: 0, warmup: false });
}
await bench.run();

const results = [];
for (const task of bench.tasks) {
	const { result } = task;
	if (result?.state !== "completed") {
		process.stderr.write(
			`benchmark ${task.name} did not complete: ${result?.error?.stack ?? result?.state}\n`,
		);
		process.exit(1);
	}
	results.push({
		name: task.name,
		unit: "ms",
		mean: result.latency.mean,
		stddev: result.latency.sd,
		iterations: result.latency.samplesCount,
	});
}

if (!measure) {
	process.stdout.write(`ran ${results.length} benchmarks once\n`);
	process.exit(0);
}

const dir = process.env.TEST_UNDECLARED_OUTPUTS_DIR;
if (dir) {
	mkdirSync(dir, { recursive: true });
	writeFileSync(
		path.join(dir, "dx-bench.json"),
		JSON.stringify({ schema: "dx-bench/v1", results }),
	);
}
for (const { name, unit, mean, stddev, iterations } of results) {
	process.stdout.write(
		`${name}: mean ${mean} ${unit}, stddev ${stddev} ${unit}, ${iterations} iterations\n`,
	);
}
