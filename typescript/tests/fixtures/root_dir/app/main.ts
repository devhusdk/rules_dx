import { word } from "../lib/lib.js";

declare const process: { stdout: { write: (text: string) => void } };

process.stdout.write(`${word}\n`);
