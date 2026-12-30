import fs from "node:fs";
import path from "node:path";
import { test } from "vitest";

const adapters = path.join(process.cwd(), "tests/unit/adapters");

test("reads", () => {
  fs.readFileSync(path.join(adapters, "key.pem"));
});
