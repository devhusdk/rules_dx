import { format } from "./format.js";

declare const process: { stdout: { write: (text: string) => void } };

process.stdout.write(`${format("world")}\n`);
