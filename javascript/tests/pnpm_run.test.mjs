import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

test("the pnpm target locks a project named by --dir", () => {
	const root = mkdtempSync(join(process.env.TEST_TMPDIR, "pnpm-"));
	const manifests = {
		app: { dependencies: { dep: "file:../dep" } },
		dep: { name: "dep", version: "1.0.0" },
	};
	for (const [name, manifest] of Object.entries(manifests)) {
		mkdirSync(join(root, name));
		writeFileSync(join(root, name, "package.json"), JSON.stringify(manifest));
	}

	execFileSync(
		join(process.env.RUNFILES_DIR, process.env.DX_PNPM_RUN),
		[
			"--node_options=--use-system-ca",
			"--dir",
			join(root, "app"),
			"install",
			"--ignore-workspace",
			"--lockfile-only",
			"--offline",
		],
		{ env: { ...process.env, HOME: root, USERPROFILE: root } },
	);

	const lock = readFileSync(join(root, "app", "pnpm-lock.yaml"), "utf8");
	assert.match(lock, /dep@file:\.\.\/dep/);
});
