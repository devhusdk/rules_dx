import clsx from "clsx";

declare const process: { stdout: { write: (text: string) => void } };

process.stdout.write(`${clsx("hello", { lock: true })}\n`);
