import { greet } from "./greet.ts";

if (greet("Ada") !== "Hello, Ada") {
	throw new Error(greet("Ada"));
}
