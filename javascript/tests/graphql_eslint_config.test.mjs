import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, "../private/quality/bin/graphql_eslint.mjs");

function run(config, flags = [], others = {}) {
	const dir = fs.mkdtempSync(
		path.join(process.env.TEST_TMPDIR, "graphql-eslint-"),
	);
	const file = path.join(dir, "config.json");
	fs.writeFileSync(file, JSON.stringify(config));
	fs.writeFileSync(path.join(dir, "a.graphql"), "{ user }\n");
	for (const [name, text] of Object.entries(others)) {
		fs.writeFileSync(path.join(dir, name), text);
	}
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

test("a schema error names the schema file and position", () => {
	for (const [schema, rule] of [
		["type Query {\n  user: \n}\n", "graphql/syntax"],
		["type Query {\n  user: Missing\n}\n", "graphql/validate-sdl"],
		["type Query {\n  user: Int\n}\ntype Empty\n", "graphql/validate-schema"],
	]) {
		const result = run({ schema: "schema.graphql" }, ["--typecheck"], {
			"schema.graphql": schema,
		});
		assert.equal(result.status, 1, result.stderr);
		const [report] = JSON.parse(result.stdout);
		assert.equal(path.basename(report.filePath), "a.graphql");
		for (const message of report.messages) {
			assert.equal(message.ruleId, rule);
			assert.match(message.message, /^\S*schema\.graphql:\d+:\d+: /);
			assert.deepEqual(
				[message.line, message.column, message.endLine],
				[1, 1, undefined],
			);
		}
		assert.ok(report.messages.length > 0);
	}
});
