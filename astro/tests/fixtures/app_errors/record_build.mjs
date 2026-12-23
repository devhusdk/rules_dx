import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const RUN_DETAILS = /^\d\d:\d\d:\d\d |\bin [\d.]+m?s$|^ +at .*\n/gm;

const [app, out, ...inputs] = process.argv.slice(2);
const tool = path.resolve(
	process.env.RUNFILES_DIR ?? process.env.JS_BINARY__RUNFILES,
	process.env.VITE_TOOL,
);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "record-build-"));
const list = path.join(tmp, "inputs");
fs.writeFileSync(
	list,
	inputs.map((input) => path.relative(app, input)).join("\n"),
);
try {
	const { error, signal, status, stderr } = spawnSync(
		process.execPath,
		[tool, "astro", path.join(tmp, "o"), "astro.config.mjs"],
		{
			cwd: app,
			encoding: "utf8",
			env: {
				...process.env,
				TEMP: tmp,
				TMP: tmp,
				TMPDIR: tmp,
				VITE_TOOL_INPUTS: list,
				VITE_TOOL_PACKAGE: app,
			},
		},
	);
	if (error) {
		throw error;
	}
	if (status === null) {
		throw new Error(`the Astro build of ${app} was killed by ${signal}`);
	}
	const leftovers = fs
		.readdirSync(tmp)
		.filter((name) => /^(astro-src|vite-tool)-/.test(name));
	fs.writeFileSync(
		out,
		JSON.stringify({
			leftovers,
			status,
			stderr: stderr.replaceAll(RUN_DETAILS, ""),
		}),
	);
} finally {
	fs.rmSync(tmp, { force: true, maxRetries: 3, recursive: true });
}
