import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createInterface } from "node:readline";
import test from "node:test";

const tool = fs.realpathSync(
	path.join(
		process.env.JS_BINARY__RUNFILES,
		process.env.DX_VUE_DECLARATIONS.split(" ").find((file) =>
			file.endsWith("/vue_declarations.mjs"),
		),
	),
);

const component = (type) =>
	`<script lang="ts">\nexport interface Props {\n\ttitle: ${type};\n}\nexport default {};\n</script>\n`;

test("a worker writes each request's declarations from the files of that request", async () => {
	const dir = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "vue-"));
	const file = (name) => path.join(dir, name);
	fs.writeFileSync(
		file("tsconfig.json"),
		JSON.stringify({
			compilerOptions: { declaration: true, emitDeclarationOnly: true },
			files: ["Card.vue"],
		}),
	);
	const worker = spawn(process.execPath, [tool, "--persistent_worker"], {
		cwd: dir,
		env: { ...process.env, JS_BINARY__EXECROOT: dir },
		stdio: ["pipe", "pipe", "inherit"],
	});
	const replies = createInterface({ input: worker.stdout })[
		Symbol.asyncIterator
	]();
	const ask = async (requestId, ...args) => {
		worker.stdin.write(`${JSON.stringify({ arguments: args, requestId })}\n`);
		return JSON.parse((await replies.next()).value);
	};
	const declaration = () => fs.readFileSync(file("Card.vue.d.ts"), "utf8");
	const declares = async (requestId, type) => {
		fs.writeFileSync(file("Card.vue"), component(type));
		assert.deepEqual(await ask(requestId, "--project", "tsconfig.json"), {
			exitCode: 0,
			output: "",
			requestId,
		});
		assert.match(declaration(), new RegExp(`title: ${type}`));
	};
	try {
		await declares(0, "string");
		await declares(1, "number");
		const missing = await ask(2);
		assert.equal(missing.exitCode, 1);
		assert.match(missing.output, /--project <tsconfig> is required/);
	} finally {
		worker.kill();
	}
});
