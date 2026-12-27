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
	fs.writeFileSync(path.join(dir, "a.graphql"), "{ user }\n");
	return spawnSync(
		process.execPath,
		[tool, ...flags, "--config", file, "--root", dir, "--", "a.graphql"],
		{ cwd: dir, encoding: "utf8" },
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
	assert.equal(result.status, 1, result.stderr);
	const [report] = JSON.parse(result.stdout);
	assert.equal(path.basename(report.filePath), "a.graphql");
	assert.deepEqual(
		report.messages.map(({ ruleId }) => ruleId),
		["not-checked"],
	);
});

test("typecheck with a schema that is not there", () => {
	for (const [schema, message] of [
		["schema.graphql", /schema pointer schema.graphql matches no file/],
		[[], /config key schema must be a path/],
	]) {
		const result = run({ schema }, ["--typecheck"]);
		assert.equal(result.status, 2);
		assert.match(result.stderr, message);
	}
});
