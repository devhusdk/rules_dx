import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, "../private/quality/bin/eslint.mjs");
const config = path.join(here, "shipped_eslint/config.mjs");
const argv = ["-c", "config.mjs", "-f", "json", "app.ts"];
const env = { DX_ESLINT_TSCONFIG: "tsconfig.json" };
const APP =
	'import { load } from "./load";\n\nexport function run(): void {\n\tload();\n}\n';

const scratch = (loaded, strict) => {
	const root = fs.mkdtempSync(
		path.join(fs.realpathSync(process.env.TEST_TMPDIR), "scratch-"),
	);
	const files = {
		"tsconfig.json": '{ "extends": "./base.json" }\n',
		"base.json": JSON.stringify({ compilerOptions: { strict } }),
		"app.ts": APP,
		"load.ts": `export const load = (): ${loaded} => undefined as never;\n`,
	};
	for (const [file, text] of Object.entries(files)) {
		fs.writeFileSync(path.join(root, file), text);
	}
	fs.writeFileSync(
		path.join(root, "config.mjs"),
		`import base from ${JSON.stringify(pathToFileURL(config).href)};\n\nexport default [...base];\n`,
	);
	return root;
};

const fresh = (cwd) =>
	spawnSync(process.execPath, [tool, ...argv], {
		cwd,
		encoding: "utf8",
		env: { ...process.env, ...env },
	});

const reader = (stream) => {
	let buffer = Buffer.alloc(0);
	const until = async (end) => {
		const length = end(buffer);
		if (length !== undefined) {
			const taken = buffer.subarray(0, length);
			buffer = buffer.subarray(length);
			return taken.toString("utf8");
		}
		const [chunk] = await once(stream, "data");
		buffer = Buffer.concat([buffer, chunk]);
		return until(end);
	};
	return {
		line: () =>
			until((seen) => {
				const newline = seen.indexOf("\n");
				return newline < 0 ? undefined : newline + 1;
			}),
		bytes: (count) =>
			until((seen) => (seen.length < count ? undefined : count)),
	};
};

const serving = () => {
	const server = spawn(process.execPath, [tool, "--dx-serve"], {
		cwd: process.env.TEST_TMPDIR,
		stdio: ["pipe", "pipe", "inherit"],
	});
	const replies = reader(server.stdout);
	const served = async (cwd) => {
		server.stdin.write(`${JSON.stringify({ argv, cwd, env })}\n`);
		const [verb, status, out, err] = (await replies.line()).trim().split(" ");
		if (verb !== "ran") {
			throw new Error(`the server replied ${verb}`);
		}
		return {
			status: Number(status),
			stdout: await replies.bytes(Number(out)),
			stderr: await replies.bytes(Number(err)),
		};
	};
	return { server, served };
};

test("a server answers each request as a fresh process would", async () => {
	const { server, served } = serving();
	const matches = async (loaded, floating, strict = true) => {
		const cwd = scratch(loaded, strict);
		const answer = await served(cwd);
		const single = fresh(cwd);
		assert.equal(
			JSON.parse(answer.stdout)[0].messages.some(
				({ ruleId }) => ruleId === "@typescript-eslint/no-floating-promises",
			),
			floating,
			loaded,
		);
		assert.equal(answer.stdout, single.stdout);
		assert.equal(answer.status, single.status);
	};
	try {
		await matches("Promise<void>", true);
		await matches("void", false);
		await matches("Promise<void>", true);
		await matches("void", false, false);
		server.stdin.end();
		const [code] = await once(server, "exit");
		assert.equal(code, 0);
	} finally {
		server.kill();
	}
});

test("a server reads a CommonJS module of the workspace again on the next request", async () => {
	const { server, served } = serving();
	const cwd = scratch("Promise<void>", true);
	fs.writeFileSync(
		path.join(cwd, "config.mjs"),
		`import { createRequire } from "node:module";\nimport base from ${JSON.stringify(pathToFileURL(config).href)};\n\nexport default [...base, { rules: createRequire(import.meta.url)("./rules.cjs") }];\n`,
	);
	const floating = async (severity) => {
		fs.writeFileSync(
			path.join(cwd, "rules.cjs"),
			`module.exports = { "@typescript-eslint/no-floating-promises": "${severity}" };\n`,
		);
		const answer = await served(cwd);
		return JSON.parse(answer.stdout)[0].messages.some(
			({ ruleId }) => ruleId === "@typescript-eslint/no-floating-promises",
		);
	};
	try {
		assert.equal(await floating("error"), true);
		assert.equal(await floating("off"), false);
	} finally {
		server.kill();
	}
});
