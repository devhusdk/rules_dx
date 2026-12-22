import { suffix } from "./helper.js";

export function message() {
	return `entry ${suffix("x")}`;
}

process.stdout.write(`${message()}\n`);
