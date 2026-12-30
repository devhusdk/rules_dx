import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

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
	fs.symlinkSync(config, path.join(root, "base.mjs"));
	fs.writeFileSync(
		path.join(root, "config.mjs"),
		'import base from "./base.mjs";\n\nexport default [...base];\n',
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

test("a server answers each request as a fresh process would", async () => {
	const server = spawn(process.execPath, [tool, "--dx-serve"], {
		cwd: process.env.TEST_TMPDIR,
		stdio: ["pipe", "pipe", "inherit"],
	});
	const replies = reader(server.stdout);
	const served = async (cwd) => {
		server.stdin.write(`${JSON.stringify({ argv, cwd, env })}\n`);
		const [verb, status, out, err] = (await replies.line()).trim().split(" ");
		assert.equal(verb, "ran");
		return {
			status: Number(status),
			stdout: await replies.bytes(Number(out)),
			stderr: await replies.bytes(Number(err)),
		};
	};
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
