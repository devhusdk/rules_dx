import { greet } from "./greet.js";

declare const process: { stdout: { write: (text: string) => void } };

process.stdout.write(`${greet({ text: "world" })}\n`);
