import { readFileSync } from "node:fs";

process.stdout.write(
  readFileSync(new URL("../registry/packages.json", import.meta.url)),
);
