import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { mock, test } from "node:test";
import { pathToFileURL } from "node:url";

test("the compiled module prints its greeting", async () => {
	const files = process.argv.slice(2);
	const wasmPath = files.find((f) => f.endsWith(".wasm"));
	const mjsPath = files.find((f) => f.endsWith(".mjs"));
	const log = mock.method(console, "log", () => undefined);
	const runtime = await import(pathToFileURL(mjsPath).href);
	const compiled = await runtime.compile(await readFile(wasmPath));
	const instantiated = await compiled.instantiate({});
	await instantiated.invokeMain();
	log.mock.restore();
	const lines = log.mock.calls.map((call) => String(call.arguments[0]));
	assert.deepStrictEqual(lines, ["hello from dart web"]);
});
