import { readFileSync } from "node:fs";

readFileSync(new URL("../data/packages.txt", import.meta.url));
