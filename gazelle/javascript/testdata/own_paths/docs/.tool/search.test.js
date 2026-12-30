import { readFile } from "node:fs/promises";
import { test } from "vitest";

test("reads", async () => {
  await readFile(new URL("../zh/page.md", import.meta.url), "utf8");
});
