import { suffix } from "./helper.js";

declare const process: { stdout: { write: (text: string) => void } };

export function message(): string {
	return `entry ${suffix("x")}`;
}

process.stdout.write(`${message()}\n`);
