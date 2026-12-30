import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "vitest";

const root = path.resolve(__dirname, "..");

test("reads", () => {
  readFileSync(path.join(__dirname, "key.pem"));
  readFileSync(path.join(__dirname, "fixtures", "cases"));
  readFileSync(path.join(root, "certs", "root.pem"));
  readFileSync(path.join(root, "lib/helper.js"));
  readFileSync(new URL("LICENSE", import.meta.url));
  readFileSync(path.join(__dirname, "missing.pem"));
  readFileSync(path.join(__dirname, "BUILD.bazel"));
  readFileSync("app/literal.txt");
});
