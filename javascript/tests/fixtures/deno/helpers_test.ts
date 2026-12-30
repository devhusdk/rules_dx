import { assertEquals } from "@std/assert";
import { encodeHex } from "@std/encoding/hex";
import { concat } from "bytes/concat.ts";
import { twice } from "helpers";

const INPUT = 2;
const DOUBLED = 4;
const HIGH_BYTE = 255;

Deno.test("twice doubles through the import map", () => {
	assertEquals(twice(INPUT), DOUBLED);
});

Deno.test("jsr and https modules come from the lock", () => {
	const bytes = concat([new Uint8Array([1]), new Uint8Array([HIGH_BYTE])]);
	assertEquals(encodeHex(bytes), "01ff");
});
