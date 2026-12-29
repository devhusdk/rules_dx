import { greeting } from "./ts_probe.mjs";

if (greeting() !== "hello") {
	throw new Error(greeting());
}
