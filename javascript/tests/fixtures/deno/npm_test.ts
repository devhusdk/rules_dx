import { assert, assertEquals } from "@std/assert";
import { Ajv } from "ajv";
import formats from "ajv-formats";
import * as esbuild from "esbuild";
import { parse } from "JSONStream";

Deno.test("npm peer dependencies resolve", () => {
	const ajv = new Ajv();
	formats.default(ajv);
	const validate = ajv.compile({ type: "string", format: "ipv4" });
	assert(validate("127.0.0.1"));
	assert(!validate("localhost"));
});

Deno.test("npm package names with capitals resolve", () => {
	assertEquals(typeof parse, "function");
});

Deno.test("npm platform binaries run", async () => {
	const { code } = await esbuild.transform("let a: number = 1", {
		loader: "ts",
	});
	await esbuild.stop();
	assertEquals(code, "let a = 1;\n");
});
