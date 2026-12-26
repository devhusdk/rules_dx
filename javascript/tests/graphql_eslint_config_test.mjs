import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, "../private/quality/bin/graphql_eslint.mjs");

function run(config, flags = []) {
	const dir = fs.mkdtempSync(
		path.join(process.env.TEST_TMPDIR, "graphql-eslint-"),
	);
	const file = path.join(dir, "config.json");
	fs.writeFileSync(file, JSON.stringify(config));
	return spawnSync(
		process.execPath,
		[tool, ...flags, "--config", file, "--root", dir, "--", "a.graphql"],
		{
			encoding: "utf8",
		},
	);
}

test("unknown config key", () => {
	const result = run({ schema: "schema.graphql", extra: true });
	assert.equal(result.status, 2);
	assert.match(result.stderr, /unknown config key extra/);
});

test("unknown rule set", () => {
	const result = run({ schema: "schema.graphql", rules: { bogus: {} } });
	assert.equal(result.status, 2);
	assert.match(result.stderr, /unknown config key rules\.bogus/);
});

test("typecheck without a schema", () => {
	const result = run({}, ["--typecheck"]);
	assert.equal(result.status, 2);
	assert.match(result.stderr, /config key schema must be a path/);
});
