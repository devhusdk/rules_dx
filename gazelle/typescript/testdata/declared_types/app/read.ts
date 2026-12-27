import { readFileSync } from "node:fs";
import { clsx } from "clsx";

export const text: string = clsx(readFileSync("a", "utf8"));
