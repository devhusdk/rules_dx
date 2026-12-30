import { readFileSync } from "node:fs";

readFileSync(new URL("../data/packages.json", import.meta.url));
