import isOdd from "is-odd";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

test("version", () => {
  assert.equal(isOdd(3), true);
  const own = JSON.parse(readFileSync(createRequire(import.meta.url).resolve("is-odd/package.json"), "utf8"));
  assert.equal(own.version, "3.0.1");
});
