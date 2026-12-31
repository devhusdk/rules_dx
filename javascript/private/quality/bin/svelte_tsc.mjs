import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import {
	errorLine,
	fail,
	fromTypeScript,
	projectArg,
	reportAndExit,
	shownPath,
} from "./tsc_common.mjs";

const MAX_OUTPUT_BYTES = 268_435_456;
const STDERR_LIMIT = 500;

const require = createRequire(import.meta.url);

const project = projectArg("svelte_tsc");
const CONFIG_FLAG = "--svelte-config=";
const configs = process.argv
	.filter((arg) => arg.startsWith(CONFIG_FLAG))
	.map((arg) => arg.slice(CONFIG_FLAG.length));

const cli = join(
	dirname(require.resolve("svelte-check/package.json")),
	"bin",
	"svelte-check",
);
const run = spawnSync(
	process.execPath,
	[
		"--import",
		new URL("svelte_configs.mjs", import.meta.url).href,
		cli,
		"--workspace",
		".",
		"--tsconfig",
		project,
		"--output",
		"machine-verbose",
		"--threshold",
		"error",
	],
	{
		encoding: "utf8",
		env: { ...process.env, DX_SVELTE_CONFIGS: JSON.stringify(configs) },
		maxBuffer: MAX_OUTPUT_BYTES,
	},
);
if (run.error) {
	fail("svelte_tsc", run.error.message);
}

const lines = [];
let completed = false;
for (const row of run.stdout.split(/\r?\n/)) {
	const body = row.replace(/^\d+ /, "");
	if (row === "" || body.startsWith("START ")) {
		continue;
	}
	if (body.startsWith("COMPLETED ")) {
		completed = true;
		continue;
	}
	let entry;
	try {
		entry = JSON.parse(body);
	} catch {
		fail("svelte_tsc", `unrecognised svelte-check row: ${row}`);
	}
	if (entry.type !== "ERROR") {
		fail("svelte_tsc", `unexpected svelte-check row: ${row}`);
	}
	const path = entry.filename ?? entry.fn;
	if (
		typeof path !== "string" ||
		!entry.start ||
		typeof entry.message !== "string"
	) {
		fail("svelte_tsc", `malformed svelte-check row: ${row}`);
	}
	if (fromTypeScript(entry) && !(entry.code > 0)) {
		continue;
	}
	lines.push(errorLine("svelte", shownPath(path), entry.start, entry));
}

if (!completed) {
	fail(
		"svelte_tsc",
		`svelte-check did not complete (${run.signal ?? `exit ${run.status}`}): ${run.stderr.trim().slice(0, STDERR_LIMIT)}`,
	);
}
if (lines.length === 0 && run.status !== 0) {
	fail("svelte_tsc", `svelte-check exited ${run.status} without diagnostics`);
}
reportAndExit(lines);
