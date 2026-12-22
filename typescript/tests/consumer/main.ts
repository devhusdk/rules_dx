import { greet } from "./greet";

declare const process: { stdout: { write: (text: string) => void } };

process.stdout.write(`${greet("world")}\n`);
